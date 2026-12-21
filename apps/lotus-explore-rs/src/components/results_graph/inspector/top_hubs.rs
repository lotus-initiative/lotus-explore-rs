// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Top Connected Entities list for the `/network` inspector panel.

use super::super::presentation::{EntityShapeIcon, entity_badge_classes};
use crate::i18n::{Locale, TextKey, format_count, t};
use dioxus::prelude::*;
use lotus_explore_core::graph::{GraphModel, GraphNode, NodeKind};

#[component]
pub(super) fn TopHubsList(
    model: crate::features::explore::selectors::ArcPtrEq<GraphModel>,
    locale: Locale,
    on_pick: EventHandler<usize>,
) -> Element {
    rsx! {
        div { class: "flex flex-col gap-2.5",
            h3 { class: "m-0 text-body font-semibold text-text",
                "{t(locale, TextKey::TopConnectedEntities)}"
            }
            if model.0.top_hubs.is_empty() {
                p { class: "m-0 text-body text-muted", "{t(locale, TextKey::NoResults)}" }
            } else {
                ul { class: "m-0 flex list-none flex-col gap-1.5 p-0",
                    for &hub_idx in &model.0.top_hubs {
                        if let Some(hub) = model.0.nodes.get(hub_idx) {
                            HubButtonRow {
                                hub_idx,
                                node: hub.clone(),
                                locale,
                                on_pick,
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn HubButtonRow(
    hub_idx: usize,
    node: GraphNode,
    locale: Locale,
    on_pick: EventHandler<usize>,
) -> Element {
    let badge = entity_badge_classes(node.key.kind);
    let label_cls = if node.key.kind == NodeKind::Taxon {
        "min-w-0 flex-1 truncate italic text-ui font-medium text-text"
    } else {
        "min-w-0 flex-1 truncate text-ui font-medium text-text"
    };
    let deg_str = format_count(locale, usize::try_from(node.degree).unwrap_or(0));

    rsx! {
        li {
            button {
                r#type: "button",
                class: "flex min-h-[44px] w-full cursor-pointer items-center gap-2 rounded-xl border border-panel-border bg-surface px-3 py-2 text-left transition-colors hover:border-border hover:bg-panel-soft focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2",
                onclick: move |_| on_pick.call(hub_idx),
                EntityShapeIcon { kind: node.key.kind }
                span { class: label_cls, "{node.label}" }
                span { class: "shrink-0 rounded-full border px-2 py-0.5 text-micro font-semibold tabular-nums {badge}",
                    "{deg_str}"
                }
            }
        }
    }
}
