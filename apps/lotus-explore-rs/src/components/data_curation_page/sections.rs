// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Curation-page UI sections: share bar, status notice, add-row, TSV import, queue, `QuickStatements`.

mod add_row;
mod queue_rows;
mod quickstatements;
mod tsv_import;

pub use add_row::AddRowCard;
pub use queue_rows::QueueRowsCard;
pub use quickstatements::QuickStatementsCard;
pub use tsv_import::TsvImportCard;

use crate::components::copy_button::CopyButton;
use crate::features::explore::url_state::absolute_share_url;
use crate::i18n::{Locale, TextKey, t};
use crate::ui::notice::{NoticeBar, NoticeTone};
use dioxus::prelude::*;
use std::sync::Arc;

pub(super) const FORM_INPUT_CLASS: &str = "form-input min-h-[44px] w-full rounded-xl border border-border bg-surface px-3 py-2 text-body text-text placeholder:text-subtle shadow-xs focus-visible:border-accent focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2";
pub(super) const SECONDARY_BUTTON_CLASS: &str = "inline-flex items-center justify-center font-sans select-none transition-transform duration-150 ease-[cubic-bezier(.4,0,.2,1)] focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2 rounded-xl border border-border bg-surface text-text font-semibold shadow-xs hover:bg-bg active:bg-bg min-h-[44px] min-w-[44px] gap-1.5 px-3.5 py-2 text-ui active:scale-[0.98] disabled:opacity-100 disabled:bg-panel-soft disabled:text-muted disabled:cursor-not-allowed";

#[component]
pub fn ShareBar(locale: Locale, share: Arc<str>) -> Element {
    let share_url = absolute_share_url(&share);
    let copy_text = Arc::<str>::from(share_url.as_str());
    rsx! {
        div { class: "flex flex-col gap-2 p-3 rounded-xl border border-shell-border bg-shell-raised", role: "status",
            span { class: "text-ui font-semibold text-muted", "{t(locale, TextKey::Share)}" }
            div { class: "flex flex-col gap-2 sm:flex-row sm:items-center",
                input {
                    id: "curation-share-url-field",
                    name: "share_url",
                    autocomplete: "off",
                    aria_label: "{t(locale, TextKey::CopyShareableLink)}",
                    class: "min-h-[44px] min-w-0 flex-1 w-full font-mono rounded-xl border border-border bg-surface px-3 py-2 text-body text-text placeholder:text-subtle shadow-xs focus-visible:border-accent focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2",
                    r#type: "text",
                    readonly: true,
                    value: "{share_url}",
                }
                CopyButton {
                    text: copy_text,
                    title: t(locale, TextKey::CopyShareableLink),
                    class: "shrink-0 self-start sm:self-auto",
                    locale,
                }
            }
        }
    }
}

#[component]
pub fn StatusNotice(locale: Locale, message: Arc<str>) -> Element {
    rsx! {
        // The shared NoticeBar: the hand-rolled copy this replaced had drifted
        // out of its min-height reserve and its badge weight.
        NoticeBar {
            label: t(locale, TextKey::Notice).to_string(),
            tone: NoticeTone::Warning,
            role: "status",
            aria_live: "polite",
            span { class: "flex-1 min-w-0 text-ui text-warning break-words leading-snug", "{message}" }
        }
    }
}

#[cfg(test)]
#[path = "sections/tests.rs"]
mod tests;
