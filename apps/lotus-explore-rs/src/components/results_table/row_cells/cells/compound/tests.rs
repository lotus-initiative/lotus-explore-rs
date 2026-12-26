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

#[test]
fn rdfa_name_links_carry_literal_content_and_empty_entities_omit_assertions() {
    use super::super::reference::reference_cell;
    use super::super::taxon::taxon_cell;
    use crate::components::results_table::row_cells::row_text::row_text;

    let populated = CompoundEntry {
        compound_qid: "Q1".into(),
        name: "Quercetin".into(),
        taxon_qid: "Q158572".into(),
        taxon_name: "Gentiana lutea".into(),
        reference_qid: "Q20001".into(),
        ref_title: Some("Paper Title".into()),
        ..CompoundEntry::default()
    };
    let html = rendered(populated.clone());
    assert!(
        html.contains(r#"property="name""#) && html.contains(r#"content="Quercetin""#),
        "compound name link must emit literal content under RDFa 1.1: {html}"
    );

    #[component]
    fn EntityCells(entry: CompoundEntry, taxon_qid: String, ref_qid: String) -> Element {
        let prepared = PreparedRow::from_entry(&entry);
        let text = row_text(Locale::En);
        rsx! {
            table {
                tbody {
                    tr {
                        {taxon_cell(Locale::En, &entry, &taxon_qid)}
                        {reference_cell(Locale::En, text, &entry, &prepared, &ref_qid)}
                    }
                }
            }
        }
    }

    let render_entities = |entry: CompoundEntry, taxon_qid: &str, ref_qid: &str| {
        let mut dom = VirtualDom::new_with_props(
            EntityCells,
            EntityCellsProps {
                entry,
                taxon_qid: taxon_qid.into(),
                ref_qid: ref_qid.into(),
            },
        );
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    };

    let full_html = render_entities(populated, "Q158572", "Q20001");
    assert!(
        full_html.contains(r#"property="name scientificName""#)
            && full_html.contains(r#"content="Gentiana lutea""#),
        "taxon link must emit literal scientificName content: {full_html}"
    );
    assert!(
        full_html.contains(r#"property="name""#) && full_html.contains(r#"content="Paper Title""#),
        "reference link must emit literal title content: {full_html}"
    );

    let untitled = CompoundEntry {
        ref_title: None,
        reference_qid: "Q20002".into(),
        ..CompoundEntry::default()
    };
    let untitled_html = render_entities(untitled, "", "Q20002");
    assert!(
        untitled_html.contains(r#"content="Q20002""#),
        "untitled reference link must emit QID literal content: {untitled_html}"
    );

    let empty_html = render_entities(CompoundEntry::default(), "", "");
    assert!(
        !empty_html.contains("wdt:P703") && !empty_html.contains(r#"typeof="Taxon""#),
        "empty taxon cell must not assert phantom Taxon occurrence: {empty_html}"
    );
    assert!(
        !empty_html.contains("wdt:P248") && !empty_html.contains(r#"typeof="ScholarlyArticle""#),
        "empty reference cell must not assert phantom ScholarlyArticle: {empty_html}"
    );
}

#[test]
fn reference_cell_percent_encodes_sici_doi_in_rdfa_resource_and_href() {
    use super::super::reference::reference_cell;
    use crate::components::results_table::row_cells::row_text::row_text;

    let raw_doi = "10.1002/(SICI)1521-3773(19991102)38:21<3194::AID-ANIE3194>3.0.CO;2-2";
    let encoded_url =
        "https://doi.org/10.1002/(SICI)1521-3773(19991102)38:21%3C3194::AID-ANIE3194%3E3.0.CO;2-2";

    #[component]
    fn RefCell(entry: CompoundEntry, ref_qid: String) -> Element {
        let prepared = PreparedRow::from_entry(&entry);
        let text = row_text(Locale::En);
        rsx! {
            table {
                tbody {
                    tr { {reference_cell(Locale::En, text, &entry, &prepared, &ref_qid)} }
                }
            }
        }
    }

    let entry = CompoundEntry {
        reference_qid: "Q20001".into(),
        ref_title: Some("Angew. Chem.".into()),
        ref_doi: Some(raw_doi.into()),
        ..CompoundEntry::default()
    };
    let mut dom = VirtualDom::new_with_props(
        RefCell,
        RefCellProps {
            entry,
            ref_qid: "Q20001".into(),
        },
    );
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    assert!(
        html.contains(&format!(r#"resource="{encoded_url}""#)),
        "RDFa resource must percent-encode SICI DOI: {html}"
    );
    assert!(
        html.contains(&format!(r#"href="{encoded_url}""#)),
        "link href must percent-encode SICI DOI: {html}"
    );
}

#[test]
fn inchikey_rdfa_property_stays_on_compound_subject_not_search_link() {
    let ik = "BSYNRYMUTXBXSQ-UHFFFAOYSA-N";
    let entry = CompoundEntry {
        compound_qid: "Q18216".into(),
        name: "aspirin".into(),
        inchikey: Some(ik.into()),
        ..CompoundEntry::default()
    };
    let html = rendered(entry);
    assert!(
        html.contains(&format!(
            r#"<span property="inChIKey wdt:P235" content="{ik}""#
        )),
        "InChIKey RDFa assertion must sit on a span without href/resource: {html}"
    );
    assert!(
        !html.contains(r#"resource="https://www.wikidata.org/wiki/Special:Search"#),
        "Special:Search link must not hijack the RDFa subject: {html}"
    );
}
