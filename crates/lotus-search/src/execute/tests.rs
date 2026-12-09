// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `execute`, in their own file.

use super::*;

#[test]
fn an_error_body_becomes_one_readable_line() {
    let body = br#"{"exception":"Variable ?s was not declared","bindings":[]}"#;
    let compacted = compact(body);
    assert_eq!(compacted, "Variable ?s was not declared");
}

#[test]
fn a_gateway_pages_title_is_the_message_not_its_markup() {
    let body = b"<html>\n<head><title>502 Bad Gateway</title></head>\n</html>";
    assert_eq!(compact(body), "502 Bad Gateway");
    assert_eq!(
        html_title("<html><title> 502 Bad Gateway </title></html>"),
        Some("502 Bad Gateway"),
        "html_title trims whitespace inside <title>"
    );
    assert_eq!(html_title("plain text"), None, "plain text is not markup");
}

#[test]
fn a_plain_text_error_becomes_one_line() {
    let body = b"\n  Something went wrong.  \n";
    assert_eq!(compact(body), "Something went wrong.");
}

#[test]
fn a_long_message_is_truncated_with_an_ellipsis() {
    let body = "x".repeat(500);
    let compacted = compact(body.as_bytes());
    assert!(compacted.chars().count() <= 241);
    assert!(compacted.ends_with('…'));
}

#[test]
fn a_query_is_form_encoded() {
    assert_eq!(urlencode("a b"), "a+b");
    assert_eq!(urlencode("?s"), "%3Fs");
    assert_eq!(urlencode("a=b&c"), "a%3Db%26c");
    assert_eq!(
        urlencode("SELECT-1._~"),
        "SELECT-1._~",
        "unreserved is untouched"
    );
}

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
///
/// The URL decides where a query goes, the variable decides what a deployment
/// can point it at, and the name is what ends up in a result's provenance. A
/// constant in any one of them is silent -- the request still succeeds and the
/// answer is attributed to the wrong service -- so all three are pinned per
/// variant, and the set of each is checked for collisions.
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
            service.variable(),
            variable,
            "{service:?} override variable"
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

    // Two services sharing a URL would send one service's query to the other,
    // and two sharing a variable would make an override apply to both.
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

/// Two hundred-something is success, and the edges are where that lives.
///
/// `is_success` is a closed range on the low end and an open one on the high
/// end. Mutation testing turned `< 300` into `<= 300`, which nothing caught:
/// every fixture was a 200 or a 500, and a 300 -- which is neither success nor
/// an error the retry loop should act on -- never arrived.
#[test]
fn only_two_hundreds_are_success() {
    assert!(!is_success(199), "199 is not yet success");
    assert!(is_success(200), "200 is success");
    assert!(is_success(204), "204 is success with no body");
    assert!(is_success(299), "299 is the last success");
    assert!(!is_success(300), "300 is a redirect, not a success");
    assert!(!is_success(301), "301 is a redirect");
    assert!(!is_success(404), "404 is not success");
    assert!(!is_success(500), "500 is not success either");
}

/// The endpoint's own `exception` wins over the gateway's HTML.
///
/// A `QLever` error arrives as JSON with a useful message inside an HTML page.
/// Taking the HTML instead produces an error a reader cannot act on, which is
/// the whole reason this parses the body at all. The escaped-quote arm matters
/// because a message containing one would otherwise terminate the string early
/// and truncate the explanation mid-word.
#[test]
fn a_json_exception_is_read_out_of_an_html_page() {
    let body = br#"<html><body><h1>Error</h1><pre>{"exception": "Parser exception: unexpected ) at line 1", "code": "..."}</pre></body></html>"#;
    let line = compact(body);
    assert!(
        line.contains("unexpected )"),
        "the endpoint's own message must survive: {line}"
    );
    assert!(
        !line.contains("<html>"),
        "the HTML wrapper must not be what the reader is shown: {line}"
    );

    // An escaped quote inside the message must not end the string early.
    let escaped = br#"{"exception": "bad \"thing\" here", "code": "x"}"#;
    let line = compact(escaped);
    assert!(
        line.contains("thing"),
        "an escaped quote does not end the message: {line}"
    );

    // And a body with no exception at all still yields one usable line.
    let plain = compact(b"<html><body>502 Bad Gateway</body></html>");
    assert!(!plain.trim().is_empty(), "a body always yields a line");
}

/// Only an *unreachable* endpoint falls back to the other service.
///
/// This is the condition for trying `WDQS` after `QLever` fails, and getting it
/// backwards in either direction is expensive: fall back on a rejected query
/// sends a query the endpoint already refused to a second service and doubles
/// the wait, while never falling back turns a transient network failure into a
/// dead search. Mutation testing flipped this guard to both constants and the
/// suite caught neither.
#[test]
fn only_an_unreachable_endpoint_falls_back() {
    // A dropped connection is the case the fallback exists for.
    let dropped = FetchError::Network("connection reset".into());
    assert!(
        dropped.is_endpoint_unavailable(),
        "an unreachable endpoint is exactly when to try the other service"
    );

    // A gateway error is treated as unreachable, because the endpoint behind
    // it is what is being replaced.
    let gateway = FetchError::Http {
        status: 502,
        message: "bad gateway".into(),
    };
    assert!(
        gateway.is_endpoint_unavailable(),
        "502 means the endpoint behind the gateway is the problem"
    );

    // A rejected query is not an outage. The endpoint understood the query and
    // said no; the other service will say the same thing.
    let rejected = FetchError::Http {
        status: 400,
        message: "syntax error".into(),
    };
    assert!(
        !rejected.is_endpoint_unavailable(),
        "a rejected query must not be retried against a second service"
    );

    // Neither must a cancellation. QLever's 429 means this query outran its
    // time limit; WDQS would run the same expensive query a second time, on
    // a second endpoint, and time out there too.
    let cancelled = FetchError::TimedOut {
        budget: Some("30s".into()),
        message: "Operation timed out".into(),
    };
    assert!(
        !cancelled.is_endpoint_unavailable(),
        "a query that ran out of time is not an outage"
    );

    // And a malformed body is our problem, not the endpoint's.
    let malformed = FetchError::Parse("not csv".into());
    assert!(
        !malformed.is_endpoint_unavailable(),
        "a parse failure says the endpoint answered"
    );
}

// Pure, and until now reached only through `query_budget`, which reads an environment
// variable and so was not observable from a unit test: the workspace forbids
// `unsafe_code` and `std::env::set_var` is `unsafe` on this toolchain, leaving the
// budget arithmetic untested.
//
// Each case below is a spelling an operator can legitimately write in
// `LOTUS_QLEVER_TIMEOUT`. A silently misread budget is a query running for the wrong
// length of time, which nobody notices.

#[test]
fn a_budget_in_milliseconds_is_taken_as_written() {
    assert_eq!(clamp_budget("250ms").as_deref(), Some("250ms"));
}

#[test]
fn a_budget_in_seconds_becomes_milliseconds() {
    assert_eq!(clamp_budget("5s").as_deref(), Some("5000ms"));
}

#[test]
fn the_long_spelling_of_seconds_is_understood() {
    assert_eq!(clamp_budget("5sec").as_deref(), Some("5000ms"));
}

#[test]
fn a_budget_with_no_unit_is_seconds() {
    assert_eq!(clamp_budget("5").as_deref(), Some("5000ms"));
}

#[test]
fn a_budget_in_minutes_becomes_milliseconds() {
    assert_eq!(clamp_budget("1min").as_deref(), Some("30000ms"));
}

#[test]
fn whitespace_between_the_number_and_the_unit_is_tolerated() {
    assert_eq!(clamp_budget("5 s").as_deref(), Some("5000ms"));
}

#[test]
fn a_budget_over_the_ceiling_is_clamped_rather_than_refused() {
    assert_eq!(
        clamp_budget("10min").as_deref(),
        Some("30000ms"),
        "the public instance refuses more than 30s, so an over-large local \
         value must fail as a local clamp and not as a 403 from the endpoint"
    );
}

#[test]
fn the_ceiling_is_the_one_the_endpoint_enforces() {
    assert_eq!(clamp_budget("30s").as_deref(), Some("30000ms"));
}

#[test]
fn a_unit_that_is_not_a_unit_is_refused() {
    assert_eq!(
        clamp_budget("5h"),
        None,
        "hours are not a spelling this crate emits, and guessing would send \
         a budget nobody asked for"
    );
}

#[test]
fn text_that_is_not_a_duration_is_refused() {
    assert_eq!(clamp_budget("soon"), None);
}

#[test]
fn an_empty_value_is_refused() {
    assert_eq!(
        clamp_budget(""),
        None,
        "no digits means no amount, so the caller's default stands"
    );
}

#[test]
fn a_duration_that_would_overflow_is_refused_rather_than_wrapping() {
    // `checked_mul` is what makes this `None` instead of a small budget
    // nobody asked for, and a wrapped small budget would be accepted by the
    // ceiling check and sent to the endpoint.
    assert_eq!(clamp_budget("18446744073709551615min"), None);
    assert_eq!(clamp_budget("99999999999999999999999"), None);
}

#[test]
fn the_ceiling_is_read_from_the_endpoint_constant() {
    // If `MAX_QUERY_BUDGET` ever stops ending in `s`, the fallback below
    // takes over and the ceiling silently becomes 30s by coincidence. That
    // is the kind of coincidence worth a test.
    let parsed = QLever::MAX_QUERY_BUDGET
        .strip_suffix('s')
        .and_then(|seconds: &str| seconds.parse::<u64>().ok());
    assert_eq!(parsed, Some(30));
}

// Pinned regardless of environment because a client that stopped identifying itself is
// a failure no status code reports; `LOTUS_QLEVER_TOKEN` is exercised in clean child
// processes by `request_headers_follow_lotus_qlever_token_in_the_environment`.

#[test]
fn every_request_identifies_the_client_first() {
    for endpoint in [QLEVER_WIKIDATA, WDQS_WIKIDATA, WDQS_SCHOLARLY] {
        let headers = request_headers(endpoint);
        assert_eq!(
            headers
                .first()
                .map(|&(name, ref value)| (name, value.as_str())),
            Some(("api-user-agent", QLever::CLIENT_ID)),
            "the user agent is unconditional and comes first, so a reader of the \
             headers can rely on it being there"
        );
        assert!(
            headers.len() <= 2,
            "the only other header is the optional token, so there are at most two: {headers:?}"
        );
    }
}

/// The token header is spelled the way the server reads it.
///
/// This is a source check because the failure it guards is invisible from here:
/// the token is read from an environment variable, so a test cannot set one, and
/// the wrong header name is not an error either -- `QLever` ignores a header it
/// does not know and answers exactly as it answers an anonymous request. Measured
/// against qlever.dev, `api-token` and no token at all produce the same 403 with
/// the same body, so the misspelling was worth a whole budget and no error.
///
/// The header and the `Bearer ` prefix are both load-bearing. The builder strips
/// exactly `Bearer ` and throws if the header does not start with it, so the name
/// wrong is a 403 that blames the client and the prefix wrong is a 500 that looks
/// like a defect in this code.
#[test]
fn the_token_travels_as_a_bearer_authorization_header() {
    let source = include_str!("budget.rs");

    // Spelled so this assertion cannot match the needle it searches for, which is
    // the mistake it is about.
    let wrong_name = concat!("api-", "token");
    assert!(
        !source.contains(&format!("(\"{wrong_name}\"")),
        "QLever does not read an api-token header; the token goes in \
         Authorization: Bearer, and the old spelling was silently ignored"
    );

    assert_eq!(
        ACCESS_TOKEN_HEADER, "Authorization",
        "the header the token travels in, which QLever reads in \
         ParsedRequestBuilder::addPrefixOrGet"
    );
    assert!(
        source.contains("format!(\"Bearer {token}\")"),
        "the prefix is mandatory: the builder throws unless the header starts with \
         `Bearer `, so a bare token is a 500 rather than a 403"
    );
}
/// A non-ASCII message survives being read out of a JSON exception body.
///
/// `json_exception` finds the closing quote by walking the string and advancing a
/// byte offset, and the offset has to advance by the character's *width*: `é` is
/// two bytes, so an offset advanced by one byte per character lands in the middle
/// of it. The result of getting that wrong is not a crash but a message sliced at
/// the wrong place, which reads as an endpoint that garbled its own error -- and
/// every existing message test used ASCII, where the two are the same number.
#[test]
fn a_non_ascii_message_survives_being_read_out_of_a_json_exception() {
    // The last character before the closing quote is the one that matters, and it
    // is a multi-byte character here. `end.max(i)` absorbs any difference in the
    // offset for every character *except* the last, so a message ending in ASCII
    // cannot tell a correct byte offset from a wrong one -- which is why every
    // message test that used ASCII passed against a broken offset too.
    let message = "Compoundulo \u{2014} 12 mg, \u{2265} 99 % pur\u{e9}";
    let body = format!(r#"{{"exception":"{message}","bindings":[]}}"#);

    let compacted = compact(body.as_bytes());

    assert_eq!(
        compacted, message,
        "the endpoint's own words are what the user should read, unaltered"
    );
}

/// A reference lookup: `wdqs_fallback` routes these to the scholarly subgraph
/// rather than the main endpoint, because `P356` is slow there and this is the
/// one query that only needs `P356`.
const REFERENCE_LOOKUP: &str = "SELECT ?ref WHERE { ?ref wdt:P356 \"10.1000/nope\" . }";

#[test]
fn a_reference_lookup_falls_back_to_the_scholarly_subgraph_and_not_the_main_endpoint() {
    // The routing is the whole point of `wdqs_fallback`, and the Scholarly arm
    // had no test: a mutant that sent every fallback to the main endpoint would
    // still pass, because the main endpoint answers reference lookups too --
    // just slowly, which is the complaint the routing exists to answer.
    assert!(lotus_query::is_reference_lookup(REFERENCE_LOOKUP));
    let (service, _) = lotus_query::wdqs_fallback(REFERENCE_LOOKUP);
    assert!(
        matches!(service, lotus_query::FallbackService::Scholarly),
        "a reference lookup must route to the scholarly subgraph, got {service:?}"
    );

    // And a query that is not a reference lookup goes the other way.
    let (service, _) = lotus_query::wdqs_fallback(
        "SELECT ?compound WHERE { ?compound wdt:P31 wd:Q11365 . OPTIONAL { ?x ?y ?z } }",
    );
    assert!(
        matches!(service, lotus_query::FallbackService::Main),
        "an ordinary query must route to the main endpoint, got {service:?}"
    );
}

#[test]
fn an_exception_with_no_closing_quote_falls_through_to_the_next_reader() {
    // `json_exception` returns `None` when the value never closes -- a truncated
    // response, or an endpoint that cut the connection mid-body. `compact` then
    // falls through to the `<title>` reader and then to the first non-empty
    // line, so a truncated exception still produces one readable line rather
    // than no message at all.
    assert_eq!(
        json_exception(r#"{"exception":"Variable ?s was not decl"#),
        None,
        "an unterminated exception must not be reported as one"
    );
    let compacted = compact(br#"{"exception":"truncated mid-body"#);
    assert!(
        !compacted.is_empty(),
        "a truncated exception must still yield a readable line"
    );
    assert!(
        compacted.contains("truncated mid-body"),
        "the fallback reader dropped the message: {compacted:?}"
    );
}

#[test]
fn an_endpoint_unavailable_is_exactly_network_or_502() {
    // This predicate decides whether the query is retried against a second
    // endpoint. Anything broader and a rejected query runs twice on two public
    // endpoints; anything narrower and a real outage is not survived at all.
    assert!(FetchError::Network("connection refused".into()).is_endpoint_unavailable());
    assert!(
        FetchError::Http {
            status: 502,
            message: "Bad Gateway".into()
        }
        .is_endpoint_unavailable()
    );

    for not_unavailable in [
        // A 429 from QLever means the query ran out of time, not that the
        // endpoint is down. Falling back would spend WDQS's whole budget too.
        FetchError::Http {
            status: 429,
            message: "timeout".into(),
        },
        FetchError::Http {
            status: 400,
            message: "syntax error".into(),
        },
        FetchError::Http {
            status: 503,
            message: "maintenance".into(),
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

#[test]
fn query_budget_falls_back_when_the_override_is_empty() {
    // The empty-value input is what production cannot reach; here the fallback
    // default must win rather than a clamped `None`.
    let budget = query_budget_from("https://qlever.dev/api/wikidata", |_| Some(String::new()));
    assert_eq!(budget.as_deref(), Some("30s"));
    let budget = query_budget_from("https://qlever.dev/api/wikidata", |_| None);
    assert_eq!(budget.as_deref(), Some("30s"));
}

#[test]
fn query_budget_takes_a_set_override_trimmed() {
    // The fallback test above cannot tell "read the override" from "ignore it",
    // because both give the default; only a value that differs from it can.
    let budget = query_budget_from("https://qlever.dev/api/wikidata", |_| {
        Some("  5s  ".to_string())
    });
    assert_eq!(budget.as_deref(), Some("5000ms"));
}

#[test]
fn an_empty_or_whitespace_token_is_not_a_token() {
    assert!(access_token_from(|_| Some(String::new())).is_none());
    assert!(access_token_from(|_| Some("   ".to_string())).is_none());
    assert!(access_token_from(|_| None).is_none());
    assert_eq!(
        access_token_from(|_| Some("  secret  ".to_string())).as_deref(),
        Some("secret")
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn request_headers_follow_lotus_qlever_token_in_the_environment()
-> Result<(), Box<dyn std::error::Error>> {
    const MODE_ENV: &str = "LOTUS_TEST_TOKEN_SUBPROCESS";
    match std::env::var(MODE_ENV).ok().as_deref() {
        Some("unset") => {
            assert_eq!(
                access_token(),
                None,
                "with LOTUS_QLEVER_TOKEN unset, no access token may be synthesized"
            );
            for endpoint in [QLEVER_WIKIDATA, WDQS_WIKIDATA, WDQS_SCHOLARLY] {
                assert_eq!(
                    request_headers(endpoint),
                    vec![("api-user-agent", QLever::CLIENT_ID.to_string())],
                    "anonymous requests carry only api-user-agent ({endpoint})"
                );
            }
            return Ok(());
        }
        Some("set") => {
            assert_eq!(
                access_token().as_deref(),
                Some("env-secret"),
                "access_token must read and trim LOTUS_QLEVER_TOKEN from std::env"
            );
            assert_eq!(
                request_headers(QLEVER_WIKIDATA),
                vec![
                    ("api-user-agent", QLever::CLIENT_ID.to_string()),
                    (ACCESS_TOKEN_HEADER, "Bearer env-secret".to_string()),
                ],
                "authenticated QLever requests append Authorization: Bearer <token>"
            );
            for wdqs_endpoint in [WDQS_WIKIDATA, WDQS_SCHOLARLY] {
                assert_eq!(
                    request_headers(wdqs_endpoint),
                    vec![("api-user-agent", QLever::CLIENT_ID.to_string())],
                    "WDQS v2 REST Gateway rejects non-JWT Bearer tokens with 401: {wdqs_endpoint}"
                );
            }
            return Ok(());
        }
        _ => {}
    }

    let exe = std::env::current_exe()?;
    let filter = "execute::tests::request_headers_follow_lotus_qlever_token_in_the_environment";
    for (mode, token) in [("unset", None), ("set", Some("  env-secret  "))] {
        let mut cmd = std::process::Command::new(&exe);
        cmd.args([filter, "--exact"]).env(MODE_ENV, mode);
        if let Some(val) = token {
            cmd.env("LOTUS_QLEVER_TOKEN", val);
        } else {
            cmd.env_remove("LOTUS_QLEVER_TOKEN");
        }
        let out = cmd.output()?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && stdout.contains("1 passed;"),
            "subprocess ({mode}) failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
    }
    Ok(())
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
    let http = crate::testing::Scripted::new(vec![(500, body), (200, "never sent")]);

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
    // Longer than the timeout marker, so the search for it actually runs.
    let body = "java.lang.IllegalStateException: the triple store is being reloaded, retry";
    let http = crate::testing::Scripted::new(vec![(500, body), (200, "x\n1\n")]);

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

#[test]
fn authenticated_budget_above_30s_is_not_clamped_and_zero_is_refused() {
    assert_eq!(
        clamp_budget("0s"),
        None,
        "a zero duration must be rejected rather than sent as 0ms"
    );
    assert_eq!(
        query_budget_from("https://qlever.dev/api/wikidata", |key| match key {
            "LOTUS_QLEVER_TIMEOUT" => Some("2min".to_string()),
            _ => None,
        })
        .as_deref(),
        Some("30000ms"),
        "anonymous requests stay clamped to the 30s public ceiling"
    );
    assert_eq!(
        query_budget_from("https://qlever.dev/api/wikidata", |key| match key {
            "LOTUS_QLEVER_TOKEN" => Some("secret-token".to_string()),
            "LOTUS_QLEVER_TIMEOUT" => Some("2min".to_string()),
            _ => None,
        })
        .as_deref(),
        Some("120000ms"),
        "requests carrying a token must pass a raised duration un-clamped"
    );
    assert_eq!(
        query_budget_from("https://qlever.dev/api/wikidata", |key| match key {
            "LOTUS_QLEVER_TOKEN" => Some("secret-token".to_string()),
            "LOTUS_QLEVER_TIMEOUT" => Some("0s".to_string()),
            _ => None,
        })
        .as_deref(),
        Some("30s"),
        "authenticated requests still fall back to default budget when timeout parses to zero"
    );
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
        let http = crate::testing::Scripted::new(vec![(504, &body), (200, "never sent")]);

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
    // Plain CDN/Envoy 504 HTML page (no wdqs-proxy JSON marker) is a transient 504, retried once.
    let http = crate::testing::Scripted::new(vec![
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

    // 500 carrying gateway_timeout is still treated as a 500 server error (only 504 carries proxy timeouts).
    let http = crate::testing::Scripted::new(vec![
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

    // 499 carrying Java TimeoutException is not a 5xx WDQS timeout.
    let http = crate::testing::Scripted::new(vec![(499, "java.util.concurrent.TimeoutException")]);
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
        let http = crate::testing::Scripted::new(vec![(429, body)]);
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
        let http = crate::testing::Scripted::new(vec![(429, rate_limit_body)]);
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

    let http = crate::testing::Scripted::new(vec![(429, r#"{"exception":"Operation timed out"}"#)]);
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

#[test]
fn compact_reads_wdqs_proxy_json_message() {
    let body = br#"{"errorType":"federation_error","message":"Endpoint https://query-scholarly.wikidata.org/sparql is not allowed for query federation.","details":{"rejectedEndpoint":"https://query-scholarly.wikidata.org/sparql"}}"#;
    assert_eq!(
        compact(body),
        "Endpoint https://query-scholarly.wikidata.org/sparql is not allowed for query federation."
    );
}

#[tokio::test]
async fn qlever_host_check_rejects_lookalike_and_query_hosts() {
    for attacker in [
        "https://evil.example/?url=qlever.dev",
        "https://evil.example/qlever.dev/sparql",
        "https://qlever.dev.evil.example/api",
        "not-a-url/qlever.dev",
    ] {
        assert!(
            query_budget_from(attacker, |_| Some("secret".to_string())).is_none(),
            "non-qlever host {attacker} must not get a QLever budget"
        );
        assert!(
            !super::fallback::is_qlever_query_timeout(attacker, 429, "timeout"),
            "non-qlever 429 from {attacker} must not be classified as QLever timeout"
        );
    }
    assert!(
        query_budget_from("https://qlever.dev/api/wikidata", |_| None).is_some(),
        "qlever.dev must still receive QLever budget"
    );
    assert!(
        query_budget_from("https://sparql.qlever.dev:8443/api", |_| None).is_some(),
        "subdomain with port must still match qlever.dev"
    );
}

#[test]
fn bearer_token_requires_https_qlever_or_loopback() {
    for allowed in [
        "https://qlever.dev/api/wikidata",
        "https://sparql.qlever.dev/api",
        "http://127.0.0.1:8080/sparql",
        "http://localhost:8080/sparql",
        "http://[::1]:8080/sparql",
    ] {
        let headers = super::budget::request_headers_with_token(allowed, Some("sec"));
        assert!(
            headers
                .iter()
                .any(|(k, v)| *k == ACCESS_TOKEN_HEADER && v == "Bearer sec"),
            "{allowed} should carry Bearer token: {headers:?}"
        );
    }

    for refused in [
        "http://qlever.dev/api/wikidata",
        "http://sparql.qlever.dev/api",
        "https://query-next.wikidata.org/sparql",
        "https://evil.example/api",
    ] {
        let headers = super::budget::request_headers_with_token(refused, Some("sec"));
        assert!(
            !headers.iter().any(|(k, _)| *k == ACCESS_TOKEN_HEADER),
            "{refused} must never receive Bearer token: {headers:?}"
        );
    }
}
