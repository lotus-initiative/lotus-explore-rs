// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Error recovery coordination — intelligent retry decisions based on error classification.

use crate::explore::error::DomainError;
use crate::explore::transport_classification::{TransportFailureKind, classify_transport_error};
use crate::ports::RepositoryError;

/// Encapsulates retry decision-making for a failed search operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::explore) struct RetryDecision {
    /// Whether the search should be retried.
    pub should_retry: bool,
    /// If retrying, how long to wait (milliseconds) before attempting.
    pub backoff_ms: Option<u64>,
    /// Short classification of the error for telemetry/logging.
    pub error_class: ErrorClass,
}

/// A coarse class of search failure, used to decide whether to retry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorClass {
    /// Validation error (user input is wrong, don't retry).
    Validation,
    /// Environment/application configuration problem.
    Configuration,
    /// Network timeout or connection error (transient, retry with backoff).
    Network,
    /// HTTP 5xx or comparable upstream failure.
    Server,
    /// Upstream SPARQL cache conflict (transient, retry immediately).
    CacheConflict,
    /// Rate limit or query queue full (transient, retry with backoff).
    RateLimit,
    /// The endpoint cancelled the query for running over its time budget.
    ///
    /// Not transient, and the distinction from `RateLimit` is the point of the
    /// class: `RateLimit` means the endpoint wants fewer requests per second,
    /// this means it wants a smaller query.
    QueryTooExpensive,
    /// HTTP 4xx request rejected for non-syntax reasons.
    BadRequest,
    /// Query syntax error (permanent, don't retry).
    QuerySyntax,
    /// Parse error (permanent, don't retry).
    Parse,
    /// The result set was cut short (permanent for this query, don't retry:
    /// a retry re-downloads the same prefix and arrives at the same place).
    Truncated,
    /// Memory pressure in the browser runtime.
    #[cfg(target_arch = "wasm32")]
    Memory,
}

impl ErrorClass {
    /// A short, stable key for telemetry and logging.
    #[must_use]
    pub const fn as_key(self) -> &'static str {
        match self {
            Self::Validation => "validation",
            Self::Configuration => "configuration",
            Self::Network => "network",
            Self::Server => "server",
            Self::CacheConflict => "cache_conflict",
            Self::RateLimit => "rate_limit",
            Self::QueryTooExpensive => "query_too_expensive",
            Self::BadRequest => "bad_request",
            Self::QuerySyntax => "query_syntax",
            Self::Parse => "parse",
            Self::Truncated => "truncated",
            #[cfg(target_arch = "wasm32")]
            Self::Memory => "memory",
        }
    }
}

/// Determine retry strategy for a failed search given the error and attempt count.
#[must_use]
pub(in crate::explore) fn classify_error_recovery(
    error: &DomainError,
    attempt: u32,
) -> RetryDecision {
    match error {
        DomainError::Validation(_) => RetryDecision {
            should_retry: false,
            backoff_ms: None,
            error_class: ErrorClass::Validation,
        },

        DomainError::Parse(_) => RetryDecision {
            should_retry: false,
            backoff_ms: None,
            error_class: ErrorClass::Parse,
        },

        DomainError::Transport { source, .. } => classify_transport_error_recovery(source, attempt),

        #[cfg(target_arch = "wasm32")]
        DomainError::MemoryLimit { .. } => RetryDecision {
            should_retry: false,
            backoff_ms: None,
            error_class: ErrorClass::Memory,
        },
    }
}

impl RetryDecision {
    const fn permanent(error_class: ErrorClass) -> Self {
        Self {
            should_retry: false,
            backoff_ms: None,
            error_class,
        }
    }
}

/// Classify a transport-layer error and determine retry strategy.
fn classify_transport_error_recovery(repo_error: &RepositoryError, attempt: u32) -> RetryDecision {
    match classify_transport_error(repo_error) {
        TransportFailureKind::Configuration => RetryDecision::permanent(ErrorClass::Configuration),
        TransportFailureKind::Network => RetryDecision {
            should_retry: true,
            backoff_ms: Some(backoff_delay_ms(attempt)),
            error_class: ErrorClass::Network,
        },
        TransportFailureKind::Server => RetryDecision {
            should_retry: true,
            backoff_ms: Some(backoff_delay_ms(attempt)),
            error_class: ErrorClass::Server,
        },
        TransportFailureKind::CacheConflict => RetryDecision {
            should_retry: true,
            backoff_ms: Some(100),
            error_class: ErrorClass::CacheConflict,
        },
        TransportFailureKind::RateLimit => RetryDecision {
            should_retry: true,
            backoff_ms: Some(rate_limit_backoff_ms(attempt)),
            error_class: ErrorClass::RateLimit,
        },
        // Non-retryable: QLever cancels queries exceeding budget with 429; only narrowing helps.
        TransportFailureKind::QueryTooExpensive => {
            RetryDecision::permanent(ErrorClass::QueryTooExpensive)
        }
        TransportFailureKind::BadRequest => RetryDecision::permanent(ErrorClass::BadRequest),
        TransportFailureKind::QuerySyntax => RetryDecision::permanent(ErrorClass::QuerySyntax),
        TransportFailureKind::Parse => RetryDecision::permanent(ErrorClass::Parse),
        // Non-retryable: truncated streams already transferred most of a large body.
        TransportFailureKind::Truncated => RetryDecision::permanent(ErrorClass::Truncated),
    }
}

/// Compute exponential backoff for retry attempt.
/// Base 100ms, doubles each attempt (`2^(attempt+1)`), capped at 10s.
fn backoff_delay_ms(attempt: u32) -> u64 {
    const BASE_MS: u64 = 100;
    const MAX_MS: u64 = 10_000;
    let exponent = attempt.saturating_add(1).min(7); // 100 * 2^7 = 12_800, rounded down to cap
    (BASE_MS << exponent).min(MAX_MS)
}

/// Backoff for 429 / rate-limit retries.
fn rate_limit_backoff_ms(attempt: u32) -> u64 {
    const BASE_MS: u64 = 1_000;
    const MAX_MS: u64 = 10_000;
    // 1 000 * 2^attempt, capped at 10s.
    let exponent = attempt.min(4);
    (BASE_MS << exponent).min(MAX_MS)
}

#[cfg(test)]
#[path = "error_recovery/tests.rs"]
mod tests;
