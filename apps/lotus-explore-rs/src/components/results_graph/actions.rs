// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Interaction helpers for selection, ego focusing, projection switches, and pivot searches.

use super::bridge;
use super::history::PivotHistory;
use crate::features::explore::interactions::ExploreInteractions;
use crate::state::form_context::FormCriteriaContext;
use dioxus::prelude::*;
use lotus_explore_core::graph::{
    DEFAULT_EGO_MAX_NEIGHBORS, GraphModel, GraphProjection, GraphScope, NodeKey,
};

#[derive(Clone, Copy)]
pub(super) struct SearchRunnerSignals {
    pub form: FormCriteriaContext,
    pub pivot_history: Signal<PivotHistory>,
    pub last_selected_key: Signal<Option<NodeKey>>,
    pub scope: Signal<GraphScope>,
}

pub(super) fn resolve_selected_index(
    model: &GraphModel,
    selected_key: Option<NodeKey>,
) -> Option<usize> {
    selected_key.and_then(|key| model.index_of(key))
}

pub(super) fn run_search_criteria(
    new_criteria: lotus_model::SearchCriteria,
    push_history: bool,
    interactions: ExploreInteractions,
    mut runner: SearchRunnerSignals,
) {
    if push_history {
        let prev = runner.form.criteria.peek().clone();
        runner.pivot_history.write().push(prev);
    }
    runner.last_selected_key.set(None);
    runner.scope.set(GraphScope::default());
    let mut criteria_sig = runner.form.criteria;
    *criteria_sig.write() = new_criteria;
    interactions.search();
}

pub(super) fn select_node_from_ui(
    idx: Option<usize>,
    graph_model: Memo<crate::features::explore::selectors::ArcPtrEq<GraphModel>>,
    mut last_selected_key: Signal<Option<NodeKey>>,
) {
    let key = idx.and_then(|i| graph_model.peek().0.nodes.get(i).map(|n| n.key));
    last_selected_key.set(key);
    bridge::push_select_node(idx);
}

pub(super) fn apply_projection_change(
    next: GraphProjection,
    mut projection: Signal<GraphProjection>,
    mut scope: Signal<GraphScope>,
) {
    let current_scope = *scope.peek();
    if let GraphScope::Ego { center, .. } = current_scope
        && next != GraphProjection::Auto
        && !next.includes_kind(center.kind)
    {
        scope.set(GraphScope::default());
    }
    projection.set(next);
}

pub(super) fn focus_ego_scope(
    key: NodeKey,
    mut last_selected_key: Signal<Option<NodeKey>>,
    mut scope: Signal<GraphScope>,
) {
    last_selected_key.set(Some(key));
    scope.set(GraphScope::Ego {
        center: key,
        max_neighbors: DEFAULT_EGO_MAX_NEIGHBORS,
    });
}
