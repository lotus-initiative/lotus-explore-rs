// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

pub fn api_base_url() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        // A runtime override is honoured only for a loopback host. Accepting any
        // host here let a crafted link swap the data source of the published site
        // and render fabricated occurrences under its banner; GitHub Pages sends no
        // CSP that would stop it. A deployment that needs a remote API sets
        // `LOTUS_API_BASE` at build time instead.
        if let Some(base) = runtime_query_param("api_base")
            && let Some(normalized) = normalize_runtime_api_base(&base)
        {
            return Some(normalized);
        }
    }

    if let Some(base) = option_env!("LOTUS_API_BASE")
        && let Some(normalized) = normalize_api_base(base)
    {
        return Some(normalized);
    }

    None
}

fn normalize_api_base(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return None;
    }
    if is_sparql_endpoint(trimmed) {
        return None;
    }
    Some(trimmed.to_string())
}

#[cfg(any(target_arch = "wasm32", test))]
/// Normalises an `?api_base=` value from the page URL, accepting only loopback hosts.
fn normalize_runtime_api_base(value: &str) -> Option<String> {
    normalize_api_base(value).filter(|base| is_loopback_base(base))
}

#[cfg(any(target_arch = "wasm32", test))]
fn is_loopback_base(base: &str) -> bool {
    let Some(rest) = base
        .strip_prefix("http://")
        .or_else(|| base.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let Some((v6, after)) = rest.split_once(']') else {
            return false;
        };
        if !after.is_empty()
            && !after
                .strip_prefix(':')
                .is_some_and(|p| !p.is_empty() && p.parse::<u16>().is_ok())
        {
            return false;
        }
        return v6
            .parse::<std::net::Ipv6Addr>()
            .is_ok_and(|ip| ip.is_loopback());
    }
    let host = if let Some((host, port)) = authority.split_once(':') {
        if port.is_empty() || port.parse::<u16>().is_err() {
            return false;
        }
        host
    } else {
        authority
    };
    let host = host.to_ascii_lowercase();
    host == "localhost"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn is_sparql_endpoint(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    value.contains("qlever")
        || value.contains("query.wikidata.org")
        || value.contains("query-next.wikidata.org")
        || value.contains("query-scholarly.wikidata.org")
        || value.contains("query-scholarly-next.wikidata.org")
        || value.ends_with("/wikidata")
}

#[cfg(target_arch = "wasm32")]
fn runtime_query_param(name: &str) -> Option<String> {
    let window = web_sys::window()?;
    let search = window.location().search().ok()?;
    let query = search.trim_start_matches('?');
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let mut parts = pair.splitn(2, '=');
        let key = parts.next().unwrap_or_default();
        let value = parts.next().unwrap_or_default();
        let decoded_key = lotus_model::percent_decode(key).ok()?;
        if decoded_key == name {
            return lotus_model::percent_decode(value)
                .ok()
                .map(std::borrow::Cow::into_owned);
        }
    }
    None
}

#[cfg(test)]
#[path = "config/tests.rs"]
mod tests;
