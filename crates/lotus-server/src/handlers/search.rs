// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `POST /v1/search` handler with cache lookup and single-flight coalescing.

use std::{sync::Arc, sync::atomic::Ordering, time::Instant};

use axum::{
    Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use tokio::time::timeout;

use lotus_explore_core::api::dto::RowDto;

use super::prepare::{PreparedSearchRequest, prepare_search_request, reject_overloaded};
use crate::{
    cache_key::build_search_cache_key,
    dto::{SearchRequest, SearchResponse, SearchStats},
    errors::{ApiError, ErrorResponse},
    services::build_search_response,
    state::{AppState, search_cache_get, search_cache_put, search_inflight_guard},
};

#[derive(serde::Serialize)]
struct SearchResponseView<'a> {
    resolved_taxon_qid: Option<&'a str>,
    warning: Option<&'a str>,
    query: &'a str,
    rows: &'a [RowDto],
    total_matches: usize,
    stats: &'a SearchStats,
}

impl SearchResponseView<'_> {
    fn from_cached<'a>(
        response: &'a SearchResponse,
        prepared: &'a PreparedSearchRequest,
    ) -> SearchResponseView<'a> {
        SearchResponseView {
            resolved_taxon_qid: prepared.resolved_taxon_qid.as_deref(),
            warning: prepared.warning.as_deref(),
            query: &response.query,
            rows: &response.rows,
            total_matches: response.total_matches,
            stats: &response.stats,
        }
    }
}

#[cfg(test)]
fn attach_caller_context(
    response: Arc<SearchResponse>,
    prepared: &PreparedSearchRequest,
) -> SearchResponse {
    let mut out = Arc::unwrap_or_clone(response);
    out.resolved_taxon_qid
        .clone_from(&prepared.resolved_taxon_qid);
    out.warning.clone_from(&prepared.warning);
    out
}

async fn cached_search_response(
    state: &AppState,
    prepared: &PreparedSearchRequest,
) -> Result<Arc<SearchResponse>, ApiError> {
    let state_ref = state.clone();
    cached_search_response_arc(state, prepared, |query, limit, include_counts| async move {
        build_search_response(&state_ref, &query, limit, include_counts, None, None).await
    })
    .await
}

#[cfg(test)]
async fn cached_search_response_with<F, Fut>(
    state: &AppState,
    prepared: &PreparedSearchRequest,
    fetch_fn: F,
) -> Result<SearchResponse, ApiError>
where
    F: FnOnce(String, usize, bool) -> Fut,
    Fut: std::future::Future<Output = Result<SearchResponse, ApiError>>,
{
    let response = cached_search_response_arc(state, prepared, fetch_fn).await?;
    Ok(attach_caller_context(response, prepared))
}

async fn cached_search_response_arc<F, Fut>(
    state: &AppState,
    prepared: &PreparedSearchRequest,
    fetch_fn: F,
) -> Result<Arc<SearchResponse>, ApiError>
where
    F: FnOnce(String, usize, bool) -> Fut,
    Fut: std::future::Future<Output = Result<SearchResponse, ApiError>>,
{
    let cache_key = build_search_cache_key(
        &prepared.execution_query,
        prepared.limit,
        prepared.include_counts,
    );
    if let Some(cached) = search_cache_get(state, &cache_key) {
        state
            .metrics
            .search_cache_hits
            .fetch_add(1, Ordering::Relaxed);
        log::debug!("event=search state=cache_hit");
        return Ok(cached);
    }

    let guard = search_inflight_guard(state, &cache_key)?;
    if guard.is_leader() {
        // Re-check after entering single-flight in case a previous leader cached
        // and evicted its cell in the narrow window after our first cache read.
        if let Some(cached) = search_cache_get(state, &cache_key) {
            guard.finish();
            state
                .metrics
                .search_cache_hits
                .fetch_add(1, Ordering::Relaxed);
            log::debug!("event=search state=cache_hit");
            return Ok(cached);
        }
        state
            .metrics
            .search_cache_misses
            .fetch_add(1, Ordering::Relaxed);
        state
            .metrics
            .search_upstream_hits
            .fetch_add(1, Ordering::Relaxed);
        log::debug!("event=search state=upstream_hit");
    } else {
        state
            .metrics
            .search_cache_misses
            .fetch_add(1, Ordering::Relaxed);
        state
            .metrics
            .search_inflight_waits
            .fetch_add(1, Ordering::Relaxed);
        log::debug!("event=search state=coalesced_wait");
    }

    let state_for_cache = state.clone();
    let cache_key_for_put = cache_key.clone();
    let metrics = state.metrics.clone();
    let request_timeout = state.request_timeout;
    let execution_query = prepared.execution_query.clone();
    let limit = prepared.limit;
    let include_counts = prepared.include_counts;

    let response = guard
        .cell()
        .get_or_init(|| async move {
            let result = timeout(
                request_timeout,
                fetch_fn(execution_query, limit, include_counts),
            )
            .await
            .map_err(|_| {
                metrics.request_timeouts.fetch_add(1, Ordering::Relaxed);
                log::warn!("event=search state=timeout phase=execution");
                ApiError::timed_out("search execution timed out")
            })?
            .map(Arc::new);
            if let Ok(ref cached_val) = result {
                // Populate cache inside single-flight init so coalesced waiters do not rewrite it.
                search_cache_put(&state_for_cache, cache_key_for_put, Arc::clone(cached_val));
            }
            result
        })
        .await
        .clone();
    guard.finish();
    response
}

/// Execute a bounded, counted LOTUS search (`POST /v1/search`).
///
/// # Errors
/// Returns [`ApiError`] on invalid criteria, concurrency shedding, timeout, or upstream error.
#[utoipa::path(
    post,
    path = "/v1/search",
    request_body = SearchRequest,
    responses(
        (status = 200, description = "Search results", body = SearchResponse),
        (status = 400, description = "Invalid request", body = ErrorResponse),
        (status = 502, description = "Upstream SPARQL failure", body = ErrorResponse),
        (status = 503, description = "Server overloaded", body = ErrorResponse),
        (status = 504, description = "Search timeout", body = ErrorResponse)
    )
)]
pub async fn search(
    State(state): State<AppState>,
    Json(req): Json<SearchRequest>,
) -> Result<Response, ApiError> {
    let req_started = Instant::now();
    let _permit = state
        .request_permits
        .try_acquire()
        .map_err(|_| reject_overloaded(&state, "search"))?;

    let prepared = prepare_search_request(&state, &req).await?;
    log::info!(
        "event=search state=start include_counts={} limit={} has_smiles={}",
        prepared.include_counts,
        prepared.limit,
        req.smiles
            .as_deref()
            .is_some_and(|smiles| !smiles.trim().is_empty()),
    );

    match cached_search_response(&state, &prepared).await {
        Ok(response) => {
            log::info!(
                "event=search state=success elapsed_ms={:.1} rows={} total_matches={}",
                req_started.elapsed().as_secs_f64() * 1000.0,
                response.rows.len(),
                response.total_matches,
            );
            let body = serde_json::to_vec(&SearchResponseView::from_cached(&response, &prepared))
                .map_err(|e| {
                ApiError::internal(format!("failed to serialize search response: {e}"))
            })?;
            Ok((
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/json")],
                body,
            )
                .into_response())
        }
        Err(err) => {
            log::warn!(
                "event=search state=error elapsed_ms={:.1} status={} message={}",
                req_started.elapsed().as_secs_f64() * 1000.0,
                err.status,
                err.message,
            );
            Err(err)
        }
    }
}

#[cfg(test)]
#[path = "search/tests.rs"]
mod tests;
