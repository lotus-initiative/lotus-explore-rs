// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! When a stream waits out a refusal, falls back, or splits a query.

#![allow(clippy::expect_used)]

use std::cell::Cell;
use std::time::Duration;

use lotus_model::SearchCriteria;
use lotus_query::needs_split_occurrences;
use lotus_search::testing::Scripted;
use lotus_search::{
    FetchError, SplitHooks, build_base_query, retry_rate_limited_in_place, stream_columnar,
};

/// A query the route would try whole.
const QUERY: &str = "SELECT ?compound WHERE { ?compound wdt:P31 wd:Q11365 }";

fn refused_once(calls: &Cell<u32>) -> impl Future<Output = Result<u32, FetchError>> {
    let n = calls.get() + 1;
    calls.set(n);
    async move {
        if n == 1 {
            Err(FetchError::Http {
                status: 429,
                message: "rate limited (retry in 2s)".into(),
            })
        } else {
            Ok(n)
        }
    }
}

#[tokio::test]
async fn a_short_refusal_is_waited_out_and_tried_once_more() {
    let http = Scripted::new(vec![]).with_pause();
    let calls = Cell::new(0);

    let answer = retry_rate_limited_in_place(&http, || refused_once(&calls)).await;

    assert_eq!(answer.ok(), Some(2));
    let pauses = http.pauses();
    assert_eq!(pauses.len(), 1);
    assert!(
        pauses
            .first()
            .is_some_and(|wait| *wait > Duration::from_secs(2)),
        "the wait covers the hint and a margin: {pauses:?}"
    );
}

#[tokio::test]
async fn a_transport_without_a_clock_gives_the_refusal_back() {
    let http = Scripted::new(vec![]);
    let calls = Cell::new(0);

    let answer = retry_rate_limited_in_place(&http, || refused_once(&calls)).await;

    assert!(answer.is_err_and(|err| err.is_rate_limited()));
    assert_eq!(calls.get(), 1);
}

#[test]
fn the_default_hooks_never_force_a_split() {
    assert!(!SplitHooks::force_split(&(), QUERY));
}

/// A real search under one genus: narrow enough to be tried whole, and with
/// the full projection that a split narrows.
fn narrow_query() -> String {
    let criteria = SearchCriteria {
        taxon: "Gentiana".to_owned(),
        ..SearchCriteria::up_to_year(2026)
    };
    let query = build_base_query(&criteria, Some("Q144011"));
    assert!(!needs_split_occurrences(&query), "{query}");
    query
}

async fn stream(http: &Scripted) -> Result<usize, FetchError> {
    stream_columnar(http, &narrow_query(), &mut |_| {}, &mut ())
        .await
        .map(|streamed| streamed.set.row_count())
}

#[tokio::test]
async fn an_ordinary_refusal_neither_falls_back_nor_splits() {
    let http = Scripted::new(vec![(400, "bad query")]);

    let error = stream(&http).await.expect_err("a 400 is not an answer");

    assert_eq!(error.status(), Some(400), "{error:?}");
    assert_eq!(http.call_count(), 1, "{:?}", http.queries());
}

#[tokio::test]
async fn a_query_that_ran_out_of_time_is_split() {
    let http = Scripted::new(vec![(429, r#"{"exception":"Operation timed out"}"#)]);

    let _ = stream(&http).await;

    let queries = http.queries();
    assert!(queries.len() >= 2, "{queries:?}");
    assert_ne!(
        queries.first(),
        queries.get(1),
        "the retry is the split query"
    );
}

#[tokio::test]
async fn a_truncated_answer_is_split() {
    let http = Scripted::new(vec![(200, "compound\nQ1\n")]).with_bodies_cut_short();

    let _ = stream(&http).await;

    let queries = http.queries();
    assert!(queries.len() >= 2, "{queries:?}");
    assert_ne!(
        queries.first(),
        queries.get(1),
        "the retry is the split query"
    );
}
