// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `QLever` query timeout budgets, bearer authentication headers, and form body encoding.

use super::error_format::urlencode;

/// The header `QLever` reads an access token from.
///
/// `Authorization: Bearer <token>`, read by `ParsedRequestBuilder::addPrefixOrGet`
/// alongside an `access-token` parameter.
pub(super) const ACCESS_TOKEN_HEADER: &str = "Authorization";

/// The `QLever` instance's own limits, as constants rather than as numbers in
/// the middle of a function.
pub(super) struct QLever;

impl QLever {
    pub(super) const HOST: &'static str = "qlever.dev";
    const DEFAULT_QUERY_BUDGET: &'static str = "30s";
    pub(super) const MAX_QUERY_BUDGET: &'static str = "30s";
    pub(super) const CLIENT_ID: &'static str = crate::CLIENT_ID;
}

/// The form body for a POST, including the time budget when the endpoint has one.
pub(super) fn form_body(endpoint: &str, query: &str) -> String {
    query_budget(endpoint).map_or_else(
        || format!("query={}", urlencode(query)),
        |budget| {
            format!(
                "query={}&timeout={}",
                urlencode(query),
                urlencode(budget.as_str())
            )
        },
    )
}

/// The time budget to ask `endpoint` for, and to hold ourselves to.
#[must_use]
pub(super) fn query_budget(endpoint: &str) -> Option<String> {
    query_budget_from(endpoint, |name| std::env::var(name).ok())
}

fn split_scheme_and_host(endpoint: &str) -> Option<(&str, &str)> {
    let (scheme, after_scheme) = endpoint
        .split_once("://")
        .filter(|(s, _)| s.eq_ignore_ascii_case("https") || s.eq_ignore_ascii_case("http"))?;
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, rest)| rest);
    let host = if host_port.starts_with('[') {
        host_port
            .find(']')
            .map_or(host_port, |end| &host_port[..=end])
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    Some((scheme, host))
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
}

fn host_is_qlever(host: &str) -> bool {
    host.eq_ignore_ascii_case(QLever::HOST) || host.to_ascii_lowercase().ends_with(".qlever.dev")
}

/// Whether `endpoint`'s authority host is `qlever.dev` or a subdomain of it.
///
/// Substring matching on the whole URL would send `LOTUS_QLEVER_TOKEN` to an
/// attacker domain carrying `qlever.dev` in its path, query, or subdomain prefix.
pub(super) fn is_qlever_host(endpoint: &str) -> bool {
    split_scheme_and_host(endpoint).is_some_and(|(_, host)| host_is_qlever(host))
}

/// Bearer credentials may travel only over HTTPS to `qlever.dev` (or a subdomain)
/// or over loopback for local reverse-proxy setups. Plaintext `http://qlever.dev`
/// is refused so a misconfigured URL never transmits credentials in the clear.
pub(super) fn allows_bearer_token(endpoint: &str) -> bool {
    let Some((scheme, host)) = split_scheme_and_host(endpoint) else {
        return false;
    };
    (scheme.eq_ignore_ascii_case("https") && host_is_qlever(host)) || is_loopback_host(host)
}

/// Like [`query_budget`], but with the environment supplied by the caller.
pub(super) fn query_budget_from<F>(endpoint: &str, mut env: F) -> Option<String>
where
    F: FnMut(&str) -> Option<String>,
{
    if !is_qlever_host(endpoint) {
        return None;
    }
    let authenticated = access_token_from(&mut env).is_some();
    Some(
        env("LOTUS_QLEVER_TIMEOUT")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .and_then(|value| {
                if authenticated {
                    parse_budget_millis(&value).map(|ms| format!("{ms}ms"))
                } else {
                    clamp_budget(&value)
                }
            })
            .unwrap_or_else(|| QLever::DEFAULT_QUERY_BUDGET.to_string()),
    )
}

/// Headers sent with every SPARQL POST request.
pub(super) fn request_headers(endpoint: &str) -> Vec<(&'static str, String)> {
    request_headers_with_token(endpoint, access_token().as_deref())
}

pub(super) fn request_headers_with_token(
    endpoint: &str,
    token: Option<&str>,
) -> Vec<(&'static str, String)> {
    let mut headers = vec![("api-user-agent", QLever::CLIENT_ID.to_string())];
    if allows_bearer_token(endpoint)
        && let Some(token) = token.map(str::trim).filter(|t| !t.is_empty())
    {
        headers.push((ACCESS_TOKEN_HEADER, format!("Bearer {token}")));
    }
    headers
}

pub(super) fn access_token() -> Option<String> {
    access_token_from(|name| std::env::var(name).ok())
}

pub(super) fn access_token_from<F>(mut env: F) -> Option<String>
where
    F: FnMut(&str) -> Option<String>,
{
    let token = env("LOTUS_QLEVER_TOKEN")?.trim().to_string();
    if token.is_empty() { None } else { Some(token) }
}

fn parse_budget_millis(value: &str) -> Option<u64> {
    let (digits, unit) = value.split_at(
        value
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(value.len()),
    );
    let amount: u64 = digits.parse().ok()?;
    if amount == 0 {
        return None;
    }
    match unit.trim() {
        "ms" => Some(amount),
        "s" | "sec" | "" => amount.checked_mul(1_000),
        "min" => amount.checked_mul(60_000),
        _ => None,
    }
}

pub(super) fn clamp_budget(value: &str) -> Option<String> {
    let millis = parse_budget_millis(value)?;
    let ceiling: u64 = QLever::MAX_QUERY_BUDGET
        .strip_suffix('s')
        .and_then(|seconds: &str| seconds.parse::<u64>().ok())
        .map_or(30_000, |seconds| seconds * 1_000);
    Some(format!("{}ms", millis.min(ceiling)))
}
