// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Tests for `POST /v1/search` handler, cache hits, coalescing, and shedding.

#![expect(
    clippy::expect_used,
    reason = "test fixtures and request setup use expect for concise failure context"
)]

use super::*;
use crate::{
    config::AppConfig,
    dto::SearchStats,
    state::{search_cache_put, taxon_cache_put},
};
use axum::http::StatusCode;
use lotus_model::DatasetStats;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::time::Duration;

fn test_state() -> AppState {
    let config = AppConfig::from_provider(|name| match name {
        "REQUEST_TIMEOUT_MS" => Some("500".to_string()),
        _ => None,
    })
    .expect("test config");
    AppState::new(&config)
}

fn sample_response(query: &str) -> SearchResponse {
    SearchResponse {
        resolved_taxon_qid: None,
        warning: None,
        query: query.to_string(),
        rows: Vec::new(),
        total_matches: 7,
        stats: SearchStats::from(DatasetStats {
            n_compounds: 2,
            n_taxa: 1,
            n_references: 3,
            n_entries: 7,
            n_entries_unique: 5,
            n_skeletons: 0,
        }),
    }
}

fn sample_prepared(query: &str) -> PreparedSearchRequest {
    PreparedSearchRequest {
        execution_query: query.to_string(),
        resolved_taxon_qid: Some("Q158572".to_string()),
        warning: Some("resolved from cache".to_string()),
        limit: 50,
        include_counts: true,
    }
}

#[test]
fn attach_caller_context_sets_taxon_and_warning() {
    let resp = attach_caller_context(
        Arc::new(sample_response("SELECT 1")),
        &sample_prepared("SELECT 1"),
    );
    assert_eq!(
        resp.resolved_taxon_qid.as_deref(),
        Some("Q158572"),
        "caller taxon QID must be attached"
    );
    assert_eq!(
        resp.warning.as_deref(),
        Some("resolved from cache"),
        "caller warning must be attached"
    );
}

#[tokio::test]
async fn cached_search_response_with_hits_prepopulated_cache() {
    let state = test_state();
    let prepared = sample_prepared("SELECT ?c WHERE { ?c a ?t }");
    let key = build_search_cache_key(
        &prepared.execution_query,
        prepared.limit,
        prepared.include_counts,
    );

    search_cache_put(
        &state,
        key,
        Arc::new(sample_response(&prepared.execution_query)),
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_hit = Arc::clone(&calls);
    let hit = cached_search_response_with(&state, &prepared, move |q, _, _| async move {
        calls_hit.fetch_add(1, AtomicOrdering::SeqCst);
        Ok(sample_response(&q))
    })
    .await
    .expect("cache hit failed");
    assert_eq!(
        calls.load(AtomicOrdering::SeqCst),
        0,
        "cache hit must not invoke fetch_fn"
    );
    assert_eq!(
        hit.resolved_taxon_qid.as_deref(),
        Some("Q158572"),
        "cache hit must attach caller context"
    );
    assert_eq!(
        state
            .metrics
            .search_cache_hits
            .load(AtomicOrdering::Relaxed),
        1,
        "cache hit must increment search_cache_hits"
    );
}

#[tokio::test]
async fn cached_search_response_with_coalesces_concurrent_misses() {
    let fresh_state = test_state();
    let shared_calls = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let started_tx = Arc::new(std::sync::Mutex::new(Some(started_tx)));
    let release_rx = Arc::new(tokio::sync::Mutex::new(Some(release_rx)));
    let calls_a = Arc::clone(&shared_calls);
    let state_a = fresh_state.clone();
    let prep_a = sample_prepared("SELECT ?c WHERE { ?c wdt:P235 ?ik }");
    let task_a = tokio::spawn(async move {
        cached_search_response_with(&state_a, &prep_a, move |q, _, _| async move {
            calls_a.fetch_add(1, AtomicOrdering::SeqCst);
            if let Ok(mut guard) = started_tx.lock()
                && let Some(tx) = guard.take()
            {
                let _ = tx.send(());
            }
            let rx = {
                let mut guard = release_rx.lock().await;
                guard.take()
            };
            if let Some(rx) = rx {
                let _ = rx.await;
            }
            Ok(sample_response(&q))
        })
        .await
    });

    assert!(
        started_rx.await.is_ok(),
        "leader must enter fetch_fn before follower starts"
    );

    let calls_b = Arc::clone(&shared_calls);
    let state_b = fresh_state.clone();
    let prep_b = sample_prepared("SELECT ?c WHERE { ?c wdt:P235 ?ik }");
    let task_b = tokio::spawn(async move {
        cached_search_response_with(&state_b, &prep_b, move |q, _, _| async move {
            calls_b.fetch_add(1, AtomicOrdering::SeqCst);
            Ok(sample_response(&q))
        })
        .await
    });

    for _ in 0..200 {
        if fresh_state
            .metrics
            .search_inflight_waits
            .load(AtomicOrdering::Relaxed)
            == 1
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let _ = release_tx.send(());

    let (res_a, res_b) = tokio::join!(task_a, task_b);
    assert!(
        res_a.is_ok_and(|inner| inner.is_ok()),
        "leader request must succeed"
    );
    assert!(
        res_b.is_ok_and(|inner| inner.is_ok()),
        "coalesced follower request must succeed"
    );
    assert_eq!(
        shared_calls.load(AtomicOrdering::SeqCst),
        1,
        "coalesced requests must execute fetch_fn exactly once"
    );
    assert_eq!(
        fresh_state
            .metrics
            .search_upstream_hits
            .load(AtomicOrdering::Relaxed),
        1,
        "leader must increment search_upstream_hits"
    );
    assert_eq!(
        fresh_state
            .metrics
            .search_inflight_waits
            .load(AtomicOrdering::Relaxed),
        1,
        "follower must increment search_inflight_waits"
    );
}

#[tokio::test]
async fn cached_search_response_with_handles_timeout_closed_semaphore_and_upstream_error() {
    let mut state = test_state();
    state.request_timeout = Duration::from_millis(10);
    let prepared = sample_prepared("SELECT ?slow WHERE {}");
    let err = cached_search_response_with(&state, &prepared, |_, _, _| async move {
        std::future::pending::<Result<SearchResponse, ApiError>>().await
    })
    .await
    .err();
    assert_eq!(
        err.map(|e| e.status),
        Some(StatusCode::GATEWAY_TIMEOUT),
        "timed-out execution must return 504"
    );
    assert_eq!(
        state.metrics.request_timeouts.load(AtomicOrdering::Relaxed),
        1,
        "timeout must increment request_timeouts"
    );

    let closed_state = test_state();
    closed_state.upstream_permits.close();
    let err_closed = crate::services::build_search_response(
        &closed_state,
        &prepared.execution_query,
        prepared.limit,
        prepared.include_counts,
        None,
        None,
    )
    .await
    .err();
    assert_eq!(
        err_closed.map(|e| e.status),
        Some(StatusCode::INTERNAL_SERVER_ERROR),
        "closed upstream semaphore must return 500"
    );

    let err_state = test_state();
    let err_upstream = cached_search_response_with(&err_state, &prepared, |_, _, _| async move {
        Err(ApiError::upstream("bad gateway from mock"))
    })
    .await
    .err();
    assert_eq!(
        err_upstream.map(|e| e.status),
        Some(StatusCode::BAD_GATEWAY),
        "upstream error must propagate"
    );
    let cache_key = build_search_cache_key(
        &prepared.execution_query,
        prepared.limit,
        prepared.include_counts,
    );
    assert!(
        search_cache_get(&err_state, &cache_key).is_none(),
        "failed search must not be cached"
    );
}

#[tokio::test]
async fn search_handler_covers_overload_cache_hit_and_error_paths() {
    let state = test_state();
    let req: SearchRequest = serde_json::from_str(r#"{"taxon":"Gentiana lutea","limit":25}"#)
        .expect("deserialize request");

    let permits = state.request_permits.available_permits();
    let held = state
        .request_permits
        .acquire_many(u32::try_from(permits).unwrap_or(u32::MAX))
        .await
        .expect("acquire request permits");
    let err = search(State(state.clone()), Json(req)).await.err();
    assert_eq!(
        err.map(|e| e.status),
        Some(StatusCode::SERVICE_UNAVAILABLE),
        "saturated request permits must return 503"
    );
    drop(held);

    taxon_cache_put(
        &state,
        "gentiana lutea".into(),
        (Some("Q2598745".into()), Some("cached note".into())),
    );
    let req_ok: SearchRequest =
        serde_json::from_str(r#"{"taxon":"Gentiana lutea","limit":25,"include_counts":false}"#)
            .expect("deserialize ok request");
    let prepared = prepare_search_request(&state, &req_ok)
        .await
        .expect("prepare request");
    let key = build_search_cache_key(
        &prepared.execution_query,
        prepared.limit,
        prepared.include_counts,
    );
    search_cache_put(
        &state,
        key,
        Arc::new(sample_response(&prepared.execution_query)),
    );

    let response = search(State(state.clone()), Json(req_ok))
        .await
        .expect("cached search handler must succeed");
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read cached search response body");
    let resp: serde_json::Value =
        serde_json::from_slice(&body).expect("deserialize cached search response");
    assert_eq!(
        resp.get("resolved_taxon_qid")
            .and_then(serde_json::Value::as_str),
        Some("Q2598745"),
        "handler must return resolved taxon QID"
    );
    assert_eq!(
        resp.get("warning").and_then(serde_json::Value::as_str),
        Some("cached note"),
        "handler must return warning"
    );

    state.upstream_permits.close();
    let req_err: SearchRequest =
        serde_json::from_str(r#"{"taxon":"Q42","limit":10}"#).expect("deserialize err request");
    let err_closed = search(State(state), Json(req_err)).await.err();
    assert_eq!(
        err_closed.map(|e| e.status),
        Some(StatusCode::INTERNAL_SERVER_ERROR),
        "closed upstream permit during search must return 500"
    );
}
