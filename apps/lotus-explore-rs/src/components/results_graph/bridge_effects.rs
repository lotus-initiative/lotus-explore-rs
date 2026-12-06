// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! WebGL2 bridge lifecycle effects and PNG export handling for the graph workspace.

use super::PngNotice;
use super::actions::resolve_selected_index;
use super::bridge::{self, CANVAS_ID, GraphEvent, LABELS_ID};
use crate::app_state::AppState;
use crate::features::explore::selectors::ExploreUiState;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::notice::NoticeTone;
use dioxus::prelude::*;
use lotus_explore_core::graph::{GraphModel, NodeKey};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) struct GraphBridgeEffects {
    pub app_state: Signal<AppState>,
    pub ui_state: Memo<ExploreUiState>,
    pub graph_model: Memo<Arc<GraphModel>>,
    pub is_3d: Signal<bool>,
    pub paused: Signal<bool>,
    pub script_ready: Signal<bool>,
    pub gl_ready: Signal<bool>,
    pub mounted: Signal<bool>,
    pub webgl_unavailable: Signal<bool>,
    pub context_lost: Signal<bool>,
    pub png_notice: Signal<Option<PngNotice>>,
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
        png_notice,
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
                        let key = idx.and_then(|i| graph_model.peek().nodes.get(i).map(|n| n.key));
                        last_selected_key.set(key);
                    }
                    GraphEvent::Hover(_) | GraphEvent::Settled => {}
                    GraphEvent::ContextLost => context_lost.set(true),
                    GraphEvent::ContextRestored => context_lost.set(false),
                    GraphEvent::PngData(data_url) => {
                        handle_png_data(&data_url, png_notice);
                    }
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
        let model = graph_model.read();
        let has_data = model.empty_reason.is_none() && !model.nodes.is_empty();
        if has_data && !*had_rendered_graph.peek() {
            had_rendered_graph.set(true);
        }
        let show_canvas = has_data || (ui_state.read().is_loading() && *had_rendered_graph.read());
        let can_mount = show_canvas && *script_ready.read();
        if can_mount {
            if !*mounted.peek() {
                bridge::mount_graph(CANVAS_ID, LABELS_ID, cfg!(not(target_arch = "wasm32")));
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
        let model = graph_model.read();
        let has_data = model.empty_reason.is_none() && !model.nodes.is_empty();
        if !*gl_ready.read() || !has_data {
            return;
        }
        let payload = model.to_payload();
        bridge::push_graph_payload(&payload);
        let next_sel = resolve_selected_index(&model, *last_selected_key.peek());
        bridge::push_select_node(next_sel);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn handle_png_data(data_url: &str, mut png_notice: Signal<Option<PngNotice>>) {
    match crate::download::save_png_data_url(data_url, "lotus-network.png") {
        Ok(path) => png_notice.set(Some(PngNotice {
            tone: NoticeTone::Neutral,
            message: path.display().to_string(),
        })),
        Err(err) => {
            log::warn!("event=graph_png_export state=error reason={err}");
            png_notice.set(Some(PngNotice {
                tone: NoticeTone::Warning,
                message: err.to_string(),
            }));
        }
    }
}

#[cfg(target_arch = "wasm32")]
const fn handle_png_data(_data_url: &str, _png_notice: Signal<Option<PngNotice>>) {}
