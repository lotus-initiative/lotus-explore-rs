// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Component rendering tests for the curation-page sections.

use super::{
    AddRowCard, QueueRowsCard, QuickStatementsCard, ShareBar, StatusNotice, TsvImportCard,
};
use crate::hooks::use_add_row_form::use_add_row_form;
use crate::i18n::{
    Locale, button_add_row, button_append_tsv_rows, button_generate_quickstatements,
    button_generating, button_load_example_rows, button_second_pass,
};
use dioxus::prelude::*;
use lotus_curation::{CurationInputRow, QuickStatementsBundle};
use std::sync::Arc;

#[test]
fn share_bar_and_status_notice_render_share_input_and_status_region() {
    #[component]
    fn Subject() -> Element {
        rsx! {
            ShareBar {
                locale: Locale::En,
                share: Arc::<str>::from("/curation?smiles=CCO"),
            }
            StatusNotice {
                locale: Locale::En,
                message: Arc::<str>::from("Ready to generate."),
            }
        }
    }

    let mut dom = VirtualDom::new(Subject);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(
        html.contains(r#"id="curation-share-url-field""#) && html.contains("/curation?smiles=CCO"),
        "expected share input with curation path:\n{html}"
    );
    assert!(
        html.contains(r#"role="status""#) && html.contains("Ready to generate."),
        "expected live status notice message:\n{html}"
    );
}

#[test]
fn add_row_and_tsv_import_cards_render_form_controls_and_button_states() {
    #[component]
    fn Subject() -> Element {
        let form = use_add_row_form();
        let tsv_input = use_signal(String::new);
        rsx! {
            AddRowCard {
                locale: Locale::En,
                form,
                processing: false,
                on_add_row: move |()| {},
                on_load_examples: move |()| {},
            }
            TsvImportCard {
                locale: Locale::En,
                tsv_input,
                processing: true,
                has_tsv_input: false,
                on_parse_tsv: move |()| {},
                on_import_uploaded_tsv: move |_s: String| {},
                on_import_error: move |_e: String| {},
            }
        }
    }

    let mut dom = VirtualDom::new(Subject);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(
        html.contains(r#"id="lotus-curation-add-row-form""#)
            && html.contains(r#"id="lotus-curation-tsv-form""#),
        "expected both curation forms to render:\n{html}"
    );
    assert!(
        html.contains(button_add_row(Locale::En))
            && html.contains(button_load_example_rows(Locale::En)),
        "expected add-row action buttons:\n{html}"
    );
    assert!(
        html.contains(button_append_tsv_rows(Locale::En)),
        "expected TSV append control:\n{html}"
    );
}

#[test]
fn queue_rows_card_renders_queued_rows_and_processing_label() {
    #[component]
    fn Subject() -> Element {
        let rows = use_signal(|| {
            vec![
                CurationInputRow {
                    name: "Ethanol".to_string(),
                    smiles: "CCO".to_string(),
                    taxon: Some("Rosa".to_string()),
                    doi: Some("10.1000/a".to_string()),
                    status: None,
                },
                CurationInputRow {
                    name: "Methanol".to_string(),
                    smiles: "CO".to_string(),
                    taxon: None,
                    doi: None,
                    status: None,
                },
            ]
        });
        rsx! {
            QueueRowsCard {
                locale: Locale::En,
                rows,
                processing: false,
                on_process: move |()| {},
            }
            QueueRowsCard {
                locale: Locale::En,
                rows,
                processing: true,
                on_process: move |()| {},
            }
        }
    }

    let mut dom = VirtualDom::new(Subject);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(
        html.contains("Ethanol") && html.contains("CCO") && html.contains("Methanol"),
        "expected queued row fields in table:\n{html}"
    );
    assert!(
        html.contains(button_generate_quickstatements(Locale::En))
            && html.contains(button_generating(Locale::En)),
        "expected idle and processing labels on generate button:\n{html}"
    );
}

#[test]
fn quickstatements_card_hides_when_empty_and_renders_batches_with_second_pass() {
    #[component]
    fn EmptySubject() -> Element {
        let quickstatements = use_signal(QuickStatementsBundle::default);
        rsx! {
            QuickStatementsCard {
                locale: Locale::En,
                quickstatements,
                awaiting_second_pass: false,
                processing: false,
                on_second_pass: move |()| {},
            }
        }
    }

    let mut empty_dom = VirtualDom::new(EmptySubject);
    empty_dom.rebuild_in_place();
    let empty_html = dioxus_ssr::render(&empty_dom);
    assert!(
        !empty_html.contains("<textarea") && !empty_html.contains("quickstatements.toolforge.org"),
        "empty QuickStatements bundle should render nothing:\n{empty_html}"
    );

    #[component]
    fn PopulatedSubject() -> Element {
        let quickstatements = use_signal(|| QuickStatementsBundle {
            dependencies: Arc::<str>::from("CREATE\nLAST|Len|\"Taxon A\""),
            main: Arc::<str>::from("CREATE\nLAST|P233|\"CCO\""),
        });
        rsx! {
            QuickStatementsCard {
                locale: Locale::En,
                quickstatements,
                awaiting_second_pass: true,
                processing: false,
                on_second_pass: move |()| {},
            }
        }
    }

    let mut pop_dom = VirtualDom::new(PopulatedSubject);
    pop_dom.rebuild_in_place();
    let html = dioxus_ssr::render(&pop_dom);
    assert!(
        html.contains("https://quickstatements.toolforge.org/#/v1=")
            && html.contains("LAST|Len|&#34;Taxon A&#34;")
            && html.contains(&button_second_pass(Locale::En).replace('\'', "&#39;")),
        "expected QuickStatements prerequisites batch, QuickStatements link, and second-pass button:\n{html}"
    );

    #[component]
    fn MainOnlySubject() -> Element {
        let quickstatements = use_signal(|| QuickStatementsBundle {
            dependencies: Arc::<str>::from(""),
            main: Arc::<str>::from("CREATE\nLAST|P233|\"CCO\""),
        });
        rsx! {
            QuickStatementsCard {
                locale: Locale::En,
                quickstatements,
                awaiting_second_pass: false,
                processing: false,
                on_second_pass: move |()| {},
            }
        }
    }

    let mut main_dom = VirtualDom::new(MainOnlySubject);
    main_dom.rebuild_in_place();
    let main_html = dioxus_ssr::render(&main_dom);
    assert!(
        main_html.contains("https://quickstatements.toolforge.org/#/v1=")
            && main_html.contains("LAST|P233|&#34;CCO&#34;"),
        "expected QuickStatements main batch and QuickStatements link:\n{main_html}"
    );
}

#[test]
fn processing_disables_add_row_and_remove_buttons_and_share_bar_avoids_status_role() {
    use crate::i18n::button_remove;

    #[component]
    fn Subject() -> Element {
        let form = use_add_row_form();
        let rows = use_signal(|| {
            vec![CurationInputRow {
                name: "Caffeinum".to_string(),
                smiles: "CN1C=NC2=C1C(=O)N(C(=O)N2C)C".to_string(),
                taxon: None,
                doi: None,
                status: None,
            }]
        });
        rsx! {
            ShareBar {
                locale: Locale::En,
                share: Arc::<str>::from("/curation?smiles=C"),
            }
            AddRowCard {
                locale: Locale::En,
                form,
                processing: true,
                on_add_row: move |()| {},
                on_load_examples: move |()| {},
            }
            QueueRowsCard {
                locale: Locale::En,
                rows,
                processing: true,
                on_process: move |()| {},
            }
        }
    }

    let mut dom = VirtualDom::new(Subject);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(
        !html.contains(r#"role="status""#),
        "ShareBar interactive region must not carry role=\"status\":\n{html}"
    );
    let expected_remove_aria = format!("{} Caffeinum", button_remove(Locale::En));
    assert!(
        html.contains(&format!(r#"aria-label="{expected_remove_aria}""#)),
        "Remove button must include row name in aria-label:\n{html}"
    );
    assert!(
        html.matches("disabled=\"true\"").count() >= 4 || html.matches("disabled").count() >= 4,
        "all curation mutation buttons (Add row, Load examples, Generate, Remove) must be disabled while processing:\n{html}"
    );
}
