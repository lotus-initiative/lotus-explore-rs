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
use lotus_search::FetchError;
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
        let http = lotus_search::reqwest_client::ReqwestClient::new().map_err(map_fetch_error)?;
        let streamed =
            lotus_search::stream_columnar(&http, query, on_progress, &mut BrowserSeedCache)
                .await
                .map_err(map_fetch_error)?;
        if streamed.answered_by != lotus_search::Service::Qlever {
            log::warn!("event=qlever_unavailable action=fallback_wdqs");
            mark_wdqs_fallback_used();
        }
        Ok(streamed.set)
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

/// The browser's dictionary seed cache, stepped into the shared split stream.
///
/// A whole-graph search leaves its dictionaries behind; a later one reuses them
/// instead of asking again. Only whole-graph queries are forced to split for it,
/// so narrow taxon searches keep their per-statement identifiers.
struct BrowserSeedCache;

impl lotus_search::SplitHooks for BrowserSeedCache {
    fn force_split(&self, query: &str) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            !query.contains("wdt:P171*")
                && lotus_query::is_unnarrowed_query(query)
                && crate::cache::has_broad_seed_set()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = query;
            false
        }
    }

    async fn before_enrichment(&mut self, reader: &mut lotus_query::CsvColumnarReader) {
        #[cfg(target_arch = "wasm32")]
        {
            lotus_search::reqwest_client::yield_to_browser().await;
            crate::cache::seed_reader_from_cache(reader);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = reader;
    }

    async fn after_enrichment(&mut self, reader: &mut lotus_query::CsvColumnarReader) {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(extra) = reader.take_extra_entities() {
                crate::cache::store_extra_seed_set(std::sync::Arc::new(extra));
            }
            lotus_search::reqwest_client::yield_to_browser().await;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = reader;
    }
}

/// [`lotus_search::retry_rate_limited_in_place`] on the shared client.
async fn with_rate_limit_backoff<T, F, Fut>(op: F) -> Result<T, FetchError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, FetchError>>,
{
    let http = lotus_search::reqwest_client::ReqwestClient::new()?;
    lotus_search::retry_rate_limited_in_place(&http, op).await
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
