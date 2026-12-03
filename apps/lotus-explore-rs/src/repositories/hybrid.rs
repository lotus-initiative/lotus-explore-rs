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
    /// Stores the WDQS-transformed query when fallback occurs.
    static WDQS_TRANSFORMED_QUERY: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Check if WDQS fallback was used in the current operation.
pub fn is_wdqs_fallback_used() -> bool {
    WDQS_FALLBACK_USED.with(|b| *b.borrow())
}

/// Get the WDQS-transformed query (if fallback occurred).
/// Strips any trailing LIMIT clause so the stored query is suitable for
/// downloads (which should not be capped at the interactive display limit).
pub fn get_wdqs_transformed_query() -> Option<String> {
    WDQS_TRANSFORMED_QUERY.with(|b| {
        b.borrow()
            .as_deref()
            .map(lotus_query::strip_limit_clause)
    })
}

/// Reset the WDQS fallback flag at the start of a new operation.
pub fn reset_wdqs_fallback_flag() {
    WDQS_FALLBACK_USED.with(|b| *b.borrow_mut() = false);
    WDQS_TRANSFORMED_QUERY.with(|b| *b.borrow_mut() = None);
}

/// Mark that WDQS fallback was used and store the transformed query.
/// Only stores the first transformed query (results query priority over count query).
fn mark_wdqs_fallback_used(query: String) {
    // Only store the first transformed query (results query priority over count query)
    WDQS_TRANSFORMED_QUERY.with(|transformed| {
        if transformed.borrow().is_none() {
            *transformed.borrow_mut() = Some(query);
        }
    });
    WDQS_FALLBACK_USED.with(|flag| {
        *flag.borrow_mut() = true;
    });
}

/// Rewrite `query` for the WDQS endpoint and record that WDQS fallback applied.
/// This is the single source of truth for the "prepare a query for WDQS
/// fallback" step, shared by the body / tempfile / chunked execution paths.
fn prepare_wdqs_fallback_query(query: &str) -> (&'static str, String) {
    let (endpoint, wdqs_query) = wdqs_download_query(query);
    mark_wdqs_fallback_used(wdqs_query.clone());
    (endpoint, wdqs_query)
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
        // The API fast-path is opt-in: treat an empty (auto-detected dev) base URL
        // the same as "not configured" so we never build a malformed relative URL.
        if api::config::api_base_url().is_none_or(|b| b.is_empty()) {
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
                log::warn!("event=qlever_unavailable action=fallback_wdqs_scholarly");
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
                log::warn!("event=qlever_unavailable action=fallback_wdqs_scholarly");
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

/// Backoff delays (in milliseconds) for in-place retries when `qlever.dev`'s
/// reverse proxy returns `429 Too Many Requests`.
const RATE_LIMIT_BACKOFFS_MS: &[u32] = &[2_000, 4_000, 6_000];

/// True when a `429` came from reverse-proxy request-rate throttling
/// (`429 Too Many Requests`) rather than a query exceeding its execution budget.
fn is_rate_limit_refusal(err: &FetchError) -> bool {
    match err {
        FetchError::TimedOut { message, .. } => {
            let lower = message.to_ascii_lowercase();
            lower.contains("too many") || lower.contains("rate limit")
        }
        FetchError::Http {
            status: 429,
            message,
        } => !message.to_ascii_lowercase().contains("timed out"),
        _ => false,
    }
}

#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::unused_async,
        reason = "async for parity with the wasm32 branch awaiting sleep_wall_clock"
    )
)]
async fn sleep_ms(ms: u32) {
    #[cfg(target_arch = "wasm32")]
    lotus_search::reqwest_client::sleep_wall_clock(std::time::Duration::from_millis(u64::from(ms)))
        .await;
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::sleep(std::time::Duration::from_millis(u64::from(ms)));
}

async fn with_rate_limit_backoff<T, F, Fut>(mut op: F) -> Result<T, FetchError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, FetchError>>,
{
    for &delay_ms in RATE_LIMIT_BACKOFFS_MS {
        match op().await {
            Err(err) if is_rate_limit_refusal(&err) => {
                log::warn!("event=qlever_rate_limited action=in_place_retry backoff_ms={delay_ms}");
                sleep_ms(delay_ms).await;
            }
            result => return result,
        }
    }
    op().await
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
            log::warn!("event=qlever_unavailable action=fallback_wdqs_scholarly");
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
