// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Endpoint host classification, timeout budgets, form encoding, and error compaction.

use std::fmt::Write as _;

const QLEVER_DOMAIN: &str = "qlever.dev";
const QLEVER_DEFAULT_TIMEOUT: &str = "30s";
const QLEVER_UNAUTH_CAP_MS: u64 = 30_000;
const ERROR_SUMMARY_CHAR_LIMIT: usize = 240;

fn parse_scheme_host(url: &str) -> Option<(&str, &str)> {
    let (scheme, remainder) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let authority = remainder.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let host = if host_port.starts_with('[') {
        host_port
            .find(']')
            .and_then(|idx| host_port.get(..=idx))
            .unwrap_or(host_port)
    } else {
        host_port.split(':').next().unwrap_or_default()
    };
    Some((scheme, host))
}

fn is_qlever_host_name(host: &str) -> bool {
    if host.eq_ignore_ascii_case(QLEVER_DOMAIN) {
        return true;
    }
    let suffix_len = QLEVER_DOMAIN.len();
    host.len() > suffix_len
        && host.as_bytes().get(host.len() - suffix_len - 1) == Some(&b'.')
        && host
            .get(host.len() - suffix_len..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(QLEVER_DOMAIN))
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
}

pub(super) fn is_qlever_endpoint(endpoint: &str) -> bool {
    parse_scheme_host(endpoint).is_some_and(|(_, host)| is_qlever_host_name(host))
}

fn permits_bearer_auth(endpoint: &str) -> bool {
    parse_scheme_host(endpoint).is_some_and(|(scheme, host)| {
        (scheme.eq_ignore_ascii_case("https") && is_qlever_host_name(host)) || is_loopback(host)
    })
}

fn read_non_empty_env(key: &str) -> Option<String> {
    let value = std::env::var(key).ok()?;
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn parse_duration_ms(raw: &str) -> Option<u64> {
    let split_idx = raw
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(raw.len());
    let (digits, unit) = raw.split_at_checked(split_idx)?;
    let amount: u64 = digits.parse().ok()?;
    if amount == 0 {
        return None;
    }
    match unit.trim() {
        "ms" => Some(amount),
        "" | "s" | "sec" => amount.checked_mul(1_000),
        "min" => amount.checked_mul(60_000),
        _ => None,
    }
}

pub(super) fn resolve_query_budget(endpoint: &str) -> Option<String> {
    if !is_qlever_endpoint(endpoint) {
        return None;
    }
    let authenticated = read_non_empty_env("LOTUS_QLEVER_TOKEN").is_some();
    let configured = read_non_empty_env("LOTUS_QLEVER_TIMEOUT")
        .and_then(|raw| parse_duration_ms(&raw))
        .map(|ms| {
            let effective = if authenticated {
                ms
            } else {
                ms.min(QLEVER_UNAUTH_CAP_MS)
            };
            format!("{effective}ms")
        });
    Some(configured.unwrap_or_else(|| QLEVER_DEFAULT_TIMEOUT.to_owned()))
}

pub(super) fn build_request_headers(endpoint: &str) -> Vec<(&'static str, String)> {
    let token = read_non_empty_env("LOTUS_QLEVER_TOKEN");
    let mut headers = vec![("api-user-agent", crate::CLIENT_ID.to_owned())];
    if permits_bearer_auth(endpoint)
        && let Some(tok) = token
    {
        headers.push(("Authorization", format!("Bearer {tok}")));
    }
    headers
}

pub(super) fn encode_sparql_form(endpoint: &str, query: &str) -> String {
    let encoded_query = form_urlencode(query);
    resolve_query_budget(endpoint).map_or_else(
        || format!("query={encoded_query}"),
        |budget| format!("query={encoded_query}&timeout={}", form_urlencode(&budget)),
    )
}

fn form_urlencode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else if byte == b' ' {
            out.push('+');
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

pub(super) fn summarize_error_body(body: &[u8]) -> String {
    let decoded = String::from_utf8_lossy(body);
    let candidate = extract_json_str(&decoded, "exception")
        .or_else(|| extract_json_str(&decoded, "message"))
        .or_else(|| extract_html_title(&decoded))
        .or_else(|| {
            decoded
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty() && *line != "{" && *line != "}")
        })
        .unwrap_or_else(|| decoded.as_ref())
        .trim_matches(',');

    match candidate.char_indices().nth(ERROR_SUMMARY_CHAR_LIMIT) {
        Some((cut, _)) => format!("{}…", candidate.get(..cut).unwrap_or(candidate)),
        None => candidate.to_owned(),
    }
}

fn extract_html_title(text: &str) -> Option<&str> {
    if !text.contains('<') {
        return None;
    }
    let (_, after_open) = text.split_once("<title>")?;
    let (inner, _) = after_open.split_once("</title>")?;
    let trimmed = inner.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn extract_json_str<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let token = format!("\"{key}\"");
    let (_, after_key) = text.split_once(&token)?;
    let after_colon = after_key.trim_start().strip_prefix(':')?.trim_start();
    let value_start = after_colon.strip_prefix('"')?;

    let mut iter = value_start.char_indices();
    while let Some((idx, ch)) = iter.next() {
        match ch {
            '\\' => {
                let _ = iter.next();
            }
            '"' => return value_start.get(..idx),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests;
