// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The public-API tests for `execute`, restored from `src/execute/tests.rs`.

use lotus_search::testing::Scripted;
use lotus_search::{Endpoint, FetchError, ResponseFormat, Service, execute, execute_with_fallback};

const QLEVER_WIKIDATA: &str = "https://qlever.dev/api/wikidata";
const WDQS_WIKIDATA: &str = "https://query-next.wikidata.org/sparql";
const WDQS_SCHOLARLY: &str = "https://query-scholarly-next.wikidata.org/sparql";

#[test]
fn the_services_are_the_three_public_endpoints() {
    assert!(Service::Qlever.url().contains("qlever"));
    assert!(Service::Wdqs.url().contains("query-next.wikidata.org"));
    assert!(
        Service::Scholarly
            .url()
            .contains("query-scholarly-next.wikidata.org")
    );
}

#[test]
fn an_endpoint_reports_the_url_it_will_use() {
    let endpoint = Endpoint::from_env(Service::Qlever, |_| None);
    assert_eq!(endpoint.url(), Service::Qlever.url());
    assert_eq!(endpoint.service(), Service::Qlever);
}

/// Each service names itself, its URL and its override, and the three are
/// distinct.
#[test]
fn every_service_names_itself_and_its_endpoint() {
    let cases = [
        (
            Service::Qlever,
            QLEVER_WIKIDATA,
            "LOTUS_QLEVER_ENDPOINT",
            "QLever",
        ),
        (
            Service::Wdqs,
            WDQS_WIKIDATA,
            "LOTUS_WDQS_ENDPOINT",
            "Wikidata Query Service",
        ),
        (
            Service::Scholarly,
            WDQS_SCHOLARLY,
            "LOTUS_WDQS_SCHOLARLY_ENDPOINT",
            "Wikidata Query Service (scholarly subgraph)",
        ),
    ];

    for (service, url, variable, name) in cases {
        assert_eq!(service.url(), url, "{service:?} url");
        assert_eq!(
            service
                .target_from(|var| (var == variable).then(|| "https://override.test".to_string())),
            "https://override.test",
            "{service:?} override variable {variable}"
        );
        assert_eq!(service.name(), name, "{service:?} provenance name");
        assert_eq!(
            service.to_string(),
            name,
            "{service:?} Display must be its provenance name, since that is what it is for"
        );
        let expected = service.target_from(|var| std::env::var(var).ok());
        assert_eq!(
            service.target(),
            expected,
            "{service:?} target must delegate to target_from(std::env::var)"
        );
    }

    for (label, values) in [
        ("url", cases.map(|(_, url, _, _)| url)),
        ("variable", cases.map(|(_, _, variable, _)| variable)),
        ("name", cases.map(|(_, _, _, name)| name)),
    ] {
        let mut distinct = values.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), cases.len(), "two services share a {label}");
    }
}

/// Only an *unreachable* endpoint falls back to the other service.
#[test]
fn only_an_unreachable_endpoint_falls_back() {
    let dropped = FetchError::Network("connection reset".into());
    assert!(
        dropped.is_endpoint_unavailable(),
        "an unreachable endpoint is exactly when to try the other service"
    );

    let gateway = FetchError::Http {
        status: 502,
        message: "bad gateway".into(),
    };
    assert!(
        gateway.is_endpoint_unavailable(),
        "502 means the endpoint behind the gateway is the problem"
    );

    let rejected = FetchError::Http {
        status: 400,
        message: "syntax error".into(),
    };
    assert!(
        !rejected.is_endpoint_unavailable(),
        "a rejected query must not be retried against a second service"
    );

    let cancelled = FetchError::TimedOut {
        budget: Some("30s".into()),
        message: "Operation timed out".into(),
    };
    assert!(
        !cancelled.is_endpoint_unavailable(),
        "a query that ran out of time is not an outage"
    );

    let malformed = FetchError::Parse("not csv".into());
    assert!(
        !malformed.is_endpoint_unavailable(),
        "a parse failure says the endpoint answered"
    );
}

/// A reference lookup: `wdqs_fallback` routes these to the scholarly subgraph
/// rather than the main endpoint, because `P356` is slow there and this is the
/// one query that only needs `P356`.
const REFERENCE_LOOKUP: &str = "SELECT ?ref WHERE { ?ref wdt:P356 \"10.1000/nope\" . }";

#[test]
fn a_reference_lookup_falls_back_to_the_scholarly_subgraph_and_not_the_main_endpoint() {
    assert!(lotus_query::is_reference_lookup(REFERENCE_LOOKUP));
    let (service, _) = lotus_query::wdqs_fallback(REFERENCE_LOOKUP);
    assert!(
        matches!(service, lotus_query::FallbackService::Scholarly),
        "a reference lookup must route to the scholarly subgraph, got {service:?}"
    );

    let (service, _) = lotus_query::wdqs_fallback(
        "SELECT ?compound WHERE { ?compound wdt:P31 wd:Q11365 . OPTIONAL { ?x ?y ?z } }",
    );
    assert!(
        matches!(service, lotus_query::FallbackService::Main),
        "an ordinary query must route to the main endpoint, got {service:?}"
    );
}

#[test]
fn an_endpoint_unavailable_is_exactly_network_a_gateway_status_or_a_rate_limit() {
    assert!(FetchError::Network("connection refused".into()).is_endpoint_unavailable());
    assert!(
        FetchError::Http {
            status: 502,
            message: "Bad Gateway".into()
        }
        .is_endpoint_unavailable()
    );
    // A 429 that reaches `Http` is a refusal of the client (QLever's spent
    // query-time budget, WDQS's rate limit); query timeouts are `TimedOut`.
    assert!(
        FetchError::Http {
            status: 429,
            message: "Please retry in 46s".into()
        }
        .is_endpoint_unavailable()
    );

    // A proxy answering 503/504 while the engine restarts or swaps its index:
    // the other endpoint can still answer.
    assert!(
        FetchError::Http {
            status: 503,
            message: "maintenance".into()
        }
        .is_endpoint_unavailable()
    );

    for not_unavailable in [
        FetchError::Http {
            status: 400,
            message: "syntax error".into(),
        },
        FetchError::Http {
            status: 500,
            message: "internal error".into(),
        },
        FetchError::TimedOut {
            budget: Some("60s".into()),
            message: "cancelled".into(),
        },
        FetchError::Parse("bad csv".into()),
    ] {
        assert!(
            !not_unavailable.is_endpoint_unavailable(),
            "{not_unavailable:?} must not trigger a fallback to a second endpoint"
        );
    }
}

#[test]
fn an_empty_override_url_falls_back_to_the_public_url() {
    assert_eq!(
        Service::Qlever.target_from(|_| Some(String::new())),
        Service::Qlever.url()
    );
    assert_eq!(
        Service::Qlever.target_from(|_| Some("   ".to_string())),
        Service::Qlever.url()
    );
    assert_eq!(Service::Qlever.target_from(|_| None), Service::Qlever.url());
}

#[test]
fn a_set_override_url_is_trimmed_and_used() {
    assert_eq!(
        Service::Qlever.target_from(|_| Some("  https://example.invalid/sparql  ".to_string())),
        "https://example.invalid/sparql"
    );
}

/// WDQS reports a query that outran its time limit as a 500 whose body is the
/// query echoed back, then the Java exception. It is the same event as
/// `QLever`'s 429 -- the query is too expensive -- and retrying it runs it to
/// the same limit again. A plain 500 is still retried.
#[tokio::test]
async fn a_wdqs_query_timeout_is_not_retried() {
    let body = "SPARQL-QUERY: queryStr=SELECT ?x WHERE { ?x ?p ?o }\n\
                java.util.concurrent.ExecutionException: java.util.concurrent.TimeoutException\n\
                \tat java.util.concurrent.FutureTask.report(FutureTask.java:122)\n";
    let http = Scripted::new(vec![(500, body), (200, "never sent")]);

    let result = execute(
        &http,
        Endpoint::new(Service::Wdqs),
        "SELECT ?x WHERE { ?x ?p ?o }",
        ResponseFormat::Csv,
    )
    .await;

    assert!(
        matches!(result, Err(FetchError::TimedOut { .. })),
        "a query timeout, whichever endpoint reports it: {result:?}"
    );
    assert_eq!(http.queries().len(), 1, "and it is sent once");
}

#[tokio::test]
async fn a_plain_server_error_is_still_retried() {
    let body = "java.lang.IllegalStateException: the triple store is being reloaded, retry";
    let http = Scripted::new(vec![(500, body), (200, "x\n1\n")]);

    let result = execute(
        &http,
        Endpoint::new(Service::Wdqs),
        "SELECT ?x WHERE { ?x ?p ?o }",
        ResponseFormat::Csv,
    )
    .await;

    assert!(result.is_ok(), "{result:?}");
    assert_eq!(http.queries().len(), 2);
}

#[tokio::test]
async fn wdqs_v2_504_proxy_timeouts_are_timed_out_and_not_retried() {
    for (error_type, msg) in [
        ("gateway_timeout", "Query exceeded its deadline."),
        (
            "backend_timeout",
            "The backend did not answer within the read timeout.",
        ),
    ] {
        let body = format!(r#"{{"errorType":"{error_type}","message":"{msg}"}}"#);
        let http = Scripted::new(vec![(504, &body), (200, "never sent")]);

        let result = execute(
            &http,
            Endpoint::new(Service::Wdqs),
            "SELECT ?x WHERE { ?x ?p ?o }",
            ResponseFormat::Csv,
        )
        .await;

        assert!(
            matches!(result, Err(FetchError::TimedOut { ref message, .. }) if message == msg),
            "WDQS v2 {error_type} 504 must map to FetchError::TimedOut: {result:?}"
        );
        assert_eq!(http.queries().len(), 1, "query timeout must not retry");
    }
}

#[tokio::test]
async fn non_timeout_504_and_non_504_gateway_timeout_are_http_and_retried_when_5xx() {
    let http = Scripted::new(vec![
        (504, "<html><title>504 Gateway Timeout</title></html>"),
        (200, "x\n1\n"),
    ]);
    let ok = execute(
        &http,
        Endpoint::new(Service::Wdqs),
        "SELECT ?x WHERE { ?x ?p ?o }",
        ResponseFormat::Csv,
    )
    .await;
    assert!(ok.is_ok(), "HTML 504 must retry: {ok:?}");
    assert_eq!(http.queries().len(), 2);

    let http = Scripted::new(vec![
        (
            500,
            r#"{"errorType":"gateway_timeout","message":"unexpected"}"#,
        ),
        (200, "x\n1\n"),
    ]);
    let ok = execute(
        &http,
        Endpoint::new(Service::Wdqs),
        "SELECT ?x WHERE { ?x ?p ?o }",
        ResponseFormat::Csv,
    )
    .await;
    assert!(
        ok.is_ok(),
        "500 without TimeoutException must retry: {ok:?}"
    );
    assert_eq!(http.queries().len(), 2);

    let http = Scripted::new(vec![(499, "java.util.concurrent.TimeoutException")]);
    let err = execute(
        &http,
        Endpoint::new(Service::Wdqs),
        "SELECT ?x WHERE { ?x ?p ?o }",
        ResponseFormat::Csv,
    )
    .await;
    assert!(matches!(err, Err(FetchError::Http { status: 499, .. })));
}

#[tokio::test]
async fn wdqs_v2_429_rate_limit_is_http_429_not_timed_out() {
    for body in ["Too Many Requests", "Rate limit exceeded", "Quota exceeded"] {
        let http = Scripted::new(vec![(429, body)]);
        let result = execute(
            &http,
            Endpoint::new(Service::Wdqs),
            "SELECT ?x WHERE { ?x ?p ?o }",
            ResponseFormat::Csv,
        )
        .await;
        assert!(
            matches!(result, Err(FetchError::Http { status: 429, .. })),
            "WDQS v2 429 ({body:?}) must be FetchError::Http 429, not TimedOut: {result:?}"
        );
    }
}

#[tokio::test]
async fn qlever_429_distinguishes_query_timeout_from_proxy_rate_limit() {
    for rate_limit_body in ["429 Too Many Requests", "Rate limit exceeded"] {
        let http = Scripted::new(vec![(429, rate_limit_body)]);
        let result = execute(
            &http,
            Endpoint::new(Service::Qlever),
            "SELECT ?x WHERE { ?x ?p ?o }",
            ResponseFormat::Csv,
        )
        .await;
        assert!(
            matches!(result, Err(FetchError::Http { status: 429, .. })),
            "QLever reverse-proxy 429 ({rate_limit_body:?}) must be Http 429: {result:?}"
        );
    }

    let http = Scripted::new(vec![(429, r#"{"exception":"Operation timed out"}"#)]);
    let result = execute(
        &http,
        Endpoint::new(Service::Qlever),
        "SELECT ?x WHERE { ?x ?p ?o }",
        ResponseFormat::Csv,
    )
    .await;
    assert!(
        matches!(result, Err(FetchError::TimedOut { .. })),
        "QLever 429 query timeout must remain FetchError::TimedOut: {result:?}"
    );
}

const BUDGET_SPENT: &str = r#"{"exception":"The query was rejected because the queries from auto-ab0a1bf4 have used up their budget of 600s of query time per 3600s (see the runtime parameters `client-query-time-long-budget` and `client-query-time-long-window`). Please retry in 46s"}"#;

/// The refusal the deployed curation page got on 15 December 2026. It used to
/// be read as a query timeout, so the run failed instead of falling back.
#[tokio::test]
async fn a_spent_qlever_budget_is_a_rate_limit_not_a_timeout() {
    let http = Scripted::new(vec![(429, BUDGET_SPENT)]);
    let result = execute(
        &http,
        Endpoint::new(Service::Qlever),
        "SELECT ?x WHERE { ?x ?p ?o }",
        ResponseFormat::Csv,
    )
    .await;
    assert!(
        result.as_ref().is_err_and(FetchError::is_rate_limited),
        "a refusal, not a timeout: {result:?}"
    );
    assert_eq!(
        result.err().and_then(|err| err.retry_after()),
        Some(std::time::Duration::from_secs(46))
    );
    assert_eq!(http.call_count(), 1, "a refusal is not retried at once");
}

#[tokio::test]
async fn a_spent_qlever_budget_falls_back_to_wdqs_and_qlever_is_left_alone() {
    static COOLDOWNS: lotus_search::Cooldowns = lotus_search::Cooldowns::new();
    let http = Scripted::new(vec![(429, BUDGET_SPENT), (200, "x\n1\n"), (200, "x\n2\n")])
        .with_cooldowns(&COOLDOWNS);
    let query = "SELECT ?x WHERE { ?x wdt:P31 wd:Q11173 }";

    let answer = execute_with_fallback(&http, query, ResponseFormat::Csv).await;
    assert!(answer.is_ok(), "WDQS answers: {answer:?}");
    let answer = execute_with_fallback(&http, query, ResponseFormat::Csv).await;
    assert!(answer.is_ok(), "WDQS answers again: {answer:?}");

    let endpoints = http.endpoints();
    assert_eq!(
        endpoints,
        vec![
            Service::Qlever.url().to_owned(),
            Service::Wdqs.url().to_owned(),
            Service::Wdqs.url().to_owned(),
        ],
        "the second query must not ask QLever again while it is cooling down"
    );
    assert!(COOLDOWNS.remaining(Service::Qlever).is_some());
    assert!(COOLDOWNS.remaining(Service::Wdqs).is_none());
}

#[tokio::test]
async fn a_reference_lookup_falls_back_to_the_scholarly_subgraph() {
    static COOLDOWNS: lotus_search::Cooldowns = lotus_search::Cooldowns::new();
    let http =
        Scripted::new(vec![(429, BUDGET_SPENT), (200, "ref\n1\n")]).with_cooldowns(&COOLDOWNS);
    let query = lotus_query::reference_by_doi_query("10.1000/xyz");

    let answer = execute_with_fallback(&http, &query, ResponseFormat::Csv).await;
    assert!(answer.is_ok(), "the scholarly subgraph answers: {answer:?}");

    assert_eq!(
        http.endpoints().last().map(String::as_str),
        Some(Service::Scholarly.url())
    );
}

#[tokio::test]
async fn a_rate_limited_wdqs_is_not_asked_again_while_it_cools_down() {
    static COOLDOWNS: lotus_search::Cooldowns = lotus_search::Cooldowns::new();
    let http = Scripted::new(vec![(429, "Too Many Requests"), (200, "never sent")])
        .with_cooldowns(&COOLDOWNS);
    let query = "SELECT ?x WHERE { ?x ?p ?o }";

    for _ in 0..3 {
        let result = execute(
            &http,
            Endpoint::new(Service::Wdqs),
            query,
            ResponseFormat::Csv,
        )
        .await;
        assert!(
            result.as_ref().is_err_and(FetchError::is_rate_limited),
            "refused, then cooling down: {result:?}"
        );
    }
    assert_eq!(http.call_count(), 1, "only the first query reached WDQS");
    assert!(
        COOLDOWNS.remaining(Service::Scholarly).is_none(),
        "the scholarly subgraph has its own limit"
    );
}

async fn wdqs_error_with_retry_after(status: u16, body: &str) -> FetchError {
    let http = Scripted::new(vec![(status, body), (status, body)])
        .with_retry_after(std::time::Duration::from_secs(7));
    match execute(
        &http,
        Endpoint::new(Service::Wdqs),
        "SELECT ?x WHERE { ?x ?p ?o }",
        ResponseFormat::Csv,
    )
    .await
    {
        Err(err) => err,
        Ok(_) => FetchError::Empty,
    }
}

/// A `Retry-After` header on a 429 whose body names no wait is carried into
/// the message, so the cooldown and the user both see the server's hint.
#[tokio::test]
async fn a_retry_after_header_on_a_429_becomes_the_hint() {
    let err = wdqs_error_with_retry_after(429, "Too Many Requests").await;
    assert_eq!(
        err,
        FetchError::Http {
            status: 429,
            message: "Too Many Requests (retry in 7s)".into(),
        }
    );
    assert_eq!(err.retry_after(), Some(std::time::Duration::from_secs(7)));
}

/// The body's own hint wins: the header is not appended a second time.
#[tokio::test]
async fn a_429_body_that_already_names_a_wait_keeps_its_own_hint() {
    let err = wdqs_error_with_retry_after(429, "Please retry in 46s").await;
    assert_eq!(
        err,
        FetchError::Http {
            status: 429,
            message: "Please retry in 46s".into(),
        }
    );
}

/// Only a 429 carries the header into the message; other errors are left as sent.
#[tokio::test]
async fn a_retry_after_header_on_another_status_is_not_a_hint() {
    let err = wdqs_error_with_retry_after(400, "syntax error").await;
    assert_eq!(
        err,
        FetchError::Http {
            status: 400,
            message: "syntax error".into(),
        }
    );
}
