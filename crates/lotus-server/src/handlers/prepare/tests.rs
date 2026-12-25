// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for request preparation, clamping, and upstream permit acquisition.

#![expect(
    clippy::expect_used,
    reason = "test fixtures and request setup use expect for concise failure context"
)]

use super::*;
use crate::{config::AppConfig, state::taxon_cache_put};
use axum::http::StatusCode;

fn test_state() -> AppState {
    let config = AppConfig::from_provider(|name| match name {
        "UPSTREAM_CONCURRENCY" => Some("1".to_string()),
        "REQUEST_TIMEOUT_MS" => Some("4000".to_string()),
        _ => None,
    })
    .expect("test config");
    let mut state = AppState::new(&config);
    state.upstream_queue_wait = Duration::from_millis(5);
    state
}

#[test]
fn reject_overloaded_records_metric_and_returns_503() {
    let state = test_state();
    let err = reject_overloaded(&state, "search");
    assert_eq!(
        err.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "overload rejection must return 503"
    );
    assert_eq!(
        state.metrics.overload_rejections.load(Ordering::Relaxed),
        1,
        "overload rejection must increment metric"
    );
}

#[test]
fn apply_resolved_taxon_only_overwrites_non_wildcard_qids() {
    let mut criteria = lotus_model::SearchCriteria {
        taxon: "Gentiana".to_string(),
        ..lotus_model::SearchCriteria::up_to_year(2026)
    };
    apply_resolved_taxon(&mut criteria, None);
    assert_eq!(
        criteria.taxon, "Gentiana",
        "None must preserve original taxon"
    );

    apply_resolved_taxon(&mut criteria, Some("*"));
    assert_eq!(
        criteria.taxon, "Gentiana",
        "wildcard must not overwrite taxon"
    );

    apply_resolved_taxon(&mut criteria, Some("Q158572"));
    assert_eq!(
        criteria.taxon, "Q158572",
        "concrete QID must overwrite taxon"
    );
}

#[tokio::test]
async fn acquire_upstream_permit_handles_available_timeout_and_closed() {
    let state = test_state();
    let permit = acquire_upstream_permit(
        &state.upstream_permits,
        state.upstream_queue_wait,
        &state.metrics,
    )
    .await
    .expect("first permit must succeed");

    let err_shed = acquire_upstream_permit(
        &state.upstream_permits,
        state.upstream_queue_wait,
        &state.metrics,
    )
    .await
    .err();
    assert_eq!(
        err_shed.as_ref().map(|e| e.status),
        Some(StatusCode::SERVICE_UNAVAILABLE),
        "saturated permit wait must shed with 503"
    );
    assert_eq!(
        err_shed.and_then(|e| e.retry_after),
        Some(UPSTREAM_RETRY_AFTER_SECS),
        "shed error must carry Retry-After"
    );
    assert_eq!(
        state.metrics.upstream_shed.load(Ordering::Relaxed),
        1,
        "shed must increment upstream_shed counter"
    );

    drop(permit);
    state.upstream_permits.close();
    let err_closed = acquire_upstream_permit(
        &state.upstream_permits,
        state.upstream_queue_wait,
        &state.metrics,
    )
    .await
    .err();
    assert_eq!(
        err_closed.map(|e| e.status),
        Some(StatusCode::INTERNAL_SERVER_ERROR),
        "closed semaphore must return 500"
    );
}

#[tokio::test]
async fn prepare_search_and_export_clamp_limits_and_bypass_permits_for_cached_or_qid() {
    let state = test_state();

    let empty_req: SearchRequest = serde_json::from_str("{}").expect("deserialize empty");
    let err = prepare_search_request(&state, &empty_req).await.err();
    assert_eq!(
        err.map(|e| e.status),
        Some(StatusCode::BAD_REQUEST),
        "empty search request must return 400"
    );

    let held = state
        .upstream_permits
        .clone()
        .acquire_owned()
        .await
        .expect("acquire upstream permit");

    let req_min: SearchRequest =
        serde_json::from_str(r#"{"taxon":"Q42","limit":0,"include_counts":false}"#)
            .expect("deserialize min request");
    let prepared_min = prepare_search_request(&state, &req_min)
        .await
        .expect("QID request must bypass permit");
    assert_eq!(prepared_min.limit, 1, "limit 0 must clamp up to 1");
    assert!(
        !prepared_min.include_counts,
        "explicit include_counts=false must be preserved"
    );

    let req_max: SearchRequest =
        serde_json::from_str(r#"{"taxon":"*","limit":99999999}"#).expect("deserialize max request");
    let prepared_max = prepare_search_request(&state, &req_max)
        .await
        .expect("wildcard request must bypass permit");
    assert_eq!(
        prepared_max.limit,
        lotus_explore_core::table_budget::API_MAX_SEARCH_ROWS,
        "excessive limit must clamp to API_MAX_SEARCH_ROWS"
    );
    assert!(
        prepared_max.include_counts,
        "include_counts must default to true"
    );

    taxon_cache_put(&state, "Rosa".into(), (Some("Q34687".into()), None));
    let req_export: SearchRequest =
        serde_json::from_str(r#"{"taxon":"Rosa"}"#).expect("deserialize export request");
    let prepared_export = prepare_export_request(&state, &req_export)
        .await
        .expect("cached taxon export must bypass permit");
    assert!(
        !prepared_export.cache_key.is_empty() && prepared_export.query.contains("Q34687"),
        "prepared export must include resolved QID and cache key"
    );

    let req_uncached: SearchRequest = serde_json::from_str(r#"{"taxon":"Uncached taxon"}"#)
        .expect("deserialize uncached request");
    let err_shed = prepare_search_request(&state, &req_uncached).await.err();
    assert_eq!(
        err_shed.map(|e| e.status),
        Some(StatusCode::SERVICE_UNAVAILABLE),
        "uncached taxon name must shed when upstream slots are busy"
    );

    drop(held);
}

#[test]
fn input_notes_join_the_taxon_warning() {
    let notes = [lotus_search::InputNote::StructureCapped { limit: 500 }];
    let joined = with_input_notes(Some("taxon note".into()), &notes).unwrap_or_default();
    assert!(
        joined.starts_with("taxon note; ") && joined.contains("more than 500 compounds"),
        "{joined}"
    );
    assert_eq!(with_input_notes(None, &[]), None);
}

#[tokio::test]
async fn taxon_cache_does_not_leak_standardization_warning_across_case_spellings() {
    let state = test_state();
    let warning = "taxon \"gentiana lutea\" was read as \"Gentiana lutea\"".to_string();
    taxon_cache_put(
        &state,
        "gentiana lutea".into(),
        (Some("Q158572".into()), Some(warning.clone())),
    );
    let lower = crate::query_logic::resolve_taxon_qid_cached(&state, "gentiana lutea".into())
        .await
        .expect("exact lowercase spelling hits cache");
    assert_eq!(lower.1.as_deref(), Some(warning.as_str()));

    let held = state
        .upstream_permits
        .clone()
        .acquire_owned()
        .await
        .expect("hold permit so cache hit bypasses network and cache miss sheds");
    let proper_req: SearchRequest =
        serde_json::from_str(r#"{"taxon":"Gentiana lutea"}"#).expect("deserialize proper case");
    let err = prepare_search_request(&state, &proper_req).await.err();
    assert_eq!(
        err.map(|e| e.status),
        Some(StatusCode::SERVICE_UNAVAILABLE),
        "properly capitalized spelling must not hit lowercase warning cache entry"
    );
    drop(held);
}
