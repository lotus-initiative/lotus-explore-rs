// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![allow(clippy::expect_used, clippy::indexing_slicing)]

use super::*;

#[test]
fn the_digest_is_sha256() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn the_manifest_says_where_when_how_and_what() {
    let options = PipelineOptions {
        endpoint: lotus_search::Endpoint::from_env(lotus_search::Service::Qlever, |_| None),
        now: "2026-12-19T00:00:00Z",
        year: 2026,
    };
    let summary = ExportSummary {
        triplets: 3,
        compounds: 2,
        taxa: 1,
        references: 1,
        rows_written: 3,
    };
    let files = [SnapshotFile {
        name: "frozen.csv".into(),
        sha256: sha256_hex(b"x"),
    }];
    let manifest: serde_json::Value = serde_json::from_str(&snapshot_manifest(
        &options,
        &summary,
        &files,
        "lotus 0.1.0",
    ))
    .expect("the manifest is JSON");

    assert_eq!(manifest["created"], "2026-12-19T00:00:00Z");
    assert_eq!(manifest["tool"], "lotus 0.1.0");
    assert_eq!(manifest["endpoint"], options.endpoint.url());
    assert_eq!(manifest["counts"]["rows"], 3);
    assert_eq!(manifest["file_sha256"]["frozen.csv"], sha256_hex(b"x"));
    assert_eq!(
        manifest["query_sha256"]["taxa"],
        sha256_hex(EXPORT_TAXA_QUERY.as_bytes())
    );
    assert_eq!(
        sha256sums(&files),
        format!("{}  frozen.csv\n", sha256_hex(b"x"))
    );
}
