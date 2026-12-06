// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! URL query parameter parsing, encoding, and empty-delimiter normalization.

use dioxus::router::routable::FromQuery;
use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RouteQuery {
    params: BTreeMap<String, String>,
}

impl RouteQuery {
    /// Read a query string that is still percent-encoded.
    ///
    /// The router hands over a query it has already decoded, so `from_decoded` is
    /// what runs. This exists for a caller holding a raw `location.search`, and
    /// nothing does -- the browser reads the URL through the router.
    /// Present in a wasm *test* build as well as native: the tests below exercise the
    /// decoder directly, and gating it out of wasm is what stopped the wasm test target
    /// compiling at all.
    #[cfg(any(not(target_arch = "wasm32"), test))]
    pub fn from_encoded(query: &str) -> Self {
        Self {
            params: lotus_explore_core::explore::url_codec::parse_query_string(query),
        }
    }

    pub(super) fn from_decoded(query: &str) -> Self {
        Self {
            params: parse_decoded_query(query),
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.params.get(key).map(String::as_str)
    }

    pub const fn params(&self) -> &BTreeMap<String, String> {
        &self.params
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        self.params.insert(key.to_string(), value.to_string());
    }

    pub(super) fn remove(&mut self, key: &str) {
        self.params.remove(key);
    }
}

impl FromQuery for RouteQuery {
    fn from_query(query: &str) -> Self {
        Self::from_decoded(query)
    }
}

impl fmt::Display for RouteQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&lotus_explore_core::explore::url_codec::encode_query_params(&self.params))
    }
}

#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::missing_const_for_fn,
        reason = "wasm32 arm normalizes browser location.href"
    )
)]
pub fn normalize_empty_query() {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(window) = web_sys::window() else {
            return;
        };
        let location = window.location();
        let Ok(href) = location.href() else {
            return;
        };
        let Some(clean) = without_empty_url_delimiters(&href) else {
            return;
        };
        if let Ok(history) = window.history() {
            let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&clean));
        }
    }
}

pub(super) fn without_empty_url_delimiters(href: &str) -> Option<String> {
    let (without_hash, hash) = href
        .split_once('#')
        .map_or((href, None), |(path, hash)| (path, Some(hash)));
    let (path, query) = without_hash
        .split_once('?')
        .map_or((without_hash, None), |(path, query)| (path, Some(query)));

    let mut clean = String::with_capacity(href.len());
    clean.push_str(path);
    if let Some(query) = query.filter(|query| !query.is_empty()) {
        clean.push('?');
        clean.push_str(query);
    }
    if let Some(hash) = hash.filter(|hash| !hash.is_empty()) {
        clean.push('#');
        clean.push_str(hash);
    }
    (clean != href).then_some(clean)
}

fn parse_decoded_query(query: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in split_decoded_query(query) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if !key.is_empty() {
            map.insert(key.to_string(), value.to_string());
        }
    }
    map
}

fn split_decoded_query(query: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut json_mode = false;
    let mut seen_eq = false;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in query.char_indices() {
        if !seen_eq {
            if ch == '=' {
                seen_eq = true;
                let key = &query[start..index];
                let rest = &query[index + 1..];
                json_mode = rest.starts_with('{')
                    || (rest.starts_with('[') && !matches!(key, "smiles" | "structure"));
            } else if ch == '&' {
                parts.push(&query[start..index]);
                start = index + 1;
            }
            continue;
        }
        if json_mode {
            if in_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_string = false;
                }
                continue;
            }
            match ch {
                '"' if depth > 0 => in_string = true,
                '[' | '{' => depth = depth.saturating_add(1),
                ']' | '}' => depth = depth.saturating_sub(1),
                '&' if depth == 0 => {
                    parts.push(&query[start..index]);
                    start = index + 1;
                    seen_eq = false;
                    json_mode = false;
                }
                _ => {}
            }
        } else if ch == '&' {
            parts.push(&query[start..index]);
            start = index + 1;
            seen_eq = false;
        }
    }
    parts.push(&query[start..]);
    parts
}
