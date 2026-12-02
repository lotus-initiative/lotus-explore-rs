// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Recovery notice displayed when no renderable graph edges exist for the current state.

use crate::app::routes::Route;
use crate::components::ui::button::Button;
use crate::i18n::{Locale, TextKey, t};
use dioxus::prelude::*;
use lotus_explore_core::graph::GraphEmptyReason;

#[component]
pub(super) fn GraphEmptyReasonNotice(
    reason: Option<GraphEmptyReason>,
    locale: Locale,
    has_active_filters: bool,
    on_back_to_overview: EventHandler<()>,
    on_clear_filters: EventHandler<()>,
) -> Element {
    let msg = match reason {
        Some(GraphEmptyReason::NoOccurrenceEdges) => t(locale, TextKey::GraphNoOccurrenceEdges),
        Some(GraphEmptyReason::CenterNotInRows) => t(locale, TextKey::GraphCenterNotInRows),
        Some(GraphEmptyReason::NoRows) | None => t(locale, TextKey::NoResults),
    };
    let btn_class = "inline-flex items-center justify-center rounded-xl border border-border bg-surface px-3.5 py-2 text-ui font-semibold text-text shadow-xs hover:bg-panel-soft focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2 min-h-[44px] min-w-[44px]";

    rsx! {
        div {
            role: "status",
            aria_live: "polite",
            class: "flex flex-col items-center justify-center gap-3 rounded-xl border border-panel-border bg-panel p-8 text-center",
            p { class: "m-0 max-w-[54ch] text-body text-muted", "{msg}" }
            div { class: "flex flex-wrap items-center justify-center gap-2",
                if matches!(reason, Some(GraphEmptyReason::CenterNotInRows)) {
                    Button {
                        r#type: "button",
                        label: t(locale, TextKey::GraphBackToOverview).to_string(),
                        class: btn_class,
                        onclick: move |_| on_back_to_overview.call(()),
                    }
                }
                if matches!(reason, Some(GraphEmptyReason::NoOccurrenceEdges)) {
                    Button {
                        r#type: "button",
                        label: t(locale, TextKey::TableAndFilters).to_string(),
                        class: btn_class,
                        onclick: move |_| Route::navigate_to_view("search"),
                    }
                }
                if has_active_filters {
                    Button {
                        r#type: "button",
                        label: t(locale, TextKey::ClearFilters).to_string(),
                        class: btn_class,
                        onclick: move |_| on_clear_filters.call(()),
                    }
                }
            }
        }
    }
}
