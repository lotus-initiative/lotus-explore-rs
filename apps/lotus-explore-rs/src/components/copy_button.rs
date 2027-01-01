// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Reusable "copy to clipboard" button.

use crate::components::ui::button::Button;
use crate::components::ui::icon::{Icon, IconShape};
use crate::i18n::{Locale, TextKey, t};
use dioxus::prelude::*;
use std::sync::Arc;

#[component]
pub fn CopyButton(
    text: Arc<str>,
    #[props(default = "")] label: &'static str,
    #[props(default = "")] title: &'static str,
    #[props(default = "")] class: &'static str,
    #[props(default = Locale::En)] locale: Locale,
) -> Element {
    let mut copied = use_signal(|| false);
    let mut copy_gen = use_signal(|| 0u64);
    let label_attr = if label.is_empty() {
        t(locale, TextKey::Copy)
    } else {
        label
    };
    let title_attr = if title.is_empty() {
        t(locale, TextKey::CopyToClipboard)
    } else {
        title
    };
    let redundant_title = title_attr.trim().eq_ignore_ascii_case(label_attr.trim());

    rsx! {
        Button {
            r#type: "button",
            title: (!redundant_title).then(|| title_attr.to_string()),
            aria_label: (!redundant_title).then(|| title_attr.to_string()),
            class: "inline-flex items-center justify-center font-sans select-none transition-transform duration-150 ease-[cubic-bezier(.4,0,.2,1)] focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2 rounded-lg border border-border bg-surface text-text font-medium shadow-xs hover:bg-bg active:bg-bg min-h-[44px] min-w-[44px] gap-2 px-4 py-2 text-ui active:scale-[0.98] {class}",
            onclick: move |_| {
                copy_to_clipboard(text.as_ref());
                let next_gen = copy_gen.peek().wrapping_add(1);
                copy_gen.set(next_gen);
                *copied.write() = true;
                spawn(async move {
                    lotus_search::reqwest_client::sleep_wall_clock(
                        std::time::Duration::from_millis(1200),
                    )
                    .await;
                    if *copy_gen.peek() == next_gen {
                        *copied.write() = false;
                    }
                });
            },
            if *copied.read() {
                span { class: "inline-flex items-center gap-2 text-success", "aria-hidden": "true",
                    Icon { shape: IconShape::Check }
                    "{t(locale, TextKey::Copied)}"
                }
            } else {
                span { "{label_attr}" }
            }
            span {
                class: "sr-only",
                "aria-live": "polite",
                if *copied.read() { "{t(locale, TextKey::Copied)}" }
            }
        }
    }
}

#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::missing_const_for_fn,
        reason = "wasm32 arm writes to browser clipboard"
    )
)]
pub fn copy_to_clipboard(text: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;

        fn exec_command_copy(document: &web_sys::Document, text: &str) {
            let area = document
                .create_element("textarea")
                .ok()
                .and_then(|el| el.dyn_into::<web_sys::HtmlTextAreaElement>().ok());
            if let (Some(ta), Some(body)) = (area, document.body()) {
                ta.set_value(text);
                let _ = ta.set_attribute("readonly", "");
                let _ = ta.set_attribute(
                    "style",
                    "position:fixed;top:0;left:0;opacity:0;pointer-events:none;",
                );
                let _ = body.append_child(&ta);
                ta.select();
                let doc_js = wasm_bindgen::JsValue::from(document.clone());
                if let Ok(exec_cmd) =
                    js_sys::Reflect::get(&doc_js, &wasm_bindgen::JsValue::from_str("execCommand"))
                    && let Some(func) = exec_cmd.dyn_ref::<js_sys::Function>()
                {
                    let _ = func.call1(&doc_js, &wasm_bindgen::JsValue::from_str("copy"));
                }
                let _ = body.remove_child(&ta);
            }
        }

        let Some(window) = web_sys::window() else {
            return;
        };
        let Some(document) = window.document() else {
            return;
        };

        let window_js = wasm_bindgen::JsValue::from(window);
        let nav = js_sys::Reflect::get(&window_js, &wasm_bindgen::JsValue::from_str("navigator"));
        if let Ok(nav) = nav
            && let Ok(clipboard) =
                js_sys::Reflect::get(&nav, &wasm_bindgen::JsValue::from_str("clipboard"))
            && let Ok(write_text) =
                js_sys::Reflect::get(&clipboard, &wasm_bindgen::JsValue::from_str("writeText"))
            && let Some(func) = write_text.dyn_ref::<js_sys::Function>()
            && let Ok(res) = func.call1(&clipboard, &wasm_bindgen::JsValue::from_str(text))
        {
            if let Ok(promise) = res.dyn_into::<js_sys::Promise>() {
                let fallback_text = text.to_owned();
                wasm_bindgen_futures::spawn_local(async move {
                    if wasm_bindgen_futures::JsFuture::from(promise).await.is_err() {
                        exec_command_copy(&document, &fallback_text);
                    }
                });
            }
            return;
        }

        exec_command_copy(&document, text);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = text;
    }
}
