// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Error handling and HTTP response mapping for LOTUS API endpoints.

use axum::{Json, http::StatusCode, response::IntoResponse, response::Response};
use serde::Serialize;
use utoipa::ToSchema;

/// JSON error envelope returned for failed API requests.
/// `Retry-After` sent for an upstream refusal that named no wait.
const DEFAULT_RATE_LIMIT_RETRY_SECS: u64 = 30;
/// The longest `Retry-After` passed on, matching the transport's cooldown cap.
const MAX_RATE_LIMIT_RETRY_SECS: u64 = 900;

#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorResponse {
    pub error: String,
}

/// Typed HTTP API error mapped to an Axum JSON response.
#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
    /// Seconds to wait before trying again, sent as `Retry-After`.
    pub retry_after: Option<u64>,
}

impl ApiError {
    #[must_use]
    pub fn upstream_overloaded(message: impl Into<String>, retry_after: u64) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: message.into(),
            retry_after: Some(retry_after),
        }
    }

    #[must_use]
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
            retry_after: None,
        }
    }

    #[must_use]
    pub fn upstream(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            message: message.into(),
            retry_after: None,
        }
    }

    #[must_use]
    pub fn overloaded(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: message.into(),
            retry_after: None,
        }
    }

    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: message.into(),
            retry_after: None,
        }
    }

    #[must_use]
    pub fn timed_out(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::GATEWAY_TIMEOUT,
            message: message.into(),
            retry_after: None,
        }
    }

    #[must_use]
    pub fn from_fetch(context: &str, err: lotus_search::FetchError) -> Self {
        match err {
            err @ lotus_search::FetchError::TimedOut { .. } => {
                Self::timed_out(format!("{context}: {err}"))
            }
            err if err.is_rate_limited() => {
                // A 429 refusal (or a local cooldown standing in for one) is
                // about this client, so tell the caller when to come back
                // instead of reporting a broken gateway.
                let wait = err
                    .retry_after()
                    .map_or(DEFAULT_RATE_LIMIT_RETRY_SECS, |d| {
                        d.as_secs().clamp(1, MAX_RATE_LIMIT_RETRY_SECS)
                    });
                Self::upstream_overloaded(format!("{context}: {err}"), wait)
            }
            err @ lotus_search::FetchError::Http {
                status: 503 | 504, ..
            } => Self::upstream_overloaded(
                format!("{context}: {err}"),
                DEFAULT_RATE_LIMIT_RETRY_SECS,
            ),
            other => Self::upstream(format!("{context}: {other}")),
        }
    }
}

impl From<axum::http::Error> for ApiError {
    fn from(err: axum::http::Error) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: format!("response builder: {err}"),
            retry_after: None,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(ErrorResponse {
            error: self.message,
        });
        let mut response = (self.status, body).into_response();
        if let Some(seconds) = self.retry_after {
            response.headers_mut().insert("retry-after", seconds.into());
        }
        response
    }
}
