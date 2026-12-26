// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Reference identity cell for results-table rows.

use crate::components::results_table::row_cells::prepared::PreparedRow;
use crate::components::results_table::row_cells::row_text::RowText;
use crate::i18n::{Locale, TextKey, aria_wikidata_statement, t};
use dioxus::prelude::*;
use lotus_model::CompoundEntry;

pub(in crate::components::results_table::row_cells) fn reference_cell(
    locale: Locale,
    text: RowText,
    entry: &CompoundEntry,
    prepared: &PreparedRow,
    reference_qid: &str,
) -> Element {
    // Same rule as the taxon cell: with no reference QID there is nothing to
    // link to, and the badge would render as " • Scholia" pointing at a Scholia
    // search for the empty string.
    if reference_qid.trim().is_empty() {
        return rsx! {
            td {
                class: "min-w-0 px-3 py-2.5 align-middle text-ui shadow-[inset_3px_0_0_var(--footer-wd-reference)]",
            }
        };
    }

    let doi = prepared.doi.as_deref();
    let statement_target = prepared.statement_id.as_deref().map_or_else(
        || {
            let compound_qid = entry.compound_qid.trim();
            (!compound_qid.is_empty()).then(|| {
                (
                    format!("https://www.wikidata.org/wiki/{compound_qid}#P703"),
                    format!("{compound_qid}#P703"),
                    format!("{} — {compound_qid}#P703", text.statement),
                )
            })
        },
        |stmt| {
            Some((
                format!("https://www.wikidata.org/entity/statement/{stmt}"),
                stmt.to_string(),
                format!(
                    "{} — {}",
                    text.statement,
                    aria_wikidata_statement(locale, stmt)
                ),
            ))
        },
    );
    rsx! {
        td { "property": "wdt:P248", "typeof": "ScholarlyArticle", "resource": "https://www.wikidata.org/entity/{reference_qid}", class: "min-w-0 px-3 py-2.5 align-middle text-ui shadow-[inset_3px_0_0_var(--footer-wd-reference)]",
            div { class: "flex flex-col gap-1",
                if let Some(full_title) = entry.ref_title.as_deref() {
                    a {
                        "property": "name",
                        "content": "{full_title}",
                        href: "https://www.wikidata.org/entity/{reference_qid}",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        class: "inline-flex min-h-[44px] items-center py-1 break-words font-semibold leading-snug hover:underline text-wd-reference",
                        span { class: "line-clamp-2", "{full_title}" }
                    }
                } else {
                    a {
                        "property": "name",
                        "content": "{reference_qid}",
                        href: "https://www.wikidata.org/entity/{reference_qid}",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        class: "inline-flex min-h-[44px] items-center py-1 break-words font-semibold leading-snug hover:underline text-wd-reference",
                        span { class: "line-clamp-2", "{reference_qid}" }
                    }
                }
            }
            div { class: "mt-1 flex flex-wrap items-center gap-2",
                a {
                    href: "https://scholia.toolforge.org/work/{reference_qid}",
                    target: "_blank",
                    rel: "noopener noreferrer",
                    // WCAG 2.5.3: keep the visible "{qid} • Scholia" text in the accessible
                    // name, then add what the link does.
                    aria_label: "{reference_qid} • Scholia — {t(locale, TextKey::OpenInReferenceScholia)}",
                    class: "inline-flex min-h-[44px] min-w-[44px] items-center rounded-full border border-wd-reference/35 bg-surface px-3 py-2 text-micro font-semibold uppercase tracking-wide text-wd-reference hover:bg-bg focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2",
                    "{reference_qid} • Scholia"
                }
                if let Some(d) = doi
                    && let Some(doi_href) = lotus_model::doi_url(d)
                {
                    a {
                        "property": "identifier",
                        "resource": "{doi_href}",
                        href: "{doi_href}",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        class: "inline-flex min-h-[44px] min-w-[44px] items-center rounded-full border border-wd-reference/35 bg-surface px-3 py-2 text-micro font-semibold uppercase tracking-wide text-wd-reference hover:bg-bg focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2",
                        // WCAG 2.5.3: the visible DOI text stays in the
                        // accessible name, then what the link does.
                        aria_label: "{d} — {text.open_doi}",
                        "{d}"
                    }
                }
                if let Some((stmt_href, stmt_title, stmt_aria)) = statement_target {
                    a {
                        href: "{stmt_href}",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        class: "inline-flex min-h-[44px] min-w-[44px] items-center rounded-full border border-wd-reference/35 bg-surface px-3 py-2 text-micro font-semibold uppercase tracking-wide text-wd-reference hover:bg-bg focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2",
                        // WCAG 2.5.3: visible text matches the accessible name prefix.
                        title: "{stmt_title}",
                        aria_label: "{stmt_aria}",
                        "{text.statement}"
                    }
                }
            }
        }
    }
}
