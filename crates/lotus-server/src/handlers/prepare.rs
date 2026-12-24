// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Shared request validation, upstream input resolution, and polite permit acquisition.

use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

use crate::{
    cache_key::build_export_cache_key,
    dto::SearchRequest,
    errors::ApiError,
    query_logic::{
        apply_request, build_execution_query_with, resolve_search_inputs, resolve_taxon_qid_cached,
    },
    state::{AppState, RuntimeMetrics, taxon_cache_get},
};

/// Retry delay advertised when upstream query slots are saturated.
pub(super) const UPSTREAM_RETRY_AFTER_SECS: u64 = 5;

/// Record overload metrics, log, and return the `503` response.
pub(super) fn reject_overloaded(state: &AppState, event: &'static str) -> ApiError {
    state
        .metrics
        .overload_rejections
        .fetch_add(1, Ordering::Relaxed);
    log::warn!("event={event} state=rejected reason=overloaded");
    ApiError::overloaded("Server is busy, retry shortly")
}

struct PreparedQuery {
    execution_query: String,
    resolved_taxon_qid: Option<String>,
    warning: Option<String>,
}

pub(super) struct PreparedSearchRequest {
    pub(super) execution_query: String,
    pub(super) resolved_taxon_qid: Option<String>,
    pub(super) warning: Option<String>,
    pub(super) limit: usize,
    pub(super) include_counts: bool,
}

pub(super) struct PreparedExportRequest {
    pub(super) query: String,
    pub(super) cache_key: String,
}

async fn with_optional_upstream_permit<T, Fut>(
    state: &AppState,
    needs_permit: bool,
    event: &'static str,
    phase: &'static str,
    timeout_msg: &'static str,
    fut: Fut,
) -> Result<T, ApiError>
where
    Fut: std::future::Future<Output = Result<T, ApiError>>,
{
    let permit = if needs_permit {
        Some(
            acquire_upstream_permit(
                &state.upstream_permits,
                state.upstream_queue_wait,
                &state.metrics,
            )
            .await?,
        )
    } else {
        None
    };
    let result = timeout(state.request_timeout, fut).await;
    drop(permit);
    result.map_err(|_| {
        state
            .metrics
            .request_timeouts
            .fetch_add(1, Ordering::Relaxed);
        log::warn!("event={event} state=timeout phase={phase}");
        ApiError::timed_out(timeout_msg)
    })?
}

async fn prepare_query(
    state: &AppState,
    req: &SearchRequest,
    event: &'static str,
) -> Result<PreparedQuery, ApiError> {
    let mut criteria = apply_request(req)?;
    if !criteria.is_searchable() {
        return Err(ApiError::bad_request(
            "Either taxon, smiles/structure, or reference must be provided",
        ));
    }

    let taxon_trimmed = criteria.taxon.trim();
    let (resolved_taxon_qid, warning) = if !taxon_trimmed.is_empty()
        && taxon_trimmed != "*"
        && !lotus_model::is_qid(taxon_trimmed)
        && let Some(cached) = taxon_cache_get(state, &taxon_trimmed.to_lowercase())
    {
        cached
    } else {
        let needs_permit = !taxon_trimmed.is_empty()
            && taxon_trimmed != "*"
            && !lotus_model::is_qid(taxon_trimmed);
        with_optional_upstream_permit(
            state,
            needs_permit,
            event,
            "taxon",
            "taxon resolution timed out",
            resolve_taxon_qid_cached(state, criteria.taxon.clone()),
        )
        .await?
    };

    apply_resolved_taxon(&mut criteria, resolved_taxon_qid.as_deref());

    let inputs_need_permit = lotus_search::inputs_require_lookup(&criteria);
    let resolved_inputs = with_optional_upstream_permit(
        state,
        inputs_need_permit,
        event,
        "inputs",
        "input resolution timed out",
        resolve_search_inputs(state, &criteria),
    )
    .await?;

    let execution_query =
        build_execution_query_with(&criteria, resolved_taxon_qid.as_deref(), &resolved_inputs);

    Ok(PreparedQuery {
        execution_query,
        resolved_taxon_qid,
        warning: with_input_notes(warning, &resolved_inputs.notes),
    })
}

/// The taxon warning followed by what resolving the other inputs had to say.
fn with_input_notes(warning: Option<String>, notes: &[lotus_search::InputNote]) -> Option<String> {
    let parts: Vec<String> = warning
        .into_iter()
        .chain(notes.iter().map(ToString::to_string))
        .collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

pub fn apply_resolved_taxon(
    criteria: &mut lotus_model::SearchCriteria,
    resolved_taxon_qid: Option<&str>,
) {
    if let Some(qid) = resolved_taxon_qid
        && qid != "*"
    {
        criteria.taxon = qid.to_string();
    }
}

pub(super) async fn prepare_search_request(
    state: &AppState,
    req: &SearchRequest,
) -> Result<PreparedSearchRequest, ApiError> {
    let prepared = prepare_query(state, req, "search").await?;
    Ok(PreparedSearchRequest {
        execution_query: prepared.execution_query,
        resolved_taxon_qid: prepared.resolved_taxon_qid,
        warning: prepared.warning,
        limit: req
            .limit
            .unwrap_or(state.default_limit)
            .clamp(1, lotus_explore_core::table_budget::API_MAX_SEARCH_ROWS),
        include_counts: req.include_counts.unwrap_or(true),
    })
}

pub(super) async fn prepare_export_request(
    state: &AppState,
    req: &SearchRequest,
) -> Result<PreparedExportRequest, ApiError> {
    let prepared = prepare_query(state, req, "export").await?;
    Ok(PreparedExportRequest {
        cache_key: build_export_cache_key(&prepared.execution_query),
        query: prepared.execution_query,
    })
}

/// Acquire one upstream `QLever` query slot, or shed with `503 Retry-After`.
pub async fn acquire_upstream_permit(
    permits: &Arc<Semaphore>,
    wait: Duration,
    metrics: &RuntimeMetrics,
) -> Result<OwnedSemaphorePermit, ApiError> {
    match timeout(wait, Arc::clone(permits).acquire_owned()).await {
        Ok(Ok(permit)) => Ok(permit),
        Ok(Err(_closed)) => Err(ApiError::internal("the server is shutting down")),
        Err(_) => {
            metrics.upstream_shed.fetch_add(1, Ordering::Relaxed);
            log::warn!(
                "event=search state=shed reason=upstream_budget wait_ms={}",
                wait.as_millis()
            );
            Err(ApiError::upstream_overloaded(
                "Every query slot to the public endpoint is busy. Retry in a few seconds.",
                UPSTREAM_RETRY_AFTER_SECS,
            ))
        }
    }
}

#[cfg(test)]
#[path = "prepare/tests.rs"]
mod tests;
