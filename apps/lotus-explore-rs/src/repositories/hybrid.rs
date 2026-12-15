// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! [`HybridRepository`] — the production `LotusRepository` implementation.

use crate::api;
use crate::sparql;
use crate::sparql::wdqs_download_query;
use lotus_explore_core::api::dto::SearchResponse;
use lotus_explore_core::ports::{LotusRepository, RepositoryError};
use lotus_model::ColumnarResultSet;
use lotus_model::SearchCriteria;
use lotus_search::{FetchError, ResponseFormat};
use std::cell::RefCell;

thread_local! {
    /// Tracks whether WDQS fallback was used for the current search.
    /// Reset at the start of each search operation.
    static WDQS_FALLBACK_USED: RefCell<bool> = const { RefCell::new(false) };
}

/// Check if WDQS fallback was used in the current operation.
pub fn is_wdqs_fallback_used() -> bool {
    WDQS_FALLBACK_USED.with(|b| *b.borrow())
}

/// Reset the WDQS fallback flag at the start of a new operation.
pub fn reset_wdqs_fallback_flag() {
    WDQS_FALLBACK_USED.with(|b| *b.borrow_mut() = false);
}

/// Mark that WDQS fallback was used for the current operation.
fn mark_wdqs_fallback_used() {
    WDQS_FALLBACK_USED.with(|flag| {
        *flag.borrow_mut() = true;
    });
}

/// Rewrite `query` for the WDQS endpoint and record that WDQS fallback applied.
/// This is the single source of truth for the "prepare a query for WDQS
/// fallback" step, shared by the body / tempfile / chunked execution paths.
fn prepare_wdqs_fallback_query(query: &str) -> (&'static str, String) {
    let (endpoint, wdqs_query) = wdqs_download_query(query);
    mark_wdqs_fallback_used();
    (endpoint, wdqs_query)
}

#[cfg(test)]
pub fn seed_wdqs_fallback_for_test(query: &str) {
    let _ = prepare_wdqs_fallback_query(query);
}

/// Zero-size, `Copy` production repository.
/// Holds no state of its own; all configuration is read from environment and
/// runtime globals (`api_base_url`, `sparql::execute_sparql_body`, etc.).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct HybridRepository;

impl LotusRepository for HybridRepository {
    async fn api_search(
        &self,
        criteria: &SearchCriteria,
        limit: usize,
        include_counts: bool,
    ) -> Option<Result<SearchResponse, RepositoryError>> {
        // The API fast-path is opt-in and only runs when `api_base_url()`
        // returns a validated HTTP(S) base URL.
        if api::config::api_base_url().is_none() {
            return Some(Err(RepositoryError::NotConfigured));
        }
        // Call the transport client directly, mapping ApiClientError → RepositoryError
        // via the existing `From` implementation.  Bypassing the ApiLayer / AppError
        // intermediary eliminates a 4-hop conversion chain with no semantic benefit.
        Some(
            api::client::search(criteria, limit, include_counts)
                .await
                .map_err(RepositoryError::from),
        )
    }

    async fn sparql_body(
        &self,
        query: &str,
    ) -> Result<lotus_search::ResponseBody, RepositoryError> {
        match with_rate_limit_backoff(|| sparql::execute_sparql_body(query)).await {
            Err(err) if err.is_endpoint_unavailable() => {
                log::warn!(
                    "event=qlever_unavailable action=fallback_wdqs_scholarly reason={}",
                    fallback_reason(&err)
                );
                let (endpoint, wdqs_query) = prepare_wdqs_fallback_query(query);
                sparql::execute_sparql_body_at(&wdqs_query, endpoint)
                    .await
                    .map_err(map_fetch_error)
            }
            result => result.map_err(map_fetch_error),
        }
    }

    async fn sparql_columnar<F>(
        &self,
        query: &str,
        on_progress: &mut F,
    ) -> Result<ColumnarResultSet, RepositoryError>
    where
        F: FnMut(lotus_search::StreamProgress) + ?Sized,
    {
        if !should_use_split_occurrences(query) {
            match sparql_columnar_single(query, on_progress).await {
                Ok(set) => return Ok(set),
                Err(err) if is_timeout_or_truncation(&err) => {
                    log::warn!("event=single_query_truncated action=fallback_split_occurrences");
                }
                Err(err) => return Err(err),
            }
        }
        sparql_columnar_split(query, on_progress).await
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl super::AppRepository for HybridRepository {
    async fn sparql_tempfile(
        &self,
        query: &str,
    ) -> Result<tempfile::NamedTempFile, RepositoryError> {
        match with_rate_limit_backoff(|| sparql::execute_sparql_tempfile(query)).await {
            Err(err) if err.is_endpoint_unavailable() => {
                log::warn!(
                    "event=qlever_unavailable action=fallback_wdqs_scholarly reason={}",
                    fallback_reason(&err)
                );
                let (endpoint, wdqs_query) = prepare_wdqs_fallback_query(query);
                sparql::execute_sparql_tempfile_at(&wdqs_query, endpoint)
                    .await
                    .map_err(map_fetch_error)
            }
            result => result.map_err(map_fetch_error),
        }
    }
}

fn should_use_split_occurrences(query: &str) -> bool {
    // Only the browser keeps a seed set, and only whole-graph queries should
    // reuse it here so narrow taxon searches keep per-statement GUIDs even after
    // a broad search in the same session.
    #[cfg(target_arch = "wasm32")]
    let seeded_broad = !query.contains("wdt:P171*")
        && lotus_query::is_unnarrowed_query(query)
        && crate::cache::has_broad_seed_set();
    #[cfg(not(target_arch = "wasm32"))]
    let seeded_broad = false;
    lotus_query::needs_split_occurrences(query) || seeded_broad
}

/// The longest wait a rate-limit refusal can ask for and still be waited out
/// in place.
///
/// `qlever.dev` refuses a client in two ways: its proxy's short request-rate
/// throttling, and the per-client budget of query time (600 s per hour), whose
/// refusal says "Please retry in 757s". The first is worth sitting out; the
/// second is not, and the search falls back to `WDQS` instead. This used to
/// retry every 429 three times, 2, 4 and 6 s apart, which spent 12 s and three
/// more refused requests on a budget that would not come back for minutes.
const MAX_IN_PLACE_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// How long to wait before retrying `err` in place, if it is worth it: a
/// rate-limit refusal whose own hint is short. A refusal with no hint, or a
/// long one, goes straight to the fallback; `lotus_search` remembers it, so
/// `QLever` is not asked again until the hint has passed.
fn in_place_wait(err: &FetchError) -> Option<std::time::Duration> {
    if !err.is_rate_limited() {
        return None;
    }
    err.retry_after().filter(|wait| *wait <= MAX_IN_PLACE_WAIT)
}

async fn sleep_for(wait: std::time::Duration) {
    lotus_search::reqwest_client::sleep_wall_clock(wait).await;
}

async fn with_rate_limit_backoff<T, F, Fut>(mut op: F) -> Result<T, FetchError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, FetchError>>,
{
    match op().await {
        Err(err) => match in_place_wait(&err) {
            Some(wait) => {
                log::warn!(
                    "event=qlever_rate_limited action=in_place_retry wait_ms={}",
                    wait.as_millis()
                );
                // A little past the hint, so the retry does not land on the
                // cooldown's last millisecond.
                sleep_for(wait + std::time::Duration::from_millis(250)).await;
                op().await
            }
            None => Err(err),
        },
        ok => ok,
    }
}

fn is_timeout_or_truncation(err: &RepositoryError) -> bool {
    matches!(
        lotus_explore_core::explore::transport_classification::classify_transport_error(err),
        lotus_explore_core::explore::transport_classification::TransportFailureKind::QueryTooExpensive
            | lotus_explore_core::explore::transport_classification::TransportFailureKind::Truncated
    )
}

async fn open_chunks_with_wdqs_fallback(
    qlever_query: &str,
    full_query: &str,
) -> Result<lotus_search::ChunkedBody, RepositoryError> {
    match with_rate_limit_backoff(|| sparql::execute_sparql_chunks(qlever_query)).await {
        Ok(chunks) => Ok(chunks),
        Err(err) if err.is_endpoint_unavailable() => {
            log::warn!(
                "event=qlever_unavailable action=fallback_wdqs_scholarly reason={}",
                fallback_reason(&err)
            );
            let (endpoint, wdqs_query) = prepare_wdqs_fallback_query(full_query);
            sparql::execute_sparql_chunks_at(&wdqs_query, endpoint, ResponseFormat::Csv)
                .await
                .map_err(map_fetch_error)
        }
        Err(err) => Err(map_fetch_error(err)),
    }
}

async fn sparql_columnar_single<F>(
    query: &str,
    on_progress: &mut F,
) -> Result<ColumnarResultSet, RepositoryError>
where
    F: FnMut(lotus_search::StreamProgress) + ?Sized,
{
    let chunks = open_chunks_with_wdqs_fallback(query, query).await?;
    lotus_search::columnar_from_chunks_reporting(chunks, on_progress)
        .await
        .map_err(map_fetch_error)
}

async fn sparql_columnar_split<F>(
    query: &str,
    on_progress: &mut F,
) -> Result<ColumnarResultSet, RepositoryError>
where
    F: FnMut(lotus_search::StreamProgress) + ?Sized,
{
    let occ_query = lotus_query::occurrences_query(query);
    let mut chunks = open_chunks_with_wdqs_fallback(&occ_query, query).await?;
    let mut reader = lotus_query::CsvColumnarReader::new();
    lotus_search::feed_chunks_reporting(&mut reader, &mut chunks, on_progress)
        .await
        .map_err(map_fetch_error)?;
    reader
        .flush_stream()
        .map_err(|e| RepositoryError::parse(e.to_string()))?;
    // Emit a boundary report with unchanged `bytes` so the caller can flush
    // the exact final occurrence count and switch the loading phase before
    // dictionary enrichment starts.
    on_progress(lotus_search::StreamProgress {
        rows: reader.row_count(),
        bytes: reader.byte_count(),
    });
    #[cfg(target_arch = "wasm32")]
    {
        lotus_search::reqwest_client::yield_to_browser().await;
        crate::cache::seed_reader_from_cache(&mut reader);
    }
    lotus_search::enrich_columnar_reader(
        &mut reader,
        |dict_query| async move {
            with_rate_limit_backoff(|| sparql::execute_sparql_chunks(&dict_query)).await
        },
        &mut |_| {},
    )
    .await
    .map_err(map_fetch_error)?;
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(extra) = reader.take_extra_entities() {
            crate::cache::store_extra_seed_set(std::sync::Arc::new(extra));
        }
        lotus_search::reqwest_client::yield_to_browser().await;
    }
    reader
        .finish()
        .map_err(|e| RepositoryError::parse(e.to_string()))
}

/// A short tag for why `QLever` was skipped, for the fallback log line.
const fn fallback_reason(err: &FetchError) -> &'static str {
    if err.is_rate_limited() {
        "rate_limited"
    } else {
        "unreachable"
    }
}

fn map_fetch_error(err: FetchError) -> RepositoryError {
    match err {
        FetchError::Http { status, message } => RepositoryError::Http {
            status,
            body: message,
        },
        FetchError::Network(msg) => RepositoryError::network(msg),
        FetchError::Parse(msg) => RepositoryError::parse(msg),
        // Deliberately not a network error. `FetchError::is_endpoint_unavailable`
        // reads `Network` as "the endpoint is down, try WDQS", and a body that stopped
        // half way says nothing about whether the endpoint is reachable.
        FetchError::Truncated { .. } => RepositoryError::truncated(err.to_string()),
        // Not a network error either, and the same reason: a query QLever
        // cancelled for running over its time limit is a query `WDQS` would also
        // have to run, so falling back would answer the same expensive question
        // twice on two endpoints. It is a 429 on the wire, which is what the
        // caller sees.
        FetchError::TimedOut { .. } => RepositoryError::Http {
            status: 429,
            body: err.to_string(),
        },
        FetchError::Empty => RepositoryError::parse("query returned no results"),
    }
}

#[cfg(test)]
#[path = "hybrid/tests.rs"]
mod tests;
