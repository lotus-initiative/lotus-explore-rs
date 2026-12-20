// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `hybrid`, in their own file.

use super::*;

#[test]
fn map_fetch_error_preserves_http_status_and_body() {
    let mapped = map_fetch_error(FetchError::Http {
        status: 400,
        message: "invalid query".to_string(),
    });
    assert_eq!(
        mapped,
        RepositoryError::Http {
            status: 400,
            body: "invalid query".to_string(),
        }
    );
}

#[test]
fn map_fetch_error_keeps_network_as_network() {
    let mapped = map_fetch_error(FetchError::Network("timeout".to_string()));
    assert!(matches!(mapped, RepositoryError::Network(_)));
}

#[test]
fn qlever_unavailability_includes_502_and_network_failures() {
    let gateway = FetchError::Http {
        status: 502,
        message: "upstream gateway error (HTML payload)".into(),
    };
    assert!(gateway.is_endpoint_unavailable());
    assert!(FetchError::Network("connection failed".into()).is_endpoint_unavailable());
    assert!(
        !FetchError::Http {
            status: 500,
            message: "boom".into()
        }
        .is_endpoint_unavailable()
    );
    assert!(
        !FetchError::Http {
            status: 400,
            message: "bad query".into()
        }
        .is_endpoint_unavailable()
    );
    assert!(!FetchError::Empty.is_endpoint_unavailable());
    assert!(
        FetchError::Http {
            status: 429,
            message: "Too Many Requests".into()
        }
        .is_endpoint_unavailable(),
        "a rate-limited QLever is skipped for WDQS"
    );
}

#[test]
fn prepare_wdqs_fallback_query_routes_scholarly_and_main_queries() {
    reset_wdqs_fallback_flag();
    let doi_query = lotus_query::reference_by_doi_query("10.1000/xyz");
    let (endpoint, rewritten) = prepare_wdqs_fallback_query(&doi_query);
    assert_eq!(endpoint, lotus_model::WDQS_SCHOLARLY);
    assert_eq!(rewritten, doi_query);

    reset_wdqs_fallback_flag();
    let taxon_query = lotus_query::compounds_by_taxon_query("Q16521");
    let (endpoint, rewritten) = prepare_wdqs_fallback_query(&taxon_query);
    assert_eq!(endpoint, lotus_model::WDQS_WIKIDATA);
    assert!(
        rewritten.contains("SERVICE <https://query-scholarly-next.wikidata.org/sparql>"),
        "{rewritten}"
    );
    reset_wdqs_fallback_flag();
}

/// A query that ran out of time must reach the retry planner as too expensive,
/// whatever the endpoint wrote in its message: `WDQS`'s is the echoed query, not
/// `QLever`'s "Operation timed out". Read as a rate limit, it was retried at the
/// full time budget each time.
#[test]
fn a_timed_out_query_is_too_expensive_whatever_its_message() {
    for message in ["Operation timed out", "SPARQL-QUERY: queryStr=SELECT ?x"] {
        let mapped = map_fetch_error(lotus_search::FetchError::TimedOut {
            budget: None,
            message: message.into(),
        });
        let kind = lotus_explore_core::explore::transport_classification::classify_transport_error(
            &mapped,
        );
        assert_eq!(
            kind,
            lotus_explore_core::explore::transport_classification::TransportFailureKind::QueryTooExpensive,
            "{message}"
        );
    }
}
