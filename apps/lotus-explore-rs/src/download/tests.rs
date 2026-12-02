// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use super::ExportFormat;

#[test]
fn parse_download_format_supports_documented_aliases() {
    assert_eq!(ExportFormat::parse("csv"), Some(super::ExportFormat::Csv));
    assert_eq!(ExportFormat::parse("json"), Some(ExportFormat::Json));
    assert_eq!(ExportFormat::parse("ndjson"), Some(ExportFormat::Json));
    assert_eq!(ExportFormat::parse("ttl"), Some(ExportFormat::Rdf));
    assert_eq!(ExportFormat::parse(" JSON "), Some(ExportFormat::Json));
    assert_eq!(ExportFormat::parse("TTL"), Some(ExportFormat::Rdf));
    // Still accepted so export links handed out before the rename keep resolving.
    assert_eq!(ExportFormat::parse("rdf"), Some(ExportFormat::Rdf));
    assert_eq!(ExportFormat::parse("turtle"), None);
}

#[test]
fn gz_or_plain_url_prefers_non_empty_gz() {
    assert_eq!(
        super::gz_or_plain_url(Some("https://x/file.csv.gz"), "https://x/file.csv"),
        "https://x/file.csv.gz"
    );
}

#[test]
fn gz_or_plain_url_falls_back_to_plain_when_gz_empty() {
    assert_eq!(
        super::gz_or_plain_url(Some(""), "https://x/file.csv"),
        "https://x/file.csv"
    );
    assert_eq!(
        super::gz_or_plain_url(Some("   "), "https://x/file.csv"),
        "https://x/file.csv"
    );
    assert_eq!(
        super::gz_or_plain_url(None, "https://x/file.csv"),
        "https://x/file.csv",
        "None gz must fall back to plain URL"
    );
    assert_eq!(
        super::gz_or_plain_url(None, ""),
        "",
        "empty plain fallback stays empty"
    );
}

#[test]
fn api_export_url_and_append_filename_query_behave_consistently() {
    use lotus_explore_core::api::dto::ExportUrlResponse;

    let urls = ExportUrlResponse {
        csv_url: "https://api.example/export.csv".to_owned(),
        json_url: "   ".to_owned(),
        rdf_url: "https://api.example/export.ttl".to_owned(),
        csv_gz_url: Some("https://api.example/export.csv.gz".to_owned()),
        json_gz_url: Some(String::new()),
        rdf_gz_url: None,
    };

    assert_eq!(
        super::api_export_url(ExportFormat::Csv, &urls),
        Some("https://api.example/export.csv.gz"),
        "CSV should prefer non-empty gzip URL"
    );
    assert_eq!(
        super::api_export_url(ExportFormat::Json, &urls),
        None,
        "blank plain and gz JSON URLs must return None"
    );
    assert_eq!(
        super::api_export_url(ExportFormat::Rdf, &urls),
        Some("https://api.example/export.ttl"),
        "RDF without gz URL should return plain URL"
    );
    assert_eq!(
        super::append_filename_query("https://api.example/export.csv", "lotus results.csv"),
        "https://api.example/export.csv?filename=lotus%20results.csv",
        "base URL without query string uses '?'"
    );
    assert_eq!(
        super::append_filename_query("https://api.example/export?fmt=csv", "a+b.csv"),
        "https://api.example/export?fmt=csv&filename=a%2Bb.csv",
        "URL with existing query string uses '&' and percent-encodes filename"
    );
}
