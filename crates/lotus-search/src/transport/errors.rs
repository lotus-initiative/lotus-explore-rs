// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Transport error types, response media formats, and retry predicates.

use lotus_query::{ExportFormat, ParseError};
use thiserror::Error;

/// Transport, protocol, or decoding failure for a single HTTP request.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FetchError {
    /// Connection, TLS, DNS, or transport-level failure.
    #[error("network error: {0}")]
    Network(String),

    /// Endpoint aborted the query after exhausting its execution time budget.
    #[error(
        "the query exceeded the endpoint's time limit ({}): {message}",
        budget.as_deref().unwrap_or("unset")
    )]
    TimedOut {
        /// Requested time budget string, if one was sent.
        budget: Option<String>,
        /// Compact diagnostic text returned by the endpoint.
        message: String,
    },

    /// Non-2xx HTTP status response.
    #[error("HTTP {status}: {message}")]
    Http {
        /// HTTP status code.
        status: u16,
        /// Compact single-line error description.
        message: String,
    },

    /// Payload failed UTF-8 or structured response parsing.
    #[error("could not parse the response: {0}")]
    Parse(String),

    /// Endpoint answered with an empty body.
    #[error("the query returned no results")]
    Empty,

    /// Streamed response ended before completion.
    #[error("the result set was cut short after {bytes_read} bytes: {reason}")]
    Truncated {
        /// Bytes received prior to truncation.
        bytes_read: u64,
        /// Cause of premature termination.
        reason: TruncationReason,
    },
}

/// Cause of an incomplete streamed HTTP body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TruncationReason {
    /// No bytes arrived before the stall watchdog expired.
    #[error("no data arrived within the timeout")]
    Stalled,

    /// Underlying connection failed mid-stream after yielding bytes.
    #[error("the connection closed before the query finished")]
    ClosedEarly,
}

impl From<ParseError> for FetchError {
    fn from(err: ParseError) -> Self {
        Self::Parse(err.message().to_owned())
    }
}

impl FetchError {
    /// Returns `true` for transient failures worth a single retry.
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        match self {
            Self::Network(_) => true,
            Self::Http { status, .. } => is_retryable_status(*status),
            Self::TimedOut { .. } | Self::Parse(_) | Self::Empty | Self::Truncated { .. } => false,
        }
    }

    /// Returns `true` if a streamed response was truncated mid-body.
    #[must_use]
    pub const fn is_truncated(&self) -> bool {
        matches!(self, Self::Truncated { .. })
    }

    /// Returns `true` when the primary endpoint cannot answer us right now: a
    /// network error, an HTTP 502, 503 or 504 from a gateway in front of it, or
    /// a rate-limit refusal. A 503/504 is what a reverse proxy answers while the
    /// engine behind it restarts or swaps its index, and the other endpoint can
    /// still answer; a `WDQS` query timeout arrives as a 504 too, but it is
    /// classified as [`Self::TimedOut`] before it gets here.
    ///
    /// A refusal is included because it is about the client, not the query:
    /// `QLever` refusing a client that has spent its hourly query-time budget
    /// says nothing about what `WDQS` would do with the same query, so falling
    /// back is both the useful answer and the polite one. A query that ran out
    /// of time is [`Self::TimedOut`] instead, and is not included.
    #[must_use]
    pub const fn is_endpoint_unavailable(&self) -> bool {
        matches!(
            self,
            Self::Network(_)
                | Self::Http {
                    status: 502..=504 | 429,
                    ..
                }
        )
    }

    /// Returns `true` when the endpoint refused the request to slow us down.
    ///
    /// Only a 429 that was not a query timeout reaches [`Self::Http`]; the
    /// timeouts become [`Self::TimedOut`] where the response is classified.
    #[must_use]
    pub const fn is_rate_limited(&self) -> bool {
        matches!(self, Self::Http { status: 429, .. })
    }

    /// How long a rate-limited endpoint asked us to wait, if it said.
    ///
    /// Read from the "retry in 46s" that `QLever` writes in its message, or the
    /// "(retry in 46s)" this crate appends from a `Retry-After` header.
    #[must_use]
    pub fn retry_after(&self) -> Option<std::time::Duration> {
        let Self::Http {
            status: 429,
            message,
        } = self
        else {
            return None;
        };
        parse_retry_in(message)
    }

    /// Returns `true` if the endpoint cancelled the query due to timeout.
    #[must_use]
    pub const fn is_timed_out(&self) -> bool {
        matches!(self, Self::TimedOut { .. })
    }

    /// Returns the HTTP status code when applicable; `TimedOut` maps to `429`.
    #[must_use]
    pub const fn status(&self) -> Option<u16> {
        match self {
            Self::Http { status, .. } => Some(*status),
            Self::TimedOut { .. } => Some(429),
            Self::Network(_) | Self::Parse(_) | Self::Empty | Self::Truncated { .. } => None,
        }
    }
}

/// Wire serialization requested via the `Accept` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseFormat {
    /// Comma-separated values (`text/csv`).
    Csv,
    /// SPARQL JSON results (`application/sparql-results+json`).
    SparqlJson,
    /// RDF Turtle (`text/turtle`).
    Turtle,
    /// RDF N-Triples (`application/n-triples`).
    NTriples,
}

impl ResponseFormat {
    /// MIME media type for the HTTP `Accept` header.
    #[must_use]
    pub const fn accept(self) -> &'static str {
        match self {
            Self::Csv => "text/csv",
            Self::SparqlJson => "application/sparql-results+json",
            Self::Turtle => "text/turtle",
            Self::NTriples => "application/n-triples",
        }
    }

    /// Corresponding `QLever` `action=` query parameter value, if supported.
    #[must_use]
    pub const fn qlever_action(self) -> Option<&'static str> {
        match self {
            Self::Csv => Some("csv_export"),
            Self::SparqlJson => Some("sparql_json_export"),
            Self::Turtle => Some("turtle_export"),
            Self::NTriples => None,
        }
    }
}

impl From<ExportFormat> for ResponseFormat {
    fn from(format: ExportFormat) -> Self {
        match format {
            ExportFormat::Csv => Self::Csv,
            ExportFormat::Json => Self::SparqlJson,
            ExportFormat::Rdf => Self::Turtle,
        }
    }
}

/// The seconds in the first "retry in N" of `message`, case-insensitively.
fn parse_retry_in(message: &str) -> Option<std::time::Duration> {
    const NEEDLE: &str = "retry in ";
    let lowered = message.to_ascii_lowercase();
    let start = lowered.find(NEEDLE)? + NEEDLE.len();
    let digits: String = lowered
        .get(start..)?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits
        .parse::<u64>()
        .ok()
        .map(std::time::Duration::from_secs)
}

/// Returns `true` for 5xx status codes; excludes 429 because `QLever` uses 429 for query timeouts.
#[must_use]
pub const fn is_retryable_status(status: u16) -> bool {
    status >= 500
}

#[cfg(test)]
#[path = "errors/tests.rs"]
mod tests;
