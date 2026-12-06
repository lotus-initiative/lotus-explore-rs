// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! TSV/CSV paste and file-upload import card for the data curation page.

use super::SECONDARY_BUTTON_CLASS;
use crate::components::ui::{button::Button, section_heading::SectionHeading};
use crate::i18n::{
    Locale, TextKey, button_append_tsv_rows, heading_tsv_import, hint_expected_tsv_headers, t,
};
use crate::upload::{extract_blob_from_file_data, read_blob_string};
use dioxus::prelude::*;

#[component]
pub fn TsvImportCard(
    locale: Locale,
    tsv_input: Signal<String>,
    processing: bool,
    has_tsv_input: bool,
    on_parse_tsv: EventHandler<()>,
    on_import_uploaded_tsv: EventHandler<String>,
    on_import_error: EventHandler<String>,
) -> Element {
    let tsv_schema = r#"{"type":"object","required":["tsv"],"properties":{"tsv":{"type":"string","description":"TSV or CSV rows with name, SMILES, taxon, and DOI columns"}},"additionalProperties":true}"#;

    rsx! {
        form {
            id: "lotus-curation-tsv-form",
            // No `toolautosubmit` here either, for the same reason.
            "toolname": "import_curation_tsv",
            "tooldescription": "Paste or upload a TSV or CSV file of curated compound rows to import into the queue.",
            "data-webmcp-id": "lotus-curation-tsv-form",
            "data-webmcp-type": "form",
            "data-webmcp-name": "LOTUS TSV/CSV import form",
            "data-webmcp-description": "Paste or upload a TSV or CSV file of curated compound rows to import into the queue.",
            "data-webmcp-schema": "{tsv_schema}",
            "data-mcp-id": "lotus-curation-tsv-form",
            "data-mcp-type": "form",
            "data-mcp-name": "LOTUS TSV/CSV import form",
            "data-mcp-description": "Paste or upload a TSV or CSV file of curated compound rows to import into the queue.",
            "data-mcp-schema": "{tsv_schema}",
            onsubmit: move |evt: Event<FormData>| {
                evt.prevent_default();
                if !processing && has_tsv_input {
                    on_parse_tsv.call(());
                }
            },
            class: "flex flex-col gap-4 rounded-xl border border-border bg-panel-soft p-4",
            SectionHeading { text: heading_tsv_import(locale).to_string() }
            p { class: "text-body text-subtle leading-relaxed", "{hint_expected_tsv_headers(locale)}" }
            label { class: "text-body font-semibold text-text", r#for: "curation-tsv-input", "TSV / CSV" }
            textarea {
                id: "curation-tsv-input",
                name: "tsv",
                "toolparamdescription": "TSV or CSV rows with name, SMILES, taxon, and DOI columns.",
                autocomplete: "off",
                class: "form-textarea mono w-full min-h-[130px] rounded-xl border border-border bg-surface p-2.5 font-mono text-body text-text shadow-xs focus-visible:border-accent focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2",
                aria_describedby: "curation-tsv-hint",
                value: "{tsv_input}",
                oninput: move |e| tsv_input.set(e.value()),
            }
            p { id: "curation-tsv-hint", class: "sr-only",
                "{hint_expected_tsv_headers(locale)}"
            }
            div { class: "flex flex-wrap items-center gap-2.5",
                Button {
                    label: button_append_tsv_rows(locale).to_string(),
                    class: SECONDARY_BUTTON_CLASS,
                    disabled: processing || !has_tsv_input,
                    onclick: Some(EventHandler::new(move |_: Event<MouseData>| on_parse_tsv.call(()))),
                }
                // Visible <label for>: the old aria-label was hardcoded English
                // in a four-locale app and there was no visible label at all.
                label {
                    r#for: "curation-tsv-file-input",
                    class: "text-ui font-semibold text-muted",
                    "{t(locale, TextKey::TsvFileUpload)}"
                }
                input {
                    id: "curation-tsv-file-input",
                    name: "tsv_file",
                    "toolparamdescription": "Upload a TSV file instead of pasting. An agent cannot set a file input, so it should use the tsv property instead.",
                    autocomplete: "off",
                    class: "curation-file-input min-h-[44px] w-full max-w-full cursor-pointer rounded-xl border border-border bg-surface px-3 py-2 text-body text-muted shadow-xs hover:border-accent/50 hover:bg-bg focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2 file:mr-3 file:cursor-pointer file:rounded-lg file:border-0 file:bg-accent file:px-3 file:py-1.5 file:text-ui file:font-semibold file:text-bg hover:file:bg-accent-2",
                    r#type: "file",
                    accept: ".tsv,.csv,text/tab-separated-values,text/csv,text/plain",
                    disabled: processing,
                    onchange: move |evt| {
                        let files = evt.files();
                        let Some(file) = files.first().cloned() else {
                            return;
                        };
                        spawn(async move {
                            match extract_blob_from_file_data(&[file]) {
                                Ok(Some(extracted)) => {
                                    match read_blob_string(&extracted.blob).await {
                                        Ok(content) => on_import_uploaded_tsv.call(content),
                                        Err(err) => on_import_error.call(err.to_string()),
                                    }
                                }
                                Ok(None) => {}
                                Err(err) => on_import_error.call(err.to_string()),
                            }
                        });
                    },
                }
            }
        }
    }
}
