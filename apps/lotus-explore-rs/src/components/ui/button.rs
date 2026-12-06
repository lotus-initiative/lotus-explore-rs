// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Shared Button component using inline Tailwind classes.

use dioxus::prelude::*;

/// Props for the Button component.
#[derive(Props, Clone, PartialEq)]
pub struct ButtonProps {
    #[props(default)]
    pub label: Option<String>,
    #[props(default = "button")]
    pub r#type: &'static str,
    #[props(default)]
    pub disabled: bool,
    #[props(default)]
    pub loading: bool,
    #[props(default)]
    pub title: Option<String>,
    #[props(default)]
    pub aria_label: Option<String>,
    #[props(default)]
    pub aria_controls: Option<String>,
    #[props(default)]
    pub aria_expanded: Option<String>,
    #[props(default)]
    pub aria_pressed: Option<String>,
    #[props(into, default)]
    pub class: Option<String>,
    #[props(default)]
    pub onclick: Option<EventHandler<MouseEvent>>,
    #[props(default)]
    pub children: Element,
}

/// The pointer class.
/// Part of the component contract, not a styling choice: `class` replaces
/// `default_class` wholesale, so callers passing their own class would
/// otherwise lose the pointer.
const POINTER: &str = "cursor-pointer";

/// Append `cursor-pointer` (when enabled) or `cursor-not-allowed` (when
/// disabled/loading) unless overridden cleanly.
fn with_cursor(class: &str, disabled: bool) -> String {
    let cursor = if disabled {
        "cursor-not-allowed"
    } else {
        POINTER
    };
    if disabled {
        let filtered: Vec<&str> = class
            .split_whitespace()
            .filter(|token| *token != POINTER)
            .collect();
        let base = filtered.join(" ");
        if filtered.contains(&cursor) {
            base
        } else if base.is_empty() {
            cursor.to_owned()
        } else {
            format!("{base} {cursor}")
        }
    } else if class.split_whitespace().any(|token| token == POINTER) {
        class.to_owned()
    } else {
        format!("{class} {POINTER}")
    }
}

#[component]
pub fn Button(props: ButtonProps) -> Element {
    let is_disabled = props.disabled || props.loading;
    let default_class = "inline-flex items-center justify-center font-sans select-none transition-transform duration-150 ease-[cubic-bezier(.4,0,.2,1)] focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2 rounded-xl bg-accent text-bg font-semibold shadow-xs hover:bg-accent-2 active:bg-accent-2 min-h-[44px] min-w-[44px] gap-2 px-3.5 py-2 text-ui active:scale-[0.98]";
    let class = with_cursor(props.class.as_deref().unwrap_or(default_class), is_disabled);
    // Only the attributes that were given. An empty `aria-label=""` is not the
    // absence of a label: it overrides the visible text as the accessible name,
    // so a button with a label on it and an empty `aria-label` on it is announced
    // as nothing. Every one of these was `unwrap_or_default()` before, which
    // rendered all five on every button in the app.
    let optional: Vec<dioxus_core::Attribute> = [
        ("title", props.title.clone()),
        ("aria-label", props.aria_label.clone()),
        ("aria-controls", props.aria_controls.clone()),
        ("aria-expanded", props.aria_expanded.clone()),
        ("aria-pressed", props.aria_pressed.clone()),
    ]
    .into_iter()
    .filter_map(|(name, value)| {
        let value = value.filter(|value| !value.trim().is_empty())?;
        Some(Attribute::new(name, value, None, true))
    })
    .collect::<Vec<dioxus_core::Attribute>>();

    rsx! {
        button {
            r#type: props.r#type,
            disabled: is_disabled,
            class: class,
            onclick: move |evt| {
                if !is_disabled
                    && let Some(handler) = props.onclick.as_ref() {
                        handler.call(evt);
                    }
            },
            // Last among the attributes: a spread ends the attribute list as far
            // as the macro is concerned, so anything after it is read as a child.
            ..optional,
            if props.loading {
                span {
                    class: "inline-block size-3.5 rounded-full border-2 border-current border-t-transparent animate-spin",
                    "aria-hidden": "true",
                }
            }
            if let Some(ref text) = props.label {
                span { "{text}" }
            }
            {props.children}
        }
    }
}

#[cfg(test)]
#[path = "button/tests.rs"]
mod tests;
