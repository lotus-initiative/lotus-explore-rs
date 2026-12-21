// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Entity inspector & Top Connected Hubs side panel for `/network`.
//!
//! Reads structure SMILES, formula, mass, `InChIKey`, and DOIs straight from
//! [`lotus_model::ColumnarResultSet`] with zero extra network calls, and reuses
//! [`crate::components::results_table::row_cells::prepared::depict_url_for_smiles`] for stereo-aware
//! 2D CDK Depict SVGs.

mod selected_node;
mod top_hubs;

use super::presentation::{entity_kind_label, projection_label};
use crate::i18n::{TextKey, format_count, t};
use dioxus::prelude::*;
use lotus_explore_core::filters::ColumnFilters;
use lotus_explore_core::graph::{GraphModel, GraphNode, GraphScope, NodeKey, NodeKind};
use selected_node::SelectedNodeView;
use top_hubs::TopHubsList;

/// Build table [`ColumnFilters`] isolating `node` when returning to `/search`.
pub(super) fn table_filter_for_node(
    node: &GraphNode,
    set: &lotus_model::ColumnarResultSet,
) -> ColumnFilters {
    let mut filters = ColumnFilters::empty();
    match node.key.kind {
        NodeKind::Compound => {
            set.compound_label(node.sample_row)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&node.qid_text)
                .clone_into(&mut filters.compound);
        }
        NodeKind::Taxon => {
            set.taxon_label(node.sample_row)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&node.qid_text)
                .clone_into(&mut filters.taxon);
        }
        NodeKind::Reference => {
            set.reference_title(node.sample_row)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&node.qid_text)
                .clone_into(&mut filters.reference);
        }
    }
    filters
}

/// Entity inspector (when a node is selected) or Top Connected Entities list.
#[component]
pub(super) fn GraphInspector(
    model: crate::features::explore::selectors::ArcPtrEq<GraphModel>,
    set_arc: crate::features::explore::selectors::ArcPtrEq<lotus_model::ColumnarResultSet>,
    scope: GraphScope,
    selected_idx: Option<usize>,
    on_select: EventHandler<Option<usize>>,
    on_focus_ego: EventHandler<NodeKey>,
    on_back_to_overview: EventHandler<()>,
    on_filter_table: EventHandler<ColumnFilters>,
    on_pivot: EventHandler<(NodeKind, String)>,
) -> Element {
    let locale = crate::hooks::use_locale::use_locale();
    let selected_node = selected_idx.and_then(|idx| model.0.nodes.get(idx).map(|n| (idx, n)));

    let primary_note = if let Some((_, node)) = selected_node {
        format!(
            "{}: {} ({})",
            entity_kind_label(locale, node.key.kind),
            node.label,
            node.qid_text
        )
    } else {
        format!(
            "{}: {}",
            t(locale, TextKey::TopConnectedEntities),
            format_count(locale, model.0.top_hubs.len())
        )
    };
    let mut announcement_parts = vec![
        primary_note,
        String::from(projection_label(locale, model.0.effective_projection)),
    ];
    if matches!(scope, GraphScope::Ego { .. })
        && let Some(center) = model.0.nodes.first()
    {
        announcement_parts.push(format!(
            "{} {}",
            t(locale, TextKey::GraphEgoBadgePrefix),
            center.label
        ));
    }
    if model.0.capped {
        announcement_parts.push(format!(
            "{} {} / {}",
            t(locale, TextKey::GraphCappedNoticePrefix),
            format_count(locale, model.0.nodes.len()),
            format_count(locale, model.0.total_distinct_nodes)
        ));
    }
    let live_announcement = announcement_parts.join(" · ");

    rsx! {
        aside {
            role: "region",
            aria_label: "{t(locale, TextKey::NetworkInspectorRegionAria)}",
            class: "flex min-w-0 flex-col gap-3 rounded-xl border border-panel-border bg-panel p-4 shadow-xs lotus-graph-inspector",
            p {
                role: "status",
                aria_live: "polite",
                class: "sr-only",
                "{live_announcement}"
            }

            if let Some((idx, node)) = selected_node {
                SelectedNodeView {
                    model: model.clone(),
                    set_arc,
                    scope,
                    node_idx: idx,
                    node: node.clone(),
                    locale,
                    on_clear: move |()| on_select.call(None),
                    on_select_neighbor: move |n_idx| on_select.call(Some(n_idx)),
                    on_focus_ego,
                    on_back_to_overview,
                    on_filter_table,
                    on_pivot,
                }
            } else {
                TopHubsList {
                    model: model.clone(),
                    locale,
                    on_pick: move |idx| on_select.call(Some(idx)),
                }
            }
        }
    }
}
