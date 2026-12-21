// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! SPARQL request dispatch with single retry and WDQS fallback.

use std::ops::AsyncFn;
use std::time::Duration;

use super::cooldown::Cooldowns;
use super::errors::{FetchError, ResponseFormat};
use super::policy::{
    build_request_headers, encode_sparql_form, is_qlever_endpoint, resolve_query_budget,
    summarize_error_body,
};
use super::target::{Answer, Endpoint, Service, StreamAnswer};
use super::traits::{Http, HttpResponse};
use crate::pipeline::fallback_target;

const RETRY_DELAY: Duration = Duration::from_millis(400);

async fn dispatch_with_policy<H, T, Op>(
    http: &H,
    endpoint: &Endpoint,
    query: &str,
    format: ResponseFormat,
    op: Op,
) -> Result<T, FetchError>
where
    H: Http,
    Op: AsyncFn(&H, &str, &str, ResponseFormat) -> Result<T, FetchError>,
{
    let cooldowns = http.cooldowns();
    refuse_while_cooling_down(cooldowns, endpoint)?;
    let url = endpoint.url().to_owned();
    retry_once(http, &url, query, format, op)
        .await
        .inspect_err(|err| note_refusal(cooldowns, endpoint, err))
}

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
    let body = dispatch_with_policy(http, &endpoint, query, format, post_buffered).await?;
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
    let response = open_response(http, endpoint.clone(), query, format).await?;
    let chunks = response.into_chunks()?;
    Ok(StreamAnswer { endpoint, chunks })
}

/// Sends `query` to `endpoint` under the full request policy and returns the
/// response with its body unread, for a caller that streams the body itself.
///
/// # Errors
/// Returns [`FetchError`] on network failure, non-2xx status, or a cooldown.
pub async fn open_response<H: Http>(
    http: &H,
    endpoint: Endpoint,
    query: &str,
    format: ResponseFormat,
) -> Result<H::Response, FetchError> {
    dispatch_with_policy(http, &endpoint, query, format, post_headers).await
}

/// Fail without a request while `endpoint`'s service is cooling down.
///
/// Ceiling-round a cooldown duration to whole seconds (minimum 1s) so callers
/// sleeping `retry_after + margin` do not wake before expiry.
const fn cooldown_retry_secs(left: Duration) -> u64 {
    let base = left.as_secs();
    let rounded = if left.subsec_nanos() > 0 {
        base + 1
    } else {
        base
    };
    if rounded == 0 { 1 } else { rounded }
}

/// Emits the same 429 shape (with retry hint) as an upstream refusal so callers
/// fall back to `WDQS` or wait identically.
fn refuse_while_cooling_down(
    cooldowns: Option<&Cooldowns>,
    endpoint: &Endpoint,
) -> Result<(), FetchError> {
    let service = endpoint.service();
    cooldowns
        .and_then(|c| c.remaining(service))
        .map_or(Ok(()), |left| {
            let secs = cooldown_retry_secs(left);
            Err(FetchError::Http {
                status: 429,
                message: format!(
                    "{} asked this client to slow down; not sending another query yet (retry in {}s)",
                    service.name(),
                    secs
                ),
            })
        })
}

fn note_refusal(cooldowns: Option<&Cooldowns>, endpoint: &Endpoint, err: &FetchError) {
    if let Some(cooldowns) = cooldowns
        && err.is_rate_limited()
    {
        cooldowns.note_refusal(endpoint.service(), err.retry_after());
    }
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
            let _ = http.pause(RETRY_DELAY).await;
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
            let (service, rewritten) = fallback_target(query);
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
    Ok(payload.into())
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
    let header_hint = response.retry_after();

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
    let message = match header_hint {
        Some(wait) if status == 429 && !message.to_ascii_lowercase().contains("retry in") => {
            format!("{message} (retry in {}s)", wait.as_secs())
        }
        _ => message,
    };
    Err(FetchError::Http { status, message })
}

const fn is_ok_status(status: u16) -> bool {
    matches!(status, 200..300)
}

/// Returns `true` when a `QLever` 429 message indicates client throttling or
/// query-time budget exhaustion rather than an individual query timeout.
fn mentions_rate_limit(message: &str) -> bool {
    let lowered = message.to_ascii_lowercase();
    ["too many", "rate limit", "budget", "retry in", "quota"]
        .iter()
        .any(|needle| lowered.contains(needle))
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

#[cfg(test)]
#[path = "dispatch/tests.rs"]
mod tests;
