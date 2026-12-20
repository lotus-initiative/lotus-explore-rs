// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! What a full export is, written next to it so the files can be cited.
//!
//! A frozen export is only citable if someone can tell later what it holds
//! and how it was made: which endpoint answered, when, which queries it ran,
//! which tool version joined the rows, and the digest of every file. The
//! manifest says that, and `SHA256SUMS` lets `sha256sum -c` check the files.

use lotus_query::{
    COMPOUND_TAXON_REFERENCE_QUERY, EXPORT_COMPOUNDS_QUERY, EXPORT_REFERENCES_QUERY,
    EXPORT_TAXA_QUERY,
};
use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use super::{ExportSummary, PipelineOptions};

/// The queries a full export runs, by name.
pub const EXPORT_QUERIES: [(&str, &str); 4] = [
    ("compound_taxon_reference", COMPOUND_TAXON_REFERENCE_QUERY),
    ("compounds", EXPORT_COMPOUNDS_QUERY),
    ("taxa", EXPORT_TAXA_QUERY),
    ("references", EXPORT_REFERENCES_QUERY),
];

/// A written file and the lowercase hex SHA-256 of its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotFile {
    /// The file name, as it sits in the export directory.
    pub name: String,
    /// Lowercase hex SHA-256 of the file's bytes.
    pub sha256: String,
}

/// Lowercase hex SHA-256 of `bytes`.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    lotus_model::push_hex_lower(&mut out, &Sha256::digest(bytes));
    out
}

/// The manifest of an export, as pretty JSON.
///
/// `tool` names the program and version that ran the export.
#[must_use]
pub fn snapshot_manifest(
    options: &PipelineOptions<'_>,
    summary: &ExportSummary,
    files: &[SnapshotFile],
    tool: &str,
) -> String {
    let queries: serde_json::Map<String, serde_json::Value> = EXPORT_QUERIES
        .iter()
        .map(|(name, query)| ((*name).to_owned(), sha256_hex(query.as_bytes()).into()))
        .collect();
    let files: serde_json::Map<String, serde_json::Value> = files
        .iter()
        .map(|file| (file.name.clone(), file.sha256.clone().into()))
        .collect();
    let manifest = serde_json::json!({
        "created": options.now,
        "tool": tool,
        "endpoint": options.endpoint.url(),
        "query_sha256": queries,
        "counts": {
            "rows": summary.rows_written,
            "occurrences": summary.triplets,
            "compounds": summary.compounds,
            "taxa": summary.taxa,
            "references": summary.references,
        },
        "file_sha256": files,
        "note": "Rows are what the endpoint's index held at `created`; the index trails Wikidata.",
    });
    serde_json::to_string_pretty(&manifest).unwrap_or_default()
}

/// `SHA256SUMS` for `files`, in the format `sha256sum -c` reads.
#[must_use]
pub fn sha256sums(files: &[SnapshotFile]) -> String {
    let mut out = String::new();
    for file in files {
        let _ = writeln!(out, "{}  {}", file.sha256, file.name);
    }
    out
}

#[cfg(test)]
#[path = "snapshot/tests.rs"]
mod tests;
