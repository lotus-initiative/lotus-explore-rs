// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use super::shell::{AppShell, ExplorePage};
use crate::components::data_curation_page::DataCurationPage;
use crate::components::not_found::NotFoundPage;
use crate::i18n::Locale;
use crate::pages::draw_page::DrawPage;
use crate::pages::network_page::NetworkPage;
use dioxus::prelude::*;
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

    fn from_decoded(query: &str) -> Self {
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

    fn set(&mut self, key: &str, value: &str) {
        self.params.insert(key.to_string(), value.to_string());
    }

    fn remove(&mut self, key: &str) {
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

pub use route_table::Route;

/// Holds only `Route`, so the allow below covers the impls `Routable` generates
/// beside it and nothing else in this file. Since Rust 1.100 that generated code
/// trips `unreachable_code`; it is not code this crate can edit.
#[allow(
    unreachable_code,
    reason = "the `Routable` derive's generated impls read as unreachable since Rust 1.100"
)]
mod route_table {
    use super::{AppShell, Curation, Draw, Faq, Landing, Network, NotFound, RouteQuery, Search};
    use dioxus::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, Routable)]
    #[rustfmt::skip]
    pub enum Route {
        #[layout(AppShell)]
        #[route("/?:..query#:hash")]
        Landing { query: RouteQuery, hash: String },

        #[route("/search?:..query#:hash")]
        Search { query: RouteQuery, hash: String },

        #[route("/network?:..query#:hash")]
        Network { query: RouteQuery, hash: String },

        #[route("/curation?:..query#:hash")]
        Curation { query: RouteQuery, hash: String },

        #[route("/draw?:..query#:hash")]
        Draw { query: RouteQuery, hash: String },

        #[route("/faq?:..query#:hash")]
        Faq { query: RouteQuery, hash: String },

        #[route("/:..segments")]
        NotFound { segments: Vec<String> },
    }
}

impl Route {
    // Only the tests below read this, so it is not compiled into a binary that
    // has no tests to run.
    #[cfg(test)]
    pub fn query_string(&self) -> String {
        self.query_value().to_string()
    }

    pub(crate) fn query_value(&self) -> RouteQuery {
        match self {
            Self::Landing { query, .. }
            | Self::Search { query, .. }
            | Self::Network { query, .. }
            | Self::Curation { query, .. }
            | Self::Draw { query, .. }
            | Self::Faq { query, .. } => query.clone(),
            Self::NotFound { .. } => RouteQuery::default(),
        }
    }

    pub fn navigation_string(&self) -> String {
        let path = match self {
            Self::Landing { .. } => "/".to_string(),
            Self::Search { .. } => "/search".to_string(),
            Self::Network { .. } => "/network".to_string(),
            Self::Curation { .. } => "/curation".to_string(),
            Self::Draw { .. } => "/draw".to_string(),
            Self::Faq { .. } => "/faq".to_string(),
            Self::NotFound { segments } => format!("/{}", segments.join("/")),
        };
        let query = self.query_value().to_string();
        let hash = self.hash();
        let mut url = path;
        if !query.is_empty() {
            url.push('?');
            url.push_str(&query);
        }
        if !hash.is_empty() {
            url.push('#');
            url.push_str(hash);
        }
        url
    }

    pub fn hash(&self) -> &str {
        match self {
            Self::Landing { hash, .. }
            | Self::Search { hash, .. }
            | Self::Network { hash, .. }
            | Self::Curation { hash, .. }
            | Self::Draw { hash, .. }
            | Self::Faq { hash, .. } => hash,
            Self::NotFound { .. } => "",
        }
    }

    pub const fn view_key(&self) -> &'static str {
        match self {
            // `/` is the search form, so the Search tab is the current one there.
            Self::Landing { .. } | Self::Search { .. } => "search",
            Self::Network { .. } => "network",
            Self::Curation { .. } => "curation",
            Self::Draw { .. } => "draw",
            Self::Faq { .. } => "faq",
            Self::NotFound { .. } => "not-found",
        }
    }

    /// Unique localized page title for `<title>` on the active route.
    pub fn document_title(&self, locale: Locale) -> String {
        let base = crate::i18n::t(locale, crate::i18n::TextKey::PageTitle);
        match self {
            Self::Landing { .. } => base.to_owned(),
            Self::Search { .. } => {
                format!("{} — {base}", crate::i18n::view_label_explorer(locale))
            }
            Self::Network { .. } => {
                format!("{} — {base}", crate::i18n::view_label_network(locale))
            }
            Self::Curation { .. } => format!(
                "{} — {base}",
                crate::i18n::view_label_curation_explorer(locale)
            ),
            Self::Draw { .. } => format!("{} — {base}", crate::i18n::view_label_draw(locale)),
            Self::Faq { .. } => format!("{} — {base}", crate::i18n::faq::faq_nav_label(locale)),
            Self::NotFound { .. } => {
                format!(
                    "{} — {base}",
                    crate::i18n::t(locale, crate::i18n::TextKey::PageNotFound)
                )
            }
        }
    }

    fn page_query(&self) -> RouteQuery {
        let current = self.query_value();
        let mut query = RouteQuery::default();
        for key in ["lang", "dark_mode", "api_base"] {
            if let Some(value) = current.get(key) {
                query.set(key, value);
            }
        }
        query
    }

    pub fn with_view(self, view: &str) -> Self {
        let query = self.page_query();
        let hash = String::new();
        match view {
            "search" => Self::Search { query, hash },
            "network" => Self::Network { query, hash },
            "curation" => Self::Curation { query, hash },
            "draw" => Self::Draw { query, hash },
            "faq" => Self::Faq { query, hash },
            _ => Self::Landing { query, hash },
        }
    }

    pub fn with_locale(self, locale: Locale) -> Self {
        let mut query = self.query_value();
        if locale == Locale::En {
            query.remove("lang");
        } else {
            query.set("lang", locale.lang_code());
        }
        self.with_query_and_hash(query)
    }

    pub fn with_dark_mode(self, dark_mode: bool) -> Self {
        let mut query = self.query_value();
        if dark_mode {
            query.set("dark_mode", "true");
        } else {
            query.remove("dark_mode");
        }
        self.with_query_and_hash(query)
    }

    /// Replace `/network` search + visualization query parameters while preserving
    /// global page preferences (`lang`, `dark_mode`, `api_base`) and hash.
    pub fn with_network_query(
        self,
        params: &lotus_explore_core::explore::url_codec::QueryParams,
    ) -> Self {
        let mut query = self.page_query();
        for (key, value) in params {
            query.set(key, value);
        }
        let hash = self.hash().to_string();
        Self::Network { query, hash }
    }

    /// Read the active router route's decoded query parameters, if a router is mounted.
    pub fn current_query_params() -> Option<lotus_explore_core::explore::url_codec::QueryParams> {
        let router = try_consume_context::<dioxus::router::RouterContext>()?;
        let current: Self = router.current();
        Some(current.query_value().params().clone())
    }

    /// Synchronize the `/network` URL query parameters via `router.replace`,
    /// deduplicating identical serialized targets so repeated effect runs stay idempotent.
    pub fn sync_network_query(
        params: &lotus_explore_core::explore::url_codec::QueryParams,
        last_synced: &mut Option<String>,
    ) {
        let Some(router) = try_consume_context::<dioxus::router::RouterContext>() else {
            return;
        };
        let current: Self = router.current();
        if !matches!(current, Self::Network { .. }) {
            return;
        }
        let target = current.clone().with_network_query(params);
        let nav = target.navigation_string();
        if last_synced.as_deref() == Some(nav.as_str()) {
            return;
        }
        *last_synced = Some(nav.clone());
        if target != current {
            let _ = router.replace(NavigationTarget::Internal(nav));
        }
    }

    fn with_query_and_hash(self, query: RouteQuery) -> Self {
        let hash = self.hash().to_string();
        match self {
            Self::Landing { .. } => Self::Landing { query, hash },
            Self::Search { .. } => Self::Search { query, hash },
            Self::Network { .. } => Self::Network { query, hash },
            Self::Curation { .. } => Self::Curation { query, hash },
            Self::Draw { .. } => Self::Draw { query, hash },
            Self::Faq { .. } => Self::Faq { query, hash },
            Self::NotFound { segments } => Self::NotFound { segments },
        }
    }

    /// Navigate to another top-level view (`"search"`, `"network"`, …) while
    /// preserving global query parameters when a Dioxus router is mounted.
    pub fn navigate_to_view(view: &str) {
        if let Some(router) = try_consume_context::<dioxus::router::RouterContext>() {
            let current: Self = router.current();
            let target = current.clone().with_view(view);
            if target != current {
                let _ = router.push(NavigationTarget::Internal(target.navigation_string()));
            }
        }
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

fn without_empty_url_delimiters(href: &str) -> Option<String> {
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

#[component]
pub fn Landing(query: RouteQuery, hash: String) -> Element {
    let _ = (query, hash);
    rsx! { ExplorePage {} }
}

#[component]
pub fn Search(query: RouteQuery, hash: String) -> Element {
    let _ = (query, hash);
    rsx! { ExplorePage {} }
}

#[component]
pub fn Network(query: RouteQuery, hash: String) -> Element {
    let _ = (query, hash);
    rsx! { NetworkPage {} }
}

#[component]
pub fn Curation(query: RouteQuery, hash: String) -> Element {
    let _ = (query, hash);
    rsx! { DataCurationPage {} }
}

#[component]
pub fn Draw(query: RouteQuery, hash: String) -> Element {
    let _ = (query, hash);
    rsx! { DrawPage {} }
}

#[component]
pub fn Faq(query: RouteQuery, hash: String) -> Element {
    rsx! { crate::components::faq::FaqPage { query, hash } }
}

#[component]
pub fn NotFound(segments: Vec<String>) -> Element {
    let _ = segments;
    rsx! { NotFoundPage {} }
}

fn parse_decoded_query(query: &str) -> BTreeMap<String, String> {
    split_decoded_query(query)
        .into_iter()
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            if key.is_empty() {
                return None;
            }
            Some((key.to_string(), value.to_string()))
        })
        .collect()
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
                let rest = &query[index + 1..];
                json_mode = rest.starts_with('[') || rest.starts_with('{');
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

#[cfg(test)]
#[path = "routes/tests.rs"]
mod tests;
