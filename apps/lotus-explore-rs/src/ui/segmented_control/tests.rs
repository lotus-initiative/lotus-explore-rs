// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Rendering and class-invariant tests for [`SegmentedControl`](super::SegmentedControl).

use super::{SegmentedControl, SegmentedControlItem};
use dioxus::prelude::*;

fn render_segmented(selected: &'static str, stretch: bool, wrap: bool) -> String {
    #[derive(Clone, Props, PartialEq)]
    struct SubjectProps {
        selected: &'static str,
        stretch: bool,
        wrap: bool,
    }

    #[component]
    fn Subject(props: SubjectProps) -> Element {
        rsx! {
            SegmentedControl {
                aria_label: "Mode",
                selected_value: props.selected,
                items: vec![
                    SegmentedControlItem {
                        label: "Éditeur de structure",
                        value: "editor",
                    },
                    SegmentedControlItem {
                        label: "Search",
                        value: "search",
                    },
                ],
                stretch: props.stretch,
                wrap: props.wrap,
                on_select: move |_v: String| {},
            }
        }
    }

    let mut dom = VirtualDom::new_with_props(
        Subject,
        SubjectProps {
            selected,
            stretch,
            wrap,
        },
    );
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

fn button_open_tags(html: &str) -> Vec<&str> {
    html.split("<button")
        .skip(1)
        .filter_map(|tail| tail.split('>').next())
        .collect()
}

#[test]
fn rendered_nowrap_buttons_never_shrink_below_labels_and_meet_touch_targets() {
    for (selected, stretch) in [
        ("editor", false),
        ("search", false),
        ("editor", true),
        ("search", true),
    ] {
        let html = render_segmented(selected, stretch, true);
        let buttons = button_open_tags(&html);
        assert_eq!(buttons.len(), 2, "expected 2 buttons in:\n{html}");
        for attrs in buttons {
            assert!(
                attrs.contains("whitespace-nowrap"),
                "button must preserve nowrap label: {attrs}"
            );
            assert!(
                !attrs.contains("min-w-0"),
                "`min-w-0` would squeeze nowrap labels: {attrs}"
            );
            assert!(
                attrs.contains("min-h-[44px]") && attrs.contains("min-w-[44px]"),
                "button must meet 44x44 touch target minimum: {attrs}"
            );
            if stretch {
                assert!(
                    attrs.contains("flex-1") && attrs.contains("min-w-max"),
                    "stretched button needs flex-1 and min-w-max: {attrs}"
                );
            } else {
                assert!(
                    attrs.contains("flex-none"),
                    "non-stretched button must use flex-none: {attrs}"
                );
            }
        }
    }
}

#[test]
fn non_wrapping_group_uses_flex_nowrap() {
    let html = render_segmented("editor", false, false);
    assert!(
        html.contains("flex-nowrap"),
        "expected wrap:false group to emit flex-nowrap in:\n{html}"
    );
    assert!(
        !html.contains("flex-wrap"),
        "wrap:false group must not emit flex-wrap in:\n{html}"
    );
}
