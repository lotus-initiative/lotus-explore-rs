// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Single-row manual entry card for the data curation page.

use super::{FORM_INPUT_CLASS, SECONDARY_BUTTON_CLASS};
use crate::components::ui::{button::Button, section_heading::SectionHeading};
use crate::hooks::use_add_row_form::AddRowForm;
use crate::i18n::{
    Locale, button_add_row, button_load_example_rows, heading_add_one_row,
    placeholder_doi_optional, placeholder_molecule_name, placeholder_taxon_optional,
};
use dioxus::prelude::*;

#[component]
pub fn AddRowCard(
    locale: Locale,
    form: AddRowForm,
    processing: bool,
    on_add_row: EventHandler<()>,
    on_load_examples: EventHandler<()>,
) -> Element {
    let schema = r#"{"type":"object","properties":{"name":{"type":"string","description":"Compound name"},"smiles":{"type":"string","description":"SMILES representation"},"taxon":{"type":"string","description":"Taxon name or identifier"},"doi":{"type":"string","description":"Optional DOI"}},"additionalProperties":true}"#;

    rsx! {
        form {
            id: "lotus-curation-add-row-form",
            // WebMCP declarative registration; see the note in search_panel.rs.
            // Deliberately no `toolautosubmit`: this form changes the curation
            // queue, so the user should press the button.
            "toolname": "add_curation_row",
            "tooldescription": "Add a single curated chemical compound record with a name, SMILES, taxon, and DOI.",
            "data-webmcp-id": "lotus-curation-add-row-form",
            "data-webmcp-type": "form",
            "data-webmcp-name": "LOTUS curation add-row form",
            "data-webmcp-description": "Add a single curated chemical compound record with a name, SMILES, taxon, and DOI.",
            "data-webmcp-schema": "{schema}",
            "data-mcp-id": "lotus-curation-add-row-form",
            "data-mcp-type": "form",
            "data-mcp-name": "LOTUS curation add-row form",
            "data-mcp-description": "Add a single curated chemical compound record with a name, SMILES, taxon, and DOI.",
            "data-mcp-schema": "{schema}",
            onsubmit: move |evt: Event<FormData>| {
                evt.prevent_default();
                if !processing {
                    on_add_row.call(());
                }
            },
            class: "flex flex-col gap-4 rounded-xl border border-border bg-panel-soft p-4",
            SectionHeading { text: heading_add_one_row(locale).to_string() }
            div { class: "grid grid-cols-1 gap-3",
                label { class: "text-body font-semibold text-text", r#for: "curation-name-input",
                    "{placeholder_molecule_name(locale)}"
                }
                input {
                    id: "curation-name-input",
                    name: "name",
                    "toolparamdescription": "Compound name.",
                    autocomplete: "off",
                    class: FORM_INPUT_CLASS,
                    r#type: "text",
                    placeholder: "{placeholder_molecule_name(locale)}",
                    value: "{form.name}",
                    oninput: move |e| form.name.set(e.value()),
                }
                label {
                    class: "text-body font-semibold text-text",
                    r#for: "curation-smiles-input",
                    "SMILES"
                }
                input {
                    id: "curation-smiles-input",
                    name: "smiles",
                    "toolparamdescription": "SMILES representation of the structure.",
                    autocomplete: "off",
                    class: FORM_INPUT_CLASS,
                    r#type: "text",
                    placeholder: "SMILES",
                    value: "{form.smiles}",
                    oninput: move |e| form.smiles.set(e.value()),
                }
                label {
                    class: "text-body font-semibold text-text",
                    r#for: "curation-taxon-input",
                    "{placeholder_taxon_optional(locale)}"
                }
                input {
                    id: "curation-taxon-input",
                    name: "taxon",
                    "toolparamdescription": "Taxon name or identifier the compound was reported for.",
                    autocomplete: "off",
                    class: FORM_INPUT_CLASS,
                    r#type: "text",
                    placeholder: "{placeholder_taxon_optional(locale)}",
                    value: "{form.taxon}",
                    oninput: move |e| form.taxon.set(e.value()),
                }
                label { class: "text-body font-semibold text-text", r#for: "curation-doi-input",
                    "{placeholder_doi_optional(locale)}"
                }
                input {
                    id: "curation-doi-input",
                    name: "doi",
                    "toolparamdescription": "Optional DOI of the source publication.",
                    autocomplete: "off",
                    class: FORM_INPUT_CLASS,
                    r#type: "text",
                    placeholder: "{placeholder_doi_optional(locale)}",
                    value: "{form.doi}",
                    oninput: move |e| form.doi.set(e.value()),
                }
            }
            div { class: "flex flex-wrap items-center gap-2.5",
                Button {
                    r#type: "submit",
                    label: button_add_row(locale).to_string(),
                    class: "inline-flex items-center justify-center font-sans select-none transition-transform duration-150 ease-[cubic-bezier(.4,0,.2,1)] focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2 rounded-xl bg-accent text-bg font-semibold shadow-xs hover:bg-accent-2 active:bg-accent-2 min-h-[44px] min-w-[44px] gap-1.5 px-3.5 py-2 text-ui active:scale-[0.98] disabled:opacity-100 disabled:bg-accent/30 disabled:text-bg/60 disabled:cursor-not-allowed",
                    disabled: processing,
                    onclick: Some(EventHandler::new(move |evt: Event<MouseData>| {
                        evt.prevent_default();
                        on_add_row.call(());
                    })),
                }
                Button {
                    label: button_load_example_rows(locale).to_string(),
                    class: SECONDARY_BUTTON_CLASS,
                    disabled: processing,
                    onclick: Some(EventHandler::new(move |_: Event<MouseData>| on_load_examples.call(()))),
                }
            }
        }
    }
}
