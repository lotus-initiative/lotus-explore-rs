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

#[test]
fn year_cell_scopes_date_published_to_reference_subject() {
    use dioxus::prelude::*;

    #[component]
    fn Subject() -> Element {
        rsx! {
            table {
                tbody {
                    tr {
                        {year_cell(Some(2021), "Q20001")}
                        {year_cell(Some(2022), "")}
                    }
                }
            }
        }
    }

    let mut dom = VirtualDom::new(Subject);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(
        html.contains(r#"about="https://www.wikidata.org/entity/Q20001""#)
            && html.contains(r#"property="datePublished""#),
        "year with reference must attach datePublished to ScholarlyArticle: {html}"
    );
    assert_eq!(
        html.matches(r#"property="datePublished""#).count(),
        1,
        "year without reference must omit datePublished: {html}"
    );
}
