// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `numeric`, in their own file.

use super::*;

#[test]
fn formats_mass_to_four_decimals() {
    assert_eq!(format_mass_value(194.0797), "194.0797");
    assert_eq!(format_mass_value(12.0), "12.0000");
}

#[test]
fn non_finite_mass_renders_dash_instead_of_nan_or_inf() {
    use dioxus::prelude::*;

    #[component]
    fn Subject() -> Element {
        rsx! {
            table {
                tbody {
                    tr {
                        {mass_cell(Some(f64::NAN))}
                        {mass_cell(Some(f64::INFINITY))}
                    }
                }
            }
        }
    }

    let mut dom = VirtualDom::new(Subject);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(
        !html.contains("NaN") && !html.contains("inf"),
        "non-finite mass must render fallback dash:\n{html}"
    );
}
