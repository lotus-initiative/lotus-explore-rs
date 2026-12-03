// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Route view wrapper components and localized `<title>` formatting.

use super::Route;
use super::query::RouteQuery;
use crate::app::shell::ExplorePage;
use crate::components::data_curation_page::DataCurationPage;
use crate::components::not_found::NotFoundPage;
use crate::i18n::Locale;
use crate::pages::draw_page::DrawPage;
use crate::pages::network_page::NetworkPage;
use dioxus::prelude::*;

/// Unique localized page title for `<title>` on the active route.
pub(super) fn document_title(route: &Route, locale: Locale) -> String {
    let base = crate::i18n::t(locale, crate::i18n::TextKey::PageTitle);
    match route {
        Route::Landing { .. } => base.to_owned(),
        Route::Search { .. } => {
            format!("{} — {base}", crate::i18n::view_label_explorer(locale))
        }
        Route::Network { .. } => {
            format!("{} — {base}", crate::i18n::view_label_network(locale))
        }
        Route::Curation { .. } => format!(
            "{} — {base}",
            crate::i18n::view_label_curation_explorer(locale)
        ),
        Route::Draw { .. } => format!("{} — {base}", crate::i18n::view_label_draw(locale)),
        Route::Faq { .. } => format!("{} — {base}", crate::i18n::faq::faq_nav_label(locale)),
        Route::NotFound { .. } => {
            format!(
                "{} — {base}",
                crate::i18n::t(locale, crate::i18n::TextKey::PageNotFound)
            )
        }
    }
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
