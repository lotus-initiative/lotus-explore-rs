// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `lotus-server::services` response assembly and count fallbacks.

#![expect(
    clippy::expect_used,
    reason = "test assertions use expect for concise error context"
)]

use super::*;
use axum::http::StatusCode;
use lotus_search::FetchError;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const DISPLAY_CSV: &[u8] = b"compound,compoundLabel,inchikey,smiles,exact_mass,formula,taxon,taxonLabel,r,reference_node,reference_title,doi,year,statement\n\
http://www.wikidata.org/entity/Q1,Comp1,IK1,C,12.0,CH4,http://www.wikidata.org/entity/Q42,Tax1,http://www.wikidata.org/entity/Q9,ref1,Title,10.1/a,2024,stmt1\n";
const COUNTS_CSV: &[u8] =
    b"n_compounds,n_taxa,n_references,n_entries,n_entries_unique\n10,2,5,25,20\n";

fn sample_stats() -> DatasetStats {
    DatasetStats {
        n_compounds: 1,
        n_taxa: 1,
        n_references: 1,
        n_entries: 1,
        n_entries_unique: 1,
        n_skeletons: 0,
    }
}

#[test]
fn resolve_count_stats_falls_back_only_when_uncapped() {
    let exact = DatasetStats {
        n_compounds: 10,
        n_taxa: 5,
        n_references: 8,
        n_entries: 12,
        n_entries_unique: 11,
        n_skeletons: 0,
    };
    let ok = resolve_count_stats(true, sample_stats(), Ok(exact)).expect("Ok stats pass through");
    assert_eq!(ok.n_entries, 12, "Ok stats must override fallback");

    let fallback = resolve_count_stats(
        false,
        sample_stats(),
        Err(ApiError::timed_out("count timed out")),
    )
    .expect("uncapped count failure must fall back");
    assert_eq!(
        fallback.n_entries, 1,
        "uncapped fallback must return display stats"
    );

    let err = resolve_count_stats(
        true,
        sample_stats(),
        Err(ApiError::timed_out("count timed out")),
    )
    .err();
    assert_eq!(
        err.map(|e| e.status),
        Some(StatusCode::GATEWAY_TIMEOUT),
        "capped count failure must propagate error"
    );
}

#[tokio::test]
async fn build_search_response_with_handles_counts_and_uncapped_fallback() {
    let base_query = lotus_query::compounds_by_taxon_query("Q42");

    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = Arc::clone(&calls);
    let resp_no_counts = build_search_response_with(
        &base_query,
        5,
        false,
        Some("Q42".into()),
        Some("note".into()),
        move |_| {
            let calls_inner = Arc::clone(&calls_ref);
            async move {
                calls_inner.fetch_add(1, Ordering::SeqCst);
                Ok(DISPLAY_CSV.to_vec())
            }
        },
    )
    .await
    .expect("include_counts=false failed");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "include_counts=false must only execute display query"
    );
    assert_eq!(resp_no_counts.rows.len(), 1, "expected 1 display row");
    assert_eq!(
        resp_no_counts.total_matches, 1,
        "without counts, total_matches equals display row count"
    );

    let resp_counts =
        build_search_response_with(&base_query, 5, true, None, None, |q| async move {
            if q.contains("COUNT(") {
                Ok(COUNTS_CSV.to_vec())
            } else {
                Ok(DISPLAY_CSV.to_vec())
            }
        })
        .await
        .expect("include_counts=true failed");
    assert_eq!(
        resp_counts.total_matches, 25,
        "total_matches must come from count query"
    );
    assert_eq!(
        resp_counts.stats.compounds, 10,
        "stats must come from count query"
    );

    let resp_fallback =
        build_search_response_with(&base_query, 5, true, None, None, |q| async move {
            if q.contains("COUNT(") {
                Err(ApiError::from_fetch(
                    "count query failed",
                    FetchError::Network("count failed".into()),
                ))
            } else {
                Ok(DISPLAY_CSV.to_vec())
            }
        })
        .await
        .expect("uncapped count fallback failed");
    assert_eq!(
        resp_fallback.total_matches, 1,
        "uncapped count error must fall back to display stats"
    );
}

#[tokio::test]
async fn build_search_response_with_propagates_fetch_and_parse_errors() {
    let base_query = lotus_query::compounds_by_taxon_query("Q42");

    let err_capped = build_search_response_with(&base_query, 0, true, None, None, |q| async move {
        if q.contains("COUNT(") {
            Err(ApiError::from_fetch(
                "count query failed",
                FetchError::Network("count failed".into()),
            ))
        } else {
            Ok(DISPLAY_CSV.to_vec())
        }
    })
    .await
    .err();
    assert_eq!(
        err_capped.map(|e| e.status),
        Some(StatusCode::BAD_GATEWAY),
        "capped count fetch error must return 502"
    );

    let err_display_timeout =
        build_search_response_with(&base_query, 5, false, None, None, |_| async move {
            Err(ApiError::from_fetch(
                "display query failed",
                FetchError::TimedOut {
                    budget: Some("30s".into()),
                    message: "timed out".into(),
                },
            ))
        })
        .await
        .err();
    assert_eq!(
        err_display_timeout.map(|e| e.status),
        Some(StatusCode::GATEWAY_TIMEOUT),
        "display fetch timeout must return 504"
    );

    let err_display_parse =
        build_search_response_with(&base_query, 5, false, None, None, |_| async move {
            Ok(vec![0xff, 0xfe])
        })
        .await
        .err();
    assert_eq!(
        err_display_parse.map(|e| e.status),
        Some(StatusCode::BAD_GATEWAY),
        "display parse failure must return 502"
    );

    let err_count_parse =
        build_search_response_with(&base_query, 0, true, None, None, |q| async move {
            if q.contains("COUNT(") {
                Ok(b"not,counts\n".to_vec())
            } else {
                Ok(DISPLAY_CSV.to_vec())
            }
        })
        .await
        .err();
    assert_eq!(
        err_count_parse.map(|e| e.status),
        Some(StatusCode::BAD_GATEWAY),
        "count parse failure when capped must return 502"
    );
}

#[tokio::test]
async fn include_counts_respects_single_upstream_permit_without_deadlock() {
    let config = crate::config::AppConfig::from_provider(|name| match name {
        "UPSTREAM_CONCURRENCY" => Some("1".to_string()),
        "REQUEST_TIMEOUT_MS" => Some("2000".to_string()),
        _ => None,
    })
    .expect("test config");
    let state = AppState::new(&config);
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));

    let base_query = lotus_query::compounds_by_taxon_query("Q42");
    let resp = build_search_response_with(&base_query, 5, true, None, None, |q| {
        let state_ref = state.clone();
        let in_flight = Arc::clone(&in_flight);
        let peak = Arc::clone(&peak);
        async move {
            let _permit = acquire_upstream_permit(
                &state_ref.upstream_permits,
                state_ref.upstream_queue_wait,
                &state_ref.metrics,
            )
            .await?;
            let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            tokio::task::yield_now().await;
            in_flight.fetch_sub(1, Ordering::SeqCst);
            if q.contains("COUNT(") {
                Ok(COUNTS_CSV.to_vec())
            } else {
                Ok(DISPLAY_CSV.to_vec())
            }
        }
    })
    .await
    .expect("single-permit counted search must complete without deadlock");

    assert_eq!(resp.total_matches, 25);
    assert_eq!(
        peak.load(Ordering::SeqCst),
        1,
        "upstream concurrency=1 must serialize display and count queries cleanly"
    );
}

#[test]
fn a_rate_limit_refusal_tells_the_caller_when_to_come_back() {
    let err = ApiError::from_fetch(
        "search failed",
        FetchError::Http {
            status: 429,
            message: "rate limited (retry in 7s)".into(),
        },
    );
    assert_eq!(err.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(err.retry_after, Some(7));
}

#[tokio::test]
async fn include_counts_false_requests_exact_limit_without_probe_row() {
    const TWO_ROWS_CSV: &[u8] = b"compound,compoundLabel,inchikey,smiles,exact_mass,formula,taxon,taxonLabel,r,reference_node,reference_title,doi,year,statement\n\
http://www.wikidata.org/entity/Q1,Comp1,IK1,C,12.0,CH4,http://www.wikidata.org/entity/Q42,Tax1,http://www.wikidata.org/entity/Q9,ref1,Title,10.1/a,2024,stmt1\n\
http://www.wikidata.org/entity/Q2,Comp2,IK2,CC,26.0,C2H6,http://www.wikidata.org/entity/Q42,Tax1,http://www.wikidata.org/entity/Q9,ref1,Title,10.1/a,2024,stmt2\n";
    let base_query = lotus_query::compounds_by_taxon_query("Q42");
    let resp = build_search_response_with(&base_query, 1, false, None, None, |q| async move {
        if q.contains("LIMIT 2") {
            Ok(TWO_ROWS_CSV.to_vec())
        } else {
            assert!(
                q.contains("LIMIT 1"),
                "include_counts=false must request exact LIMIT 1: {q}"
            );
            Ok(DISPLAY_CSV.to_vec())
        }
    })
    .await
    .expect("include_counts=false succeeds");
    assert_eq!(resp.rows.len(), 1, "limit=1 must return 1 row");
    assert_eq!(
        resp.total_matches, 1,
        "total_matches must match displayed rows without probe row"
    );
    assert_eq!(
        resp.stats.compounds, 1,
        "stats must not count a dropped probe row"
    );
}
