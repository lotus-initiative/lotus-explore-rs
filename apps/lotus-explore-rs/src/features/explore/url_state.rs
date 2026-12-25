// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use crate::i18n::Locale;
use lotus_explore_core::explore::url_codec::{
    GraphViewParams, InitialDownloadState, QueryParams, is_true_flag,
    parse_criteria_from_params as parse_criteria_with_year, parse_startup_action_from_params,
};
use lotus_model::SearchCriteria;
use std::collections::BTreeMap;

/// The app-facing startup state: the core's pure parse result plus the locale
/// the adapter detected from the browser.
#[derive(Clone, Debug, PartialEq)]
pub struct InitialUrlState {
    pub criteria: SearchCriteria,
    pub locale: Locale,
    pub download: InitialDownloadState,
    pub dark_mode: bool,
}

/// Parse the URL with the clock the adapter owns, keeping the app-facing
/// signature free of the year argument the core requires.
#[cfg_attr(
    all(test, not(target_arch = "wasm32")),
    expect(dead_code, reason = "called from AppShell startup on wasm32")
)]
pub fn parse_criteria_from_params(params: &QueryParams) -> SearchCriteria {
    parse_criteria_with_year(params, crate::clock::current_year())
}

/// Build a shareable URL with the year the adapter owns.
pub fn build_shareable_url(criteria: &SearchCriteria) -> Option<String> {
    lotus_explore_core::explore::url_codec::build_shareable_url(
        criteria,
        crate::clock::current_year(),
    )
}

/// Build a shareable `/network?...` URL with the year the adapter owns.
pub fn build_network_shareable_url(
    criteria: &SearchCriteria,
    view: &GraphViewParams,
) -> Option<String> {
    lotus_explore_core::explore::url_codec::build_network_shareable_url(
        criteria,
        crate::clock::current_year(),
        view,
    )
}

/// Combine criteria, optional `execute=true`, and visualization parameters using
/// the adapter's clock.
pub fn network_query_params(
    criteria: &SearchCriteria,
    view: &GraphViewParams,
    execute: bool,
) -> QueryParams {
    lotus_explore_core::explore::url_codec::network_query_params(
        criteria,
        crate::clock::current_year(),
        view,
        execute,
    )
}

fn detect_url_locale(params: &QueryParams) -> Locale {
    Locale::detect(
        params
            .get("lang")
            .or_else(|| params.get("locale"))
            .map_or("", String::as_str),
    )
}

#[cfg_attr(
    all(test, not(target_arch = "wasm32")),
    expect(dead_code, reason = "called from AppShell startup on wasm32")
)]
pub fn initial_url_state() -> InitialUrlState {
    let params = read_url_query_params();
    InitialUrlState {
        criteria: parse_criteria_from_params(&params),
        locale: detect_url_locale(&params),
        download: parse_startup_action_from_params(&params),
        dark_mode: params.get("dark_mode").is_some_and(|v| is_true_flag(v)),
    }
}

fn deployment_base_path(pathname: &str) -> String {
    let path = pathname.trim_end_matches('/');
    if path.is_empty() {
        return String::new();
    }
    for suffix in ["/search", "/network", "/curation", "/draw", "/faq"] {
        if let Some(base) = path.strip_suffix(suffix) {
            return base.to_string();
        }
    }
    path.to_string()
}

fn resolve_base_prefix(attr: Option<&str>, pathname: &str) -> String {
    if let Some(raw) = attr {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.trim_end_matches('/').to_string();
        }
    }
    deployment_base_path(pathname)
}

pub(crate) fn resolve_deployment_href(attr: Option<&str>, pathname: &str, path: &str) -> String {
    let mut prefix = resolve_base_prefix(attr, pathname);
    prefix.push_str(path);
    prefix
}

#[cfg(target_arch = "wasm32")]
pub fn deployment_href(path: &str) -> String {
    let attr = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.document_element())
        .and_then(|element| element.get_attribute("data-lotus-base-path"));
    let pathname = if attr.as_deref().is_none_or(|v| v.trim().is_empty()) {
        web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .unwrap_or_default()
    } else {
        String::new()
    };
    resolve_deployment_href(attr.as_deref(), &pathname, path)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn deployment_href(path: &str) -> String {
    path.to_string()
}

/// The tab icon that matches the theme this app has decided on.
///
/// A favicon is its own document, so it cannot see `data-theme` and
/// `prefers-color-scheme` inside it answers for the reader's operating system
/// rather than for this app -- which follows the OS on a first visit, but not
/// once the toggle has overridden it or a `?dark_mode=` link has said otherwise.
/// `favicon.svg` carries that OS-driven default for the first paint; once the
/// app is running it pins one of the two files here.
///
/// The `.ico` and PNG icons are left alone: a raster image has no palette to
/// swap, so browsers that pick one of those get the light mark.
/// The leading slash is not optional: `deployment_href` trims the trailing
/// slash off the base and then appends, so a bare filename joins the last
/// segment -- `/lotus-explore-rs` + `favicon-light.svg`, which 404s into the
/// SPA fallback. Every other caller passes `/`-prefixed paths for that reason.
pub fn theme_icon_href(dark_mode: bool) -> String {
    deployment_href(if dark_mode {
        "/favicon-dark.svg"
    } else {
        "/favicon-light.svg"
    })
}

/// The colour the browser paints its own chrome -- the mobile address bar, the
/// status bar, the task switcher card -- in for this theme.
///
/// `index.html` declares a `prefers-color-scheme` pair, which is right before
/// the app boots and then stops being right: the same reason the favicon needs
/// pinning. Once the theme is the reader's choice rather than the OS's, the
/// chrome has to follow the page, or a light page on a dark machine wears a dark
/// address bar.
///
/// These are the two values `index.html` already ships, so a reader who never
/// overrides sees no change at all.
pub const fn theme_chrome_color(dark_mode: bool) -> &'static str {
    if dark_mode { "#10141b" } else { "#f6f8fb" }
}

pub fn absolute_share_url(share: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some((origin, _pathname)) = origin_and_pathname() {
            return format!("{origin}{}", deployment_href(share));
        }
    }
    share.into()
}

pub fn absolute_current_url_with_query(query: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some((origin, pathname)) = origin_and_pathname() {
            return if query.is_empty() {
                format!("{origin}{pathname}")
            } else {
                format!("{origin}{pathname}?{query}")
            };
        }
    }
    if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    }
}

/// The browser's `location.origin` + `location.pathname` (no query), when available.
/// Centralizes the `web_sys::window()` lookup shared by the `absolute_*` URL builders so they
/// don't each re-open the window.
#[cfg(target_arch = "wasm32")]
fn origin_and_pathname() -> Option<(String, String)> {
    let win = web_sys::window()?;
    let loc = win.location();
    Some((loc.origin().ok()?, loc.pathname().ok()?))
}

#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::missing_const_for_fn,
        reason = "wasm32 arm reads window.location().search()"
    )
)]
pub fn read_url_query_params() -> BTreeMap<String, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(window) = web_sys::window() else {
            return BTreeMap::new();
        };
        let Ok(search) = window.location().search() else {
            return BTreeMap::new();
        };
        lotus_explore_core::explore::url_codec::parse_query_string(&search)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        BTreeMap::new()
    }
}

#[cfg(test)]
#[path = "url_state/tests.rs"]
mod tests;
