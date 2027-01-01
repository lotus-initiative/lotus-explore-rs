// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Light / dark theme toggle in the page header.

use crate::app::routes::Route;
use crate::components::ui::icon::{Icon, IconShape};
use crate::hooks::use_locale::use_locale;
use crate::i18n::{TextKey, t};
use crate::state::use_app_state_context;
use dioxus::prelude::*;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

#[component]
pub fn DarkModeToggle() -> Element {
    let locale = use_locale();
    let ctx = use_app_state_context();
    let mut app_state = ctx.state;
    let dark_mode = app_state.read().dark_mode;
    let route: Route = use_route();
    let navigator = dioxus::router::navigator();
    let label = if dark_mode {
        t(locale, TextKey::DarkMode)
    } else {
        t(locale, TextKey::LightMode)
    };

    rsx! {
        button {
            class: "theme-toggle inline-flex min-h-[44px] min-w-[44px] cursor-pointer items-center gap-2 rounded-lg border border-border bg-surface px-3 py-2 text-muted shadow-xs hover:border-accent/50 hover:bg-bg hover:text-text focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2",
            r#type: "button",
            role: "switch",
            "aria-label": t(locale, TextKey::DarkModeToggle),
            "aria-checked": dark_mode.to_string(),
            onclick: move |_| {
                let new_dark_mode = !dark_mode;
                app_state.with_mut(|s| s.dark_mode = new_dark_mode);
                let target = route.clone().with_dark_mode(new_dark_mode);
                let _ = navigator.replace(NavigationTarget::Internal(
                    target.navigation_string(),
                ));

                // Persist to localStorage
                #[cfg(target_arch = "wasm32")]
                {
                    if let Some(win) = web_sys::window()
                        && let Ok(storage) = js_sys::Reflect::get(&win, &"localStorage".into())
                        && !storage.is_undefined()
                        && let Ok(func) = js_sys::Reflect::get(&storage, &"setItem".into())
                        && let Some(set_item) = func.dyn_ref::<js_sys::Function>()
                    {
                        let _ = set_item.call2(&storage, &"dark_mode".into(), &(if new_dark_mode { "true" } else { "false" }).into());
                    }
                }
            },
            Icon { shape: if dark_mode { IconShape::Moon } else { IconShape::Sun } }
            span {
                class: "text-ui font-medium min-w-[4.5ch] text-center",
                "{label}"
            }
        }
    }
}
