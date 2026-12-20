// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `config`, in their own file.

use super::*;

#[test]
fn normalize_base_trims_trailing_slash() {
    assert_eq!(
        normalize_api_base("https://api.example.org/"),
        Some("https://api.example.org".to_string())
    );
}

#[test]
fn normalize_base_rejects_non_http_scheme() {
    assert_eq!(normalize_api_base("ftp://api.example.org"), None);
    assert_eq!(normalize_api_base("api.example.org"), None);
}

#[test]
fn normalize_base_rejects_sparql_endpoints() {
    assert_eq!(normalize_api_base("https://api/wikidata"), None);
    assert_eq!(normalize_api_base("https://qlever.dev/api/wikidata"), None);
    assert_eq!(
        normalize_api_base("https://query.wikidata.org/sparql"),
        None
    );
    assert_eq!(
        normalize_api_base("https://query-next.wikidata.org/sparql"),
        None
    );
    assert_eq!(
        normalize_api_base("https://query-scholarly.wikidata.org/sparql"),
        None
    );
    assert_eq!(
        normalize_api_base("https://query-scholarly-next.wikidata.org/sparql"),
        None
    );
}

#[test]
fn a_runtime_api_base_is_honoured_only_for_loopback_hosts() {
    assert_eq!(
        normalize_runtime_api_base("http://127.0.0.1:8787/"),
        Some("http://127.0.0.1:8787".to_string()),
        "the documented local-dev override must keep working"
    );
    assert_eq!(
        normalize_runtime_api_base("http://localhost:8787"),
        Some("http://localhost:8787".to_string()),
        "localhost is loopback"
    );
    assert_eq!(
        normalize_runtime_api_base("http://127.0.0.2"),
        Some("http://127.0.0.2".to_string()),
        "127.0.0.0/8 IPv4 loopback is loopback"
    );
    assert_eq!(
        normalize_runtime_api_base("http://[::1]"),
        Some("http://[::1]".to_string()),
        "IPv6 loopback without port is loopback"
    );
    assert_eq!(
        normalize_runtime_api_base("http://[::1]:8787"),
        Some("http://[::1]:8787".to_string()),
        "IPv6 loopback is loopback"
    );
    for hostile in [
        "https://evil.example.org",
        "https://localhost.evil.example.org",
        "https://127.0.0.1@evil.example.org",
        "https://evil.example.org/?x=localhost",
        "https://127.evil.com",
        "https://127.0.0.1.evil.com",
        "http://[::1]evil.com",
        "http://[::1",
        "http://localhost:abc",
        "http://localhost:",
    ] {
        assert_eq!(
            normalize_runtime_api_base(hostile),
            None,
            "a link must not be able to point the published site at {hostile}"
        );
    }
}
