// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Export format metadata, MIME types, and filename sanitization.

use crate::query::construct_from_select;

/// Supported archive output formats for LOTUS result exports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExportFormat {
    /// RFC 4180 comma-separated values.
    Csv,
    /// SPARQL Query Results JSON (`json` / `ndjson`).
    Json,
    /// RDF/Turtle triples (`ttl` / `rdf`).
    Rdf,
}

impl ExportFormat {
    /// Parses a format token (`csv`, `json`, `ndjson`, `ttl`, `rdf`), case-insensitively.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let token = s.trim();
        if token.eq_ignore_ascii_case("csv") {
            Some(Self::Csv)
        } else if token.eq_ignore_ascii_case("json") || token.eq_ignore_ascii_case("ndjson") {
            Some(Self::Json)
        } else if token.eq_ignore_ascii_case("ttl") || token.eq_ignore_ascii_case("rdf") {
            Some(Self::Rdf)
        } else {
            None
        }
    }

    /// Canonical filename extension without a leading dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Rdf => "ttl",
        }
    }

    /// `QLever` `action=` query parameter value for this format.
    #[must_use]
    pub const fn qlever_action(self) -> &'static str {
        match self {
            Self::Csv => "csv_export",
            Self::Json => "qlever_json_export",
            Self::Rdf => "turtle_export",
        }
    }

    /// Rewrites `query` as `CONSTRUCT` for `Rdf`; returns `query` unchanged for `Csv` and `Json`.
    #[must_use]
    pub fn prepared_query(self, query: &str) -> String {
        match self {
            Self::Rdf => construct_from_select(query),
            Self::Csv | Self::Json => query.to_owned(),
        }
    }

    /// HTTP `Content-Type` header value for this format.
    #[must_use]
    pub const fn content_type(self) -> &'static str {
        match self {
            Self::Csv => "text/csv;charset=utf-8",
            Self::Json => "application/sparql-results+json;charset=utf-8",
            Self::Rdf => "text/turtle;charset=utf-8",
        }
    }

    /// Canonical short name for logs and metric labels.
    #[must_use]
    pub const fn log_name(self) -> &'static str {
        self.extension()
    }
}

/// Sanitizes an arbitrary string into a safe download filename segment.
#[must_use]
pub fn sanitize_download_filename(input: &str) -> String {
    let mut cleaned = String::with_capacity(input.len());
    for ch in input.trim().chars() {
        let invisible = ch.is_control()
            || matches!(
                ch,
                '\u{200E}'
                    | '\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{FEFF}'
            );
        if invisible {
            continue;
        }
        let mapped = match ch {
            '/' | '\\' | '"' | '\'' | ';' | '*' | '?' | '<' | '>' | '|' => '_',
            other => other,
        };
        cleaned.push(mapped);
    }
    cleaned.trim_matches('.').trim().to_owned()
}
