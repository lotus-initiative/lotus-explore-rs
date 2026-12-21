// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! SPARQL CSV parsers, streaming splitter, and parse error type.

mod batch;
mod decode;
mod lex;
mod stream;

pub use batch::{
    CompoundMatch, ReferenceMatch, parse_compound_lookup_csv, parse_compounds_csv,
    parse_compounds_csv_capped, parse_counts_csv, parse_reference_lookup_csv, parse_taxon_csv,
};
pub use lex::CsvSplitter;
pub use stream::{
    CsvColumnarReader, TRUNCATION_TAIL_WINDOW, parse_compounds_columnar, truncation_notice,
};

/// Error returned when a response payload cannot be parsed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("could not parse the response: {message}")]
pub struct ParseError {
    message: String,
    truncation_reason: Option<&'static str>,
}

impl ParseError {
    /// Creates a `ParseError` from a displayable diagnostic message.
    pub fn new(message: impl std::fmt::Display) -> Self {
        Self {
            message: message.to_string(),
            truncation_reason: None,
        }
    }

    /// Creates a `ParseError` representing an endpoint truncation notice.
    pub fn truncated(reason: &'static str, message: impl std::fmt::Display) -> Self {
        Self {
            message: message.to_string(),
            truncation_reason: Some(reason),
        }
    }

    /// Returns the underlying diagnostic message without the outer prefix.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Returns the endpoint's truncation reason when this error came from a truncation notice.
    #[must_use]
    pub const fn truncation_reason(&self) -> Option<&'static str> {
        self.truncation_reason
    }
}
