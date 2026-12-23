// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `compound`, in their own file.

use super::*;

fn rendered(entry: CompoundEntry) -> String {
    #[component]
    fn Subject(entry: CompoundEntry) -> Element {
        let prepared = PreparedRow::from_entry(&entry);
        rsx! {
            table {
                tbody {
                    tr { {compound_cell(Locale::En, &entry, &prepared, "", "Q1")} }
                }
            }
        }
    }

    let mut dom = VirtualDom::new_with_props(Subject, SubjectProps { entry });
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

#[test]
fn the_smiles_is_annotated_with_the_property_it_came_from() {
    let canonical = CompoundEntry {
        smiles: Some("CCO".into()),
        ..CompoundEntry::default()
    };
    let isomeric = CompoundEntry {
        smiles_isomeric: true,
        ..canonical.clone()
    };

    let html = rendered(canonical);
    assert!(html.contains(r#"property="smiles wdt:P233""#), "{html}");
    let html = rendered(isomeric);
    assert!(html.contains(r#"property="smiles wdt:P2017""#), "{html}");
}
