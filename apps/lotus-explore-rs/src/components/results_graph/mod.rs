// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Interactive WebGL2 network graph workspace (`/network`).
//!
//! Reads directly from `AppRoot`'s shared `ExploreState`, `ColumnFilters`, and
//! `SearchCriteria` with zero extra SPARQL calls on mount, inspection, search,
//! or 1-hop ego focusing.

use crate::app::routes::Route;
use crate::components::layout::notices::{ErrorNotice, LookupNotice, ShareNotice};
use crate::components::loading::LoadingState;
use crate::features::explore::interactions::use_explore_interactions;
use crate::features::explore::selectors::{
    ExploreUiState, use_result_arc_selector, use_result_selector,
};
use crate::features::explore::url_state::{
    build_network_shareable_url, network_query_params, read_url_query_params,
};
use crate::i18n::{TextKey, t};
use crate::state::form_context::use_form_criteria_context;
use crate::state::{use_app_state_context, use_results_context};
use crate::ui::content_phase::ContentPhase;
use dioxus::prelude::*;
use lotus_explore_core::explore::url_codec::{GraphViewParams, parse_graph_view_from_params};
use lotus_explore_core::filters::ColumnFilters;
use lotus_explore_core::graph::{GraphScope, NodeKind, build_graph, pivot_criteria_for_node};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

mod actions;
mod bridge;
mod bridge_effects;
mod canvas_stage;
mod empty_notice;
mod empty_starter;
mod history;
mod inspector;
mod presentation;
mod toolbar;

use actions::{
    SearchRunnerSignals, apply_projection_change, focus_ego_scope, resolve_selected_index,
    run_search_criteria, select_node_from_ui,
};
use bridge_effects::{GraphBridgeEffects, setup_graph_effects};
use canvas_stage::GraphCanvasStage;
use empty_notice::GraphEmptyReasonNotice;
use empty_starter::NetworkEmptyStarter;
use history::PivotHistory;
use inspector::GraphInspector;
use toolbar::{GraphToolbar, NODE_FINDER_INPUT_ID};

fn initial_graph_view_params() -> GraphViewParams {
    let params = Route::current_query_params().unwrap_or_else(read_url_query_params);
    parse_graph_view_from_params(&params)
}

/// Full interactive network workspace mounted inside [`crate::pages::network_page::NetworkPage`].
#[component]
pub fn ResultsGraphWorkspace(#[props(default)] initial_view: Option<GraphViewParams>) -> Element {
    let locale = crate::hooks::use_locale::use_locale();
    let app_state = use_app_state_context().state;
    let dark_mode = app_state.read().dark_mode;
    let explore = use_results_context().explore;
    let form = use_form_criteria_context();
    let interactions = use_explore_interactions();

    let initial = use_hook(move || initial_view.unwrap_or_else(initial_graph_view_params));
    let last_synced_url = use_hook(|| Rc::new(RefCell::new(None::<String>)));

    let script_ready = use_signal(|| false);
    let gl_ready = use_signal(|| false);
    let mounted = use_signal(|| false);
    let webgl_unavailable = use_signal(|| false);
    let context_lost = use_signal(|| false);
    let png_notice = use_signal(|| Option::<String>::None);
    let projection = use_signal(move || initial.projection);
    let mut scope = use_signal(move || initial.scope);
    let mut is_3d = use_signal(move || initial.is_3d);
    let mut paused = use_signal(move || initial.paused);
    let last_selected_key = use_signal(move || initial.effective_selected());
    let had_rendered_graph = use_signal(|| false);
    let mut pivot_history = use_signal(PivotHistory::new);

    let ui_state = use_memo(move || ExploreUiState::from_explore(explore, form.is_dirty()));
    let set_arc = use_result_arc_selector(explore, |r| r.set.clone());
    let filters = use_result_selector(explore, |r| r.filters.clone());

    let filtered_rows = use_memo(move || {
        let set_guard = set_arc.read();
        let set = &set_guard.0;
        let active_filters = filters.read();
        let rows = if active_filters.is_active() {
            set.plan_filter(&active_filters.to_spec())
                .surviving_rows(set)
        } else {
            (0..set.row_count())
                .filter_map(|idx| u32::try_from(idx).ok())
                .collect()
        };
        Arc::new(rows)
    });

    let graph_model = use_memo(move || {
        let set_guard = set_arc.read();
        let rows = filtered_rows.read();
        let model = build_graph(&set_guard.0, &rows, *projection.read(), *scope.read());
        Arc::new(model)
    });

    let current_view_params = use_memo(move || {
        let model = graph_model.read();
        let has_data = model.empty_reason.is_none() && !model.nodes.is_empty();
        let selected_key = *last_selected_key.read();
        let selected = if has_data {
            selected_key.filter(|&key| model.index_of(key).is_some())
        } else {
            selected_key
        };
        GraphViewParams {
            projection: *projection.read(),
            scope: *scope.read(),
            is_3d: *is_3d.read(),
            paused: *paused.read(),
            selected,
        }
    });

    let shareable_url = use_memo(move || {
        build_network_shareable_url(&form.criteria.read(), &current_view_params.read())
            .map(Arc::<str>::from)
    });

    use_effect(move || {
        let snap = *ui_state.read();
        if !(snap.searched_once || snap.is_loading() || snap.has_entries) {
            return;
        }
        let criteria_guard = form.criteria.read();
        let view = *current_view_params.read();
        let params = network_query_params(&criteria_guard, &view, true);
        if let Ok(mut guard) = last_synced_url.try_borrow_mut() {
            Route::sync_network_query(&params, &mut guard);
        }
    });

    let ui_snap = *ui_state.read();
    let phase = ui_snap.phase;
    let current_model = graph_model.read().clone();
    let has_renderable_graph =
        current_model.empty_reason.is_none() && !current_model.nodes.is_empty();
    let resolved_selected_idx = resolve_selected_index(&current_model, *last_selected_key.read());
    let searched_ever = ui_snap.searched_once;
    let is_loading = ui_snap.is_loading();
    let show_canvas = has_renderable_graph || (is_loading && *had_rendered_graph.read());

    setup_graph_effects(&GraphBridgeEffects {
        app_state,
        ui_state,
        graph_model,
        is_3d,
        paused,
        script_ready,
        gl_ready,
        mounted,
        webgl_unavailable,
        context_lost,
        png_notice,
        last_selected_key,
        had_rendered_graph,
    });

    let runner = SearchRunnerSignals {
        form,
        pivot_history,
        last_selected_key,
        scope,
    };
    let run_interactions = interactions.clone();
    let back_interactions = interactions.clone();
    let clear_filters_interactions = interactions.clone();
    let empty_clear_interactions = interactions.clone();
    let pivot_interactions = interactions.clone();
    let filter_table_interactions = interactions;

    rsx! {
        section {
            role: "region",
            aria_label: "{t(locale, TextKey::NetworkWorkspaceRegionAria)}",
            class: "flex w-full flex-col gap-3",
            onkeydown: move |evt| {
                if let Key::Character(ref ch) = evt.key()
                    && ch == "/"
                {
                    bridge::focus_finder_if_not_typing(NODE_FINDER_INPUT_ID);
                }
            },
            ErrorNotice {}
            LookupNotice {}

            if !searched_ever && !is_loading && !ui_snap.has_entries {
                NetworkEmptyStarter {
                    on_run: move |criteria| {
                        run_search_criteria(criteria, false, &run_interactions, runner);
                    },
                }
            } else if is_loading && !show_canvas {
                LoadingState {}
            } else {
                GraphToolbar {
                    criteria: form.criteria.read().clone(),
                    filters: filters.read().clone(),
                    set_arc: set_arc.read().0.clone(),
                    filtered_rows: filtered_rows.read().clone(),
                    effective_projection: current_model.effective_projection,
                    is_3d: *is_3d.read(),
                    paused: *paused.read(),
                    can_go_back: !pivot_history.read().is_empty(),
                    has_graph: has_renderable_graph,
                    on_back: move |()| {
                        let popped = pivot_history.write().pop();
                        if let Some(prev) = popped {
                            run_search_criteria(prev, false, &back_interactions, runner);
                        }
                    },
                    on_clear_filters: move |()| clear_filters_interactions.clear_filters(),
                    on_projection_change: move |next| apply_projection_change(next, projection, scope),
                    on_mode_change: move |next_3d| is_3d.set(next_3d),
                    on_focus_node: move |key| focus_ego_scope(key, last_selected_key, scope),
                    on_zoom: bridge::zoom_graph,
                    on_reset_view: move |()| bridge::reset_graph_view(),
                    on_toggle_pause: move |()| {
                        let next = !*paused.peek();
                        paused.set(next);
                    },
                    on_export_png: move |()| bridge::trigger_export_png(),
                }

                if searched_ever {
                    ShareNotice { shareable_url }
                }

                if matches!(phase, ContentPhase::Stale) {
                    div { class: "rounded-xl border border-panel-border bg-panel-soft px-3 py-2 text-ui text-muted",
                        "{t(locale, TextKey::StaleResults)}"
                    }
                }

                if show_canvas {
                    div { class: "grid grid-cols-1 gap-4 lg:grid-cols-[minmax(0,1fr)_360px]",
                        GraphCanvasStage {
                            model: current_model.clone(),
                            scope: *scope.read(),
                            dark_mode,
                            loading: is_loading,
                            webgl_unavailable: *webgl_unavailable.read(),
                            context_lost: *context_lost.read(),
                            png_notice: png_notice.read().clone(),
                            on_zoom: bridge::zoom_graph,
                            on_reset_view: move |()| bridge::reset_graph_view(),
                            on_clear_selection: move |()| {
                                select_node_from_ui(None, graph_model, last_selected_key);
                            },
                            on_back_to_overview: move |()| scope.set(GraphScope::default()),
                            on_change_max_nodes: move |max_nodes| {
                                scope.set(GraphScope::Overview { max_nodes });
                            },
                            on_projection_change: move |next| {
                                apply_projection_change(next, projection, scope);
                            },
                        }
                        GraphInspector {
                            model: current_model,
                            set_arc: set_arc.read().0.clone(),
                            scope: *scope.read(),
                            selected_idx: resolved_selected_idx,
                            on_select: move |idx| {
                                select_node_from_ui(idx, graph_model, last_selected_key);
                            },
                            on_focus_ego: move |key| {
                                focus_ego_scope(key, last_selected_key, scope);
                            },
                            on_back_to_overview: move |()| scope.set(GraphScope::default()),
                            on_filter_table: move |new_filters: ColumnFilters| {
                                filter_table_interactions.set_filters(new_filters);
                                Route::navigate_to_view("search");
                            },
                            on_pivot: move |(kind, qid): (NodeKind, String)| {
                                let next =
                                    pivot_criteria_for_node(kind, &qid, crate::clock::current_year());
                                run_search_criteria(next, true, &pivot_interactions, runner);
                            },
                        }
                    }
                } else if !ui_snap.has_error() {
                    GraphEmptyReasonNotice {
                        reason: current_model.empty_reason,
                        locale,
                        has_active_filters: filters.read().is_active(),
                        on_back_to_overview: move |()| scope.set(GraphScope::default()),
                        on_clear_filters: move |()| empty_clear_interactions.clear_filters(),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
use bridge::CANVAS_ID;
#[cfg(test)]
mod tests;
