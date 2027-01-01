// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The interface's line icons: one 24-unit grid, one stroke, one size.
//!
//! Decorative only. An icon is hidden from assistive technology, so the control
//! holding it needs a text label or an `aria-label` of its own.

use dioxus::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconShape {
    ArrowLeft,
    ArrowsHorizontal,
    Check,
    ChevronRight,
    Close,
    Moon,
    Plus,
    SortAscending,
    SortDescending,
    SortNone,
    Sun,
}

impl IconShape {
    /// The SVG path data, drawn in a `0 0 24 24` box.
    const fn path(self) -> &'static str {
        match self {
            Self::ArrowLeft => "M20 12H4M10 6l-6 6 6 6",
            Self::ArrowsHorizontal => "M3 12h18M7 8l-4 4 4 4M17 8l4 4-4 4",
            Self::Check => "M5 12l5 5 9-10",
            Self::ChevronRight => "M9 6l6 6-6 6",
            Self::Close => "M6 6l12 12M18 6L6 18",
            Self::Moon => "M20 14A8.5 8.5 0 1 1 10 4a6.5 6.5 0 0 0 10 10z",
            Self::Plus => "M12 5v14M5 12h14",
            Self::SortAscending => "M12 19V5M6 11l6-6 6 6",
            Self::SortDescending => "M12 5v14M6 13l6 6 6-6",
            Self::SortNone => "M8 10l4-4 4 4M8 14l4 4 4-4",
            Self::Sun => {
                "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M2 12h2M20 12h2\
                 M5 5l1.4 1.4M17.6 17.6L19 19M5 19l1.4-1.4M17.6 6.4L19 5"
            }
        }
    }
}

/// `class` adds to the icon's own classes, for a transition or a colour.
#[component]
pub fn Icon(shape: IconShape, #[props(default)] class: &'static str) -> Element {
    rsx! {
        svg {
            class: "size-4 shrink-0 {class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.5",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            "focusable": "false",
            path { d: shape.path() }
        }
    }
}
