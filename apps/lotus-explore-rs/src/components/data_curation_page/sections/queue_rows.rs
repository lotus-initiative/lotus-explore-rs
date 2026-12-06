// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Queued curation rows preview table and generation trigger card.

use crate::components::ui::{button::Button, section_heading::SectionHeading};
use crate::i18n::{
    Locale, TextKey, button_generate_quickstatements, button_generating, button_remove, col_action,
    col_name, heading_queued_rows, hint_scroll_curation_results, t,
};
use dioxus::prelude::*;
use lotus_curation::CurationInputRow;
use std::sync::Arc;

#[component]
pub fn QueueRowsCard(
    locale: Locale,
    rows: Signal<Vec<CurationInputRow>>,
    processing: bool,
    on_process: EventHandler<()>,
) -> Element {
    // `rows.read().clone()` on every render deep-copied the whole
    // `Vec<CurationInputRow>` — two `String`s plus three `Option<String>` per row
    // — on every re-render for an unrelated reason, and every keystroke in the TSV
    // textarea re-renders this card. The memo copies once per actual change to
    // `rows`, then each render takes a refcount bump, and the read guard is dropped
    // before the template is built: the same shape as `prepared_state` in
    // `results_table.rs` and `result_rows_memo` in `data_curation_page.rs`.
    let rows_snapshot = use_memo(move || Arc::<[CurationInputRow]>::from(rows.read().clone()));
    let rows_snapshot = rows_snapshot.read().clone();

    rsx! {
        div { class: "flex flex-col gap-4 rounded-xl",
            div { class: "flex flex-wrap items-center justify-between gap-2.5",
                SectionHeading { text: heading_queued_rows(locale).to_string() }
                Button {
                    label: if processing {
                        button_generating(locale).to_string()
                    } else {
                        button_generate_quickstatements(locale).to_string()
                    },
                    class: "inline-flex items-center justify-center font-sans select-none transition-transform duration-150 ease-[cubic-bezier(.4,0,.2,1)] focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2 rounded-xl bg-accent text-bg font-semibold shadow-xs hover:bg-accent-2 active:bg-accent-2 min-h-[44px] min-w-[44px] gap-1.5 px-3.5 py-2 text-ui active:scale-[0.98] disabled:opacity-100 disabled:bg-accent/30 disabled:text-bg/60 disabled:cursor-not-allowed",
                    disabled: processing,
                    onclick: Some(EventHandler::new(move |_: Event<MouseData>| on_process.call(()))),
                }
            }
            p { class: "inline-flex items-center gap-2 text-body text-muted lg:hidden",
                span { class: "text-sm font-bold text-accent", aria_hidden: "true", "↔" }
                "{hint_scroll_curation_results(locale)}"
            }
            div {
                class: "w-full overflow-x-auto rounded-xl border border-shell-border focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2",
                role: "region",
                tabindex: "0",
                aria_label: "{heading_queued_rows(locale)}",
                table {
                     class: "curation-queued-table w-full min-w-[760px] table-auto border-collapse text-ui",
                    caption { class: "sr-only", "{heading_queued_rows(locale)}" }

                    thead {
                        tr { class: "text-left",
                            th { scope: "col", class: "border-b border-panel-border bg-panel-soft px-3 py-2 text-left text-micro font-semibold uppercase tracking-wide text-muted w-[110px] min-w-[110px]", "{col_action(locale)}" }
                            th { scope: "col", class: "border-b border-panel-border bg-panel-soft px-3 py-2 text-left text-micro font-semibold uppercase tracking-wide text-muted min-w-[3ch]", "#" }
                            th { scope: "col", class: "border-b border-panel-border bg-panel-soft px-3 py-2 text-left text-micro font-semibold uppercase tracking-wide text-muted w-[140px] min-w-[140px]", "{col_name(locale)}" }
                            th { scope: "col", class: "border-b border-panel-border bg-panel-soft px-3 py-2 text-left text-micro font-semibold uppercase tracking-wide text-muted min-w-[220px]", "SMILES" }
                            th { scope: "col", class: "border-b border-panel-border bg-panel-soft px-3 py-2 text-left text-micro font-semibold uppercase tracking-wide text-muted w-[140px] min-w-[140px]", "{t(locale, TextKey::TaxonCol)}" }
                            th { scope: "col", class: "border-b border-panel-border bg-panel-soft px-3 py-2 text-left text-micro font-semibold uppercase tracking-wide text-muted w-[140px] min-w-[140px]", "DOI" }
                        }
                    }
                    tbody {
                        if rows_snapshot.is_empty() {
                            tr {
                                td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text w-[110px] min-w-[110px] font-mono text-micro", "-" }
                                td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text min-w-[3ch] font-mono text-micro", "-" }
                                td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text font-mono text-micro", "-" }
                                td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text min-w-[220px] font-mono text-micro", "-" }
                                td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text font-mono text-micro", "-" }
                                td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text font-mono text-micro", "-" }
                            }
                        } else {
                            for (idx, row) in rows_snapshot.iter().enumerate() {
                                tr { key: "{idx}|{row.name}|{row.smiles}",
                                    class: "odd:bg-surface/30 hover:bg-surface/60",
                                    td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text w-[110px] min-w-[110px]",
                                        Button {
                                            label: button_remove(locale).to_string(),
                                            aria_label: Some(format!(
                                                "{} {}",
                                                button_remove(locale),
                                                row.name
                                            )),
                                            disabled: processing,
                                            class: "inline-flex items-center justify-center font-sans select-none transition-transform duration-150 ease-[cubic-bezier(.4,0,.2,1)] focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2 rounded-xl border border-danger/35 bg-danger/10 text-danger font-semibold hover:bg-danger/15 active:bg-danger/20 min-h-[44px] min-w-[44px] gap-1.5 px-3.5 py-2 text-ui active:scale-[0.98] disabled:opacity-50 disabled:cursor-not-allowed",
                                            onclick: Some(EventHandler::new(move |_: Event<MouseData>| {
                                                let row_count = rows.read().len();
                                                if idx < row_count {
                                                    rows.write().remove(idx);
                                                }
                                            })),
                                        }
                                    }
                                    td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text min-w-[3ch] font-mono text-micro", "{idx + 1}" }
                                    td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text", "{row.name}" }
                                    td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text min-w-[220px] max-w-[260px] break-all font-mono text-micro", "{row.smiles}" }
                                    td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text", "{row.taxon.as_deref().unwrap_or(\"\")}" }
                                    td { class: "border-b border-panel-border px-3 py-2.5 align-top text-ui text-text font-mono text-micro", "{row.doi.as_deref().unwrap_or(\"\")}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
