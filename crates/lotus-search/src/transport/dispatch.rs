// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! SPARQL request dispatch with single retry and WDQS fallback.

use std::ops::AsyncFn;
use std::time::Duration;

use lotus_query::{FallbackService, wdqs_fallback};

use super::cooldown::Cooldowns;
use super::errors::{FetchError, ResponseFormat};
use super::policy::{
    build_request_headers, encode_sparql_form, is_qlever_endpoint, resolve_query_budget,
    summarize_error_body,
};
use super::target::{Answer, Endpoint, Service, StreamAnswer};
use super::traits::{Http, HttpResponse};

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
    let cooldowns = http.cooldowns();
    refuse_while_cooling_down(cooldowns, &endpoint)?;
    let url = endpoint.url().to_owned();
    let body = retry_once(http, &url, query, format, post_buffered)
        .await
        .inspect_err(|err| note_refusal(cooldowns, &endpoint, err))?;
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
    let cooldowns = http.cooldowns();
    refuse_while_cooling_down(cooldowns, &endpoint)?;
    let url = endpoint.url().to_owned();
    let response = retry_once(http, &url, query, format, post_headers)
        .await
        .inspect_err(|err| note_refusal(cooldowns, &endpoint, err))?;
    let chunks = response.into_chunks()?;
    Ok(StreamAnswer { endpoint, chunks })
}

/// Sends `query` to `endpoint` under the full request policy and returns the
/// response with its body unread, for a caller that streams the body itself.
///
/// The policy is the one every other entry point applies: the endpoint's time
/// budget, the `api-user-agent` and bearer headers, the cooldown check before
/// sending and the cooldown record after a refusal, one retry on a transient
/// failure, and the timeout/rate-limit classification of an error status.
///
/// # Errors
/// Returns [`FetchError`] on network failure, non-2xx status, or a cooldown.
pub async fn open_response<H: Http>(
    http: &H,
    endpoint: Endpoint,
    query: &str,
    format: ResponseFormat,
) -> Result<H::Response, FetchError> {
    let cooldowns = http.cooldowns();
    refuse_while_cooling_down(cooldowns, &endpoint)?;
    let url = endpoint.url().to_owned();
    retry_once(http, &url, query, format, post_headers)
        .await
        .inspect_err(|err| note_refusal(cooldowns, &endpoint, err))
}

/// Fail without a request while `endpoint`'s service is cooling down.
///
/// The error is the same 429 the endpoint itself sent, hint included, so a
/// caller handles both alike -- falling back to `WDQS`, or telling the user to
/// wait -- and the endpoint is not asked again for an answer it already gave.
fn refuse_while_cooling_down(
    cooldowns: Option<&Cooldowns>,
    endpoint: &Endpoint,
) -> Result<(), FetchError> {
    let service = endpoint.service();
    cooldowns
        .and_then(|c| c.remaining(service))
        .map_or(Ok(()), |left| {
            Err(FetchError::Http {
                status: 429,
                message: format!(
                    "{} asked this client to slow down; not sending another query yet (retry in {}s)",
                    service.name(),
                    left.as_secs().max(1)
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
            #[cfg(not(target_arch = "wasm32"))]
            pause_before_retry(RETRY_DELAY).await;
            #[cfg(target_arch = "wasm32")]
            pause_before_retry(RETRY_DELAY).await;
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

/// Whether a `QLever` 429 is a refusal of the client rather than a query that
/// ran out of time.
///
/// `QLever` uses 429 for both. The per-client budget refusal reads "...have used
/// up their budget of 600s of query time per 3600s ... Please retry in 46s";
/// before "budget" was recognised it was reported as a query timeout, which
/// neither falls back to `WDQS` nor waits, so a curation run failed outright.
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

#[cfg(not(target_arch = "wasm32"))]
async fn pause_before_retry(delay: Duration) {
    tokio::time::sleep(delay).await;
}

#[cfg(target_arch = "wasm32")]
async fn pause_before_retry(delay: Duration) {
    use wasm_bindgen::{JsCast, JsValue};

    let millis = i32::try_from(delay.as_millis()).unwrap_or(i32::MAX);
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let global = js_sys::global();
        let timer = js_sys::Reflect::get(&global, &JsValue::from_str("setTimeout")).ok();
        if let Some(set_timeout) = timer.as_ref().and_then(|f| f.dyn_ref::<js_sys::Function>())
            && set_timeout
                .call2(&global, &resolve, &JsValue::from(millis))
                .is_ok()
        {
            return;
        }
        let _ = resolve.call0(&JsValue::UNDEFINED);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}
