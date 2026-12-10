// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! SPARQL request dispatch with single retry and WDQS fallback.

use std::ops::AsyncFn;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use lotus_query::{FallbackService, wdqs_fallback};

use super::errors::{FetchError, ResponseFormat};
use super::policy::{
    build_request_headers, encode_sparql_form, is_qlever_endpoint, resolve_query_budget,
    summarize_error_body,
};
use super::target::{Answer, Endpoint, Service, StreamAnswer};
use super::traits::{Http, HttpResponse};

#[cfg(not(target_arch = "wasm32"))]
const RETRY_DELAY: Duration = Duration::from_millis(400);

/// Executes `query` against `endpoint`, retrying once on transient failures.
///
/// # Errors
/// Returns [`FetchError`] on network failure, non-2xx HTTP status, timeout, or empty body.
pub async fn execute<H: Http>(
    http: &H,
    endpoint: Endpoint,
    query: &str,
    format: ResponseFormat,
) -> Result<Answer, FetchError> {
    let url = endpoint.url().to_owned();
    let body = retry_once(http, &url, query, format, post_buffered).await?;
    Ok(Answer { endpoint, body })
}

/// Executes `query` against `endpoint` and returns a chunked stream reader.
///
/// # Errors
/// Returns [`FetchError`] on network failure, non-2xx status, timeout, or if chunked streaming
/// is unsupported.
pub async fn execute_streaming<H: Http>(
    http: &H,
    endpoint: Endpoint,
    query: &str,
    format: ResponseFormat,
) -> Result<StreamAnswer, FetchError> {
    let url = endpoint.url().to_owned();
    let response = retry_once(http, &url, query, format, post_headers).await?;
    let chunks = response.into_chunks()?;
    Ok(StreamAnswer { endpoint, chunks })
}

/// Executes `query` against `QLever`, falling back to WDQS when `QLever` is unreachable.
///
/// # Errors
/// Returns [`FetchError`] if the primary request fails without fallback or the fallback also fails.
pub async fn execute_with_fallback<H: Http>(
    http: &H,
    query: &str,
    format: ResponseFormat,
) -> Result<Answer, FetchError> {
    with_wdqs_fallback(http, query, format, execute).await
}

/// Executes `query` as a stream against `QLever`, falling back to WDQS when unreachable.
///
/// # Errors
/// Returns [`FetchError`] if the primary request fails without fallback or the fallback also fails.
pub async fn execute_streaming_with_fallback<H: Http>(
    http: &H,
    query: &str,
    format: ResponseFormat,
) -> Result<StreamAnswer, FetchError> {
    with_wdqs_fallback(http, query, format, execute_streaming).await
}

/// Fetches an arbitrary URL via GET without retries.
///
/// # Errors
/// Returns [`FetchError`] on transport failure or any non-2xx HTTP status.
pub async fn fetch_url<H: Http>(
    http: &H,
    url: &str,
    format: ResponseFormat,
) -> Result<Vec<u8>, FetchError> {
    let response = http.get(url, format.accept()).await?;
    let status = response.status();
    let payload = response.bytes().await?;
    if !is_ok_status(status) {
        return Err(FetchError::Http {
            status,
            message: summarize_error_body(&payload),
        });
    }
    Ok(payload.to_vec())
}

async fn retry_once<H, T, Op>(
    http: &H,
    url: &str,
    query: &str,
    format: ResponseFormat,
    op: Op,
) -> Result<T, FetchError>
where
    H: Http,
    Op: AsyncFn(&H, &str, &str, ResponseFormat) -> Result<T, FetchError>,
{
    match op(http, url, query, format).await {
        Err(err) if err.is_retryable() => {
            drop(err);
            #[cfg(not(target_arch = "wasm32"))]
            pause_before_retry(RETRY_DELAY).await;
            #[cfg(target_arch = "wasm32")]
            crate::execute::wasm::pause_before_retry().await;
            op(http, url, query, format).await
        }
        result => result,
    }
}

async fn with_wdqs_fallback<H, T, Op>(
    http: &H,
    query: &str,
    format: ResponseFormat,
    op: Op,
) -> Result<T, FetchError>
where
    H: Http,
    Op: AsyncFn(&H, Endpoint, &str, ResponseFormat) -> Result<T, FetchError>,
{
    match op(http, Endpoint::new(Service::Qlever), query, format).await {
        Ok(answer) => Ok(answer),
        Err(err) if err.is_endpoint_unavailable() => {
            drop(err);
            let (fallback_svc, rewritten) = wdqs_fallback(query);
            let service = match fallback_svc {
                FallbackService::Scholarly => Service::Scholarly,
                FallbackService::Main => Service::Wdqs,
            };
            op(http, Endpoint::new(service), &rewritten, format).await
        }
        Err(err) => Err(err),
    }
}

async fn post_buffered<H: Http>(
    http: &H,
    endpoint: &str,
    query: &str,
    format: ResponseFormat,
) -> Result<Vec<u8>, FetchError> {
    let payload = post_headers(http, endpoint, query, format)
        .await?
        .bytes()
        .await?;
    if payload.is_empty() {
        return Err(FetchError::Empty);
    }
    Ok(payload.to_vec())
}

async fn post_headers<H: Http>(
    http: &H,
    endpoint: &str,
    query: &str,
    format: ResponseFormat,
) -> Result<H::Response, FetchError> {
    let body = encode_sparql_form(endpoint, query);
    let headers = build_request_headers(endpoint);
    let response = http
        .post_form(endpoint, format.accept(), body, &headers)
        .await?;

    let status = response.status();
    if is_ok_status(status) {
        return Ok(response);
    }

    let raw_error = response.bytes().await.ok();
    let wdqs_timeout = raw_error
        .as_deref()
        .is_some_and(|bytes| is_wdqs_timeout_body(status, bytes));
    let message = raw_error
        .as_deref()
        .map_or_else(String::new, summarize_error_body);
    let qlever_timeout =
        status == 429 && is_qlever_endpoint(endpoint) && !mentions_rate_limit(&message);

    if qlever_timeout || wdqs_timeout {
        return Err(FetchError::TimedOut {
            budget: resolve_query_budget(endpoint),
            message,
        });
    }
    Err(FetchError::Http { status, message })
}

const fn is_ok_status(status: u16) -> bool {
    matches!(status, 200..300)
}

fn mentions_rate_limit(message: &str) -> bool {
    let lowered = message.to_ascii_lowercase();
    lowered.contains("too many") || lowered.contains("rate limit")
}

fn is_wdqs_timeout_body(status: u16, body: &[u8]) -> bool {
    (status >= 500 && contains_subslice(body, b"java.util.concurrent.TimeoutException"))
        || (status == 504
            && (contains_subslice(body, b"gateway_timeout")
                || contains_subslice(body, b"backend_timeout")))
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|win| win == needle)
}

#[cfg(not(target_arch = "wasm32"))]
async fn pause_before_retry(delay: Duration) {
    tokio::time::sleep(delay).await;
}
