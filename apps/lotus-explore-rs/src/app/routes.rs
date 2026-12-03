// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

mod query;
mod views;

use super::shell::AppShell;
use crate::i18n::Locale;
use dioxus::prelude::*;

pub use query::{RouteQuery, normalize_empty_query};
pub use route_table::Route;
pub use views::{Curation, Draw, Faq, Landing, Network, NotFound, Search};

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
        views::document_title(self, locale)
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

#[cfg(test)]
use query::without_empty_url_delimiters;

#[cfg(test)]
#[path = "routes/tests.rs"]
mod tests;
