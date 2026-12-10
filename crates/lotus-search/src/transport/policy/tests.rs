// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `transport::policy` host classification, budgets, headers, and error compaction.

use super::*;

const QLEVER: &str = "https://qlever.dev/api/wikidata";
const WDQS: &str = "https://query-next.wikidata.org/sparql";
const SCHOLARLY: &str = "https://query-scholarly-next.wikidata.org/sparql";

#[test]
fn parse_duration_ms_handles_all_units_whitespace_zero_and_overflow() {
    assert_eq!(parse_duration_ms("250ms"), Some(250));
    assert_eq!(parse_duration_ms("5s"), Some(5_000));
    assert_eq!(parse_duration_ms("5sec"), Some(5_000));
    assert_eq!(parse_duration_ms("5"), Some(5_000));
    assert_eq!(parse_duration_ms("5 s"), Some(5_000));
    assert_eq!(parse_duration_ms("1min"), Some(60_000));
    assert_eq!(parse_duration_ms("30s"), Some(30_000));
    assert_eq!(parse_duration_ms("0s"), None);
    assert_eq!(parse_duration_ms("5h"), None);
    assert_eq!(parse_duration_ms("soon"), None);
    assert_eq!(parse_duration_ms(""), None);
    assert_eq!(parse_duration_ms("18446744073709551615min"), None);
    assert_eq!(parse_duration_ms("99999999999999999999999"), None);
}

#[test]
fn qlever_host_check_rejects_lookalikes_and_accepts_subdomains() {
    for attacker in [
        "https://evil.example/?url=qlever.dev",
        "https://evil.example/qlever.dev/sparql",
        "https://qlever.dev.evil.example/api",
        "https://notqleverx/api",
        "https://notqlever.dev/api",
        "https://a.0123456789/api",
        "not-a-url/qlever.dev",
        "ftp://qlever.dev/api/wikidata",
    ] {
        assert!(
            !is_qlever_endpoint(attacker),
            "non-qlever host {attacker} must not match qlever.dev"
        );
        assert!(
            resolve_query_budget(attacker).is_none(),
            "non-qlever host {attacker} must not receive a QLever budget"
        );
    }
    assert!(is_qlever_endpoint(QLEVER));
    assert!(is_qlever_endpoint("https://sparql.qlever.dev:8443/api"));
    assert!(resolve_query_budget("https://sparql.qlever.dev:8443/api").is_some());
}

#[test]
fn bearer_auth_requires_https_qlever_or_loopback() {
    for allowed in [
        QLEVER,
        "https://sparql.qlever.dev/api",
        "http://127.0.0.1:8080/sparql",
        "http://localhost:8080/sparql",
        "http://[::1]:8080/sparql",
    ] {
        assert!(
            permits_bearer_auth(allowed),
            "{allowed} should permit Bearer authentication"
        );
    }

    for refused in [
        "http://qlever.dev/api/wikidata",
        "http://sparql.qlever.dev/api",
        WDQS,
        SCHOLARLY,
        "https://evil.example/api",
        "ftp://qlever.dev/api",
    ] {
        assert!(
            !permits_bearer_auth(refused),
            "{refused} must never receive a Bearer token"
        );
    }
}

#[test]
fn form_urlencode_encodes_spaces_and_reserved_bytes() {
    assert_eq!(form_urlencode("a b"), "a+b");
    assert_eq!(form_urlencode("?s"), "%3Fs");
    assert_eq!(form_urlencode("a=b&c"), "a%3Db%26c");
    assert_eq!(form_urlencode("SELECT-1._~"), "SELECT-1._~");
}

#[test]
fn summarize_error_body_reads_json_html_plain_and_non_ascii_and_truncates() {
    assert_eq!(
        summarize_error_body(br#"{"exception":"Variable ?s was not declared","bindings":[]}"#),
        "Variable ?s was not declared"
    );
    assert_eq!(
        summarize_error_body(
            br#"{"errorType":"federation_error","message":"Endpoint https://query-scholarly.wikidata.org/sparql is not allowed for query federation."}"#
        ),
        "Endpoint https://query-scholarly.wikidata.org/sparql is not allowed for query federation."
    );
    assert_eq!(
        summarize_error_body(b"<html>\n<head><title>502 Bad Gateway</title></head>\n</html>"),
        "502 Bad Gateway"
    );
    assert_eq!(
        extract_html_title("<html><title> 502 Bad Gateway </title></html>"),
        Some("502 Bad Gateway")
    );
    assert_eq!(extract_html_title("plain text"), None);
    assert_eq!(
        summarize_error_body(b"\n  Something went wrong.  \n"),
        "Something went wrong."
    );

    let long = "x".repeat(500);
    let truncated = summarize_error_body(long.as_bytes());
    assert!(truncated.chars().count() <= ERROR_SUMMARY_CHAR_LIMIT + 1);
    assert!(truncated.ends_with('…'));

    let html_wrapped = br#"<html><body><pre>{"exception": "Parser exception: unexpected ) at line 1"}</pre></body></html>"#;
    let line = summarize_error_body(html_wrapped);
    assert!(line.contains("unexpected )") && !line.contains("<html>"));

    let escaped = br#"{"exception": "bad \"thing\" here", "code": "x"}"#;
    assert!(summarize_error_body(escaped).contains("thing"));

    let non_ascii = "Compoundulo \u{2014} 12 mg, \u{2265} 99 % pur\u{e9}";
    let body = format!(r#"{{"exception":"{non_ascii}","bindings":[]}}"#);
    assert_eq!(summarize_error_body(body.as_bytes()), non_ascii);

    assert_eq!(
        extract_json_str(r#"{"exception":"Variable ?s was not decl"#, "exception"),
        None
    );
    let fallback = summarize_error_body(br#"{"exception":"truncated mid-body"#);
    assert!(fallback.contains("truncated mid-body"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn env_token_and_timeout_govern_headers_and_budget_clamping()
-> Result<(), Box<dyn std::error::Error>> {
    const MODE_ENV: &str = "LOTUS_TEST_POLICY_SUBPROCESS";
    match std::env::var(MODE_ENV).ok().as_deref() {
        Some("anon_default") => {
            for endpoint in [QLEVER, WDQS, SCHOLARLY] {
                assert_eq!(
                    build_request_headers(endpoint),
                    vec![("api-user-agent", crate::CLIENT_ID.to_owned())]
                );
            }
            assert_eq!(resolve_query_budget(QLEVER).as_deref(), Some("30s"));
            return Ok(());
        }
        Some("anon_clamped") => {
            assert_eq!(resolve_query_budget(QLEVER).as_deref(), Some("30000ms"));
            return Ok(());
        }
        Some("auth_raised") => {
            assert_eq!(
                build_request_headers(QLEVER),
                vec![
                    ("api-user-agent", crate::CLIENT_ID.to_owned()),
                    ("Authorization", "Bearer env-secret".to_owned()),
                ]
            );
            for wdqs_endpoint in [WDQS, SCHOLARLY] {
                assert_eq!(
                    build_request_headers(wdqs_endpoint),
                    vec![("api-user-agent", crate::CLIENT_ID.to_owned())]
                );
            }
            assert_eq!(resolve_query_budget(QLEVER).as_deref(), Some("120000ms"));
            return Ok(());
        }
        Some("auth_zero_timeout") => {
            assert_eq!(resolve_query_budget(QLEVER).as_deref(), Some("30s"));
            return Ok(());
        }
        _ => {}
    }

    let exe = std::env::current_exe()?;
    let filter =
        "transport::policy::tests::env_token_and_timeout_govern_headers_and_budget_clamping";
    let cases: [(&str, Option<&str>, Option<&str>); 4] = [
        ("anon_default", None, Some("   ")),
        ("anon_clamped", None, Some("2min")),
        ("auth_raised", Some("  env-secret  "), Some("2min")),
        ("auth_zero_timeout", Some("secret"), Some("0s")),
    ];
    for (mode, token, timeout) in cases {
        let mut cmd = std::process::Command::new(&exe);
        cmd.args([filter, "--exact"]).env(MODE_ENV, mode);
        if let Some(val) = token {
            cmd.env("LOTUS_QLEVER_TOKEN", val);
        } else {
            cmd.env_remove("LOTUS_QLEVER_TOKEN");
        }
        if let Some(val) = timeout {
            cmd.env("LOTUS_QLEVER_TIMEOUT", val);
        } else {
            cmd.env_remove("LOTUS_QLEVER_TIMEOUT");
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
