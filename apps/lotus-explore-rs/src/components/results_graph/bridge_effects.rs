// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! WebGL2 bridge lifecycle effects for the graph workspace.

use super::actions::resolve_selected_index;
use super::bridge::{self, CANVAS_ID, GraphEvent, LABELS_ID};
use crate::app_state::AppState;
use crate::features::explore::selectors::{ArcPtrEq, ExploreUiState};
use dioxus::prelude::*;
use lotus_explore_core::graph::{GraphModel, NodeKey};

#[derive(Clone, Copy)]
pub(super) struct GraphBridgeEffects {
    pub app_state: Signal<AppState>,
    pub ui_state: Memo<ExploreUiState>,
    pub graph_model: Memo<ArcPtrEq<GraphModel>>,
    pub is_3d: Signal<bool>,
    pub paused: Signal<bool>,
    pub script_ready: Signal<bool>,
    pub gl_ready: Signal<bool>,
    pub mounted: Signal<bool>,
    pub webgl_unavailable: Signal<bool>,
    pub context_lost: Signal<bool>,
    pub last_selected_key: Signal<Option<NodeKey>>,
    pub had_rendered_graph: Signal<bool>,
}

pub(super) fn setup_graph_effects(ctx: &GraphBridgeEffects) {
    attach_bridge_listener(ctx);
    attach_bridge_mount_and_sync(ctx);
    use_drop(bridge::teardown_bridge);
}

fn attach_bridge_listener(ctx: &GraphBridgeEffects) {
    let GraphBridgeEffects {
        graph_model,
        mut script_ready,
        mut gl_ready,
        mut webgl_unavailable,
        mut context_lost,
        mut last_selected_key,
        ..
    } = *ctx;
    use_effect(move || {
        spawn(async move {
            let mut eval = document::eval(bridge::listener_script());
            while let Ok(message) = eval.recv::<serde_json::Value>().await {
                let Some(event) = bridge::parse_graph_event(&message) else {
                    continue;
                };
                match event {
                    GraphEvent::ScriptLoaded => script_ready.set(true),
                    GraphEvent::Ready => {
                        gl_ready.set(true);
                        webgl_unavailable.set(false);
                        context_lost.set(false);
                    }
                    GraphEvent::Unavailable => {
                        webgl_unavailable.set(true);
                        gl_ready.set(false);
                    }
                    GraphEvent::Select(idx) => {
                        let key =
                            idx.and_then(|i| graph_model.peek().0.nodes.get(i).map(|n| n.key));
                        last_selected_key.set(key);
                    }
                    GraphEvent::Hover(_) | GraphEvent::Settled => {}
                    GraphEvent::ContextLost => context_lost.set(true),
                    GraphEvent::ContextRestored => context_lost.set(false),
                }
            }
        });
    });
}

fn attach_bridge_mount_and_sync(ctx: &GraphBridgeEffects) {
    let GraphBridgeEffects {
        app_state,
        ui_state,
        graph_model,
        is_3d,
        paused,
        script_ready,
        mut gl_ready,
        mut mounted,
        last_selected_key,
        mut had_rendered_graph,
        ..
    } = *ctx;
    use_effect(move || {
        let model_wrap = graph_model.read();
        let model = &model_wrap.0;
        let has_data = model.empty_reason.is_none() && !model.nodes.is_empty();
        if has_data && !*had_rendered_graph.peek() {
            had_rendered_graph.set(true);
        }
        let show_canvas = has_data || (ui_state.read().is_loading() && *had_rendered_graph.read());
        let can_mount = show_canvas && *script_ready.read();
        if can_mount {
            if !*mounted.peek() {
                bridge::mount_graph(CANVAS_ID, LABELS_ID);
                mounted.set(true);
            }
        } else if *mounted.peek() {
            bridge::destroy_graph();
            mounted.set(false);
            gl_ready.set(false);
        }
    });

    use_effect(move || {
        if !*gl_ready.read() {
            return;
        }
        bridge::push_theme(app_state.read().dark_mode);
    });

    use_effect(move || {
        if !*gl_ready.read() {
            return;
        }
        bridge::push_mode(*is_3d.read());
    });

    use_effect(move || {
        if !*gl_ready.read() {
            return;
        }
        bridge::push_loading(ui_state.read().is_loading());
    });

    use_effect(move || {
        if !*gl_ready.read() {
            return;
        }
        bridge::push_paused(*paused.read());
    });

    use_effect(move || {
        let model_wrap = graph_model.read();
        let model = &model_wrap.0;
        let has_data = model.empty_reason.is_none() && !model.nodes.is_empty();
        if !*gl_ready.read() || !has_data {
            return;
        }
        let payload = model.to_payload();
        bridge::push_graph_payload(&payload);
        let next_sel = resolve_selected_index(model, *last_selected_key.peek());
        bridge::push_select_node(next_sel);
    });
}
