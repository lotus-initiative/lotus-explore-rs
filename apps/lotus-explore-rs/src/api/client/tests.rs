// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `client`, in their own file.

#[cfg(target_arch = "wasm32")]
use super::*;

#[cfg(target_arch = "wasm32")]
#[test]
fn resolve_api_url_joins_relative_paths() {
    assert_eq!(
        resolve_api_url("https://api.example.org", "/v1/export-file/abc/csv"),
        "https://api.example.org/v1/export-file/abc/csv"
    );
    assert_eq!(
        resolve_api_url("https://api.example.org/", "v1/export-file/abc/csv"),
        "https://api.example.org/v1/export-file/abc/csv",
        "relative path joins with base"
    );
    assert_eq!(
        resolve_api_url("https://api.example.org/", "   "),
        "",
        "empty or whitespace URL stays empty rather than rewriting to API root"
    );
}

#[cfg(target_arch = "wasm32")]
#[test]
fn normalize_export_urls_drops_blank_optional_gz_urls() {
    let normalized = normalize_export_urls(
        "https://api.example.org/",
        lotus_explore_core::api::dto::ExportUrlResponse {
            csv_url: "/v1/export-file/k/csv".into(),
            json_url: "/v1/export-file/k/json".into(),
            rdf_url: "/v1/export-file/k/ttl".into(),
            csv_gz_url: Some(String::new()),
            json_gz_url: Some("  ".into()),
            rdf_gz_url: Some("/v1/export-file/k/ttl?gz=1".into()),
            expires_in_secs: 600,
        },
    );
    assert_eq!(normalized.csv_gz_url, None, "empty csv_gz_url becomes None");
    assert_eq!(
        normalized.json_gz_url, None,
        "whitespace json_gz_url becomes None"
    );
    assert_eq!(
        normalized.rdf_gz_url.as_deref(),
        Some("https://api.example.org/v1/export-file/k/ttl?gz=1"),
        "non-empty optional URL still resolves against base"
    );
}
