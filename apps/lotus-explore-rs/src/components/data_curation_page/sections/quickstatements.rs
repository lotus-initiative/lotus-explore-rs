// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `QuickStatements` output card (dependency + main batches) for data curation.

use super::SECONDARY_BUTTON_CLASS;
use crate::components::copy_button::CopyButton;
use crate::components::ui::{button::Button, section_heading::SectionHeading};
use crate::features::curation::services::quickstatements::build_qs_dev_link;
use crate::i18n::{
    Locale, button_second_pass, curation_qs_dev_label, curation_qs_dev_main_hint,
    curation_qs_dev_prereq_hint, heading_quickstatements, heading_quickstatements_dependencies,
    msg_delay_advice, msg_two_step_hint,
};
use dioxus::prelude::*;
use lotus_curation::QuickStatementsBundle;

const QS_TEXTAREA_CLASS: &str = "form-textarea mono w-full min-h-[220px] rounded-xl border border-border bg-surface p-2.5 font-mono text-body text-text shadow-xs focus-visible:border-accent focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2";

#[component]
pub fn QuickStatementsCard(
    locale: Locale,
    quickstatements: Signal<QuickStatementsBundle>,
    awaiting_second_pass: bool,
    processing: bool,
    on_second_pass: EventHandler<()>,
) -> Element {
    let qs_ref = quickstatements.read();
    if qs_ref.dependencies.is_empty() && qs_ref.main.is_empty() {
        return rsx! {};
    }

    let qs_dependency_link = build_qs_dev_link(&qs_ref.dependencies);
    let qs_main_link = build_qs_dev_link(&qs_ref.main);

    rsx! {
        div { class: "flex flex-col gap-4 rounded-xl",
            if !qs_ref.dependencies.is_empty() {
                p { class: "text-body text-subtle leading-relaxed", "{msg_two_step_hint(locale)}" }
                p { class: "text-body text-subtle leading-relaxed", "{msg_delay_advice(locale)}" }
                p { class: "text-body text-subtle leading-relaxed",
                    a {
                        href: "{qs_dependency_link}",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        class: "inline-flex min-h-[44px] items-center font-medium text-accent underline",
                        "{curation_qs_dev_label(locale)}"
                    }
                    " - {curation_qs_dev_prereq_hint(locale)}"
                }
                div { class: "flex flex-wrap items-center justify-between gap-2.5",
                    SectionHeading { text: heading_quickstatements_dependencies(locale).to_string() }
                    CopyButton {
                        text: qs_ref.dependencies.clone(),
                        locale,
                    }
                }
                textarea {
                    id: "curation-quickstatements-dependencies",
                    name: "quickstatements_dependencies",
                    autocomplete: "off",
                    class: QS_TEXTAREA_CLASS,
                    aria_label: "{heading_quickstatements_dependencies(locale)}",
                    readonly: true,
                    value: "{qs_ref.dependencies}",
                }
                Button {
                    label: button_second_pass(locale).to_string(),
                    class: SECONDARY_BUTTON_CLASS,
                    disabled: processing,
                    onclick: Some(EventHandler::new(move |_: Event<MouseData>| on_second_pass.call(()))),
                }
            }

            if !awaiting_second_pass && !qs_ref.main.is_empty() {
                p { class: "text-body text-subtle leading-relaxed",
                    a {
                        href: "{qs_main_link}",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        class: "inline-flex min-h-[44px] items-center font-medium text-accent underline",
                        "{curation_qs_dev_label(locale)}"
                    }
                    " - {curation_qs_dev_main_hint(locale)}"
                }
                div { class: "flex flex-wrap items-center justify-between gap-2.5",
                    SectionHeading { text: heading_quickstatements(locale).to_string() }
                    CopyButton {
                        text: qs_ref.main.clone(),
                        locale,
                    }
                }
                textarea {
                    id: "curation-quickstatements-main",
                    name: "quickstatements_main",
                    autocomplete: "off",
                    class: QS_TEXTAREA_CLASS,
                    aria_label: "{heading_quickstatements(locale)}",
                    readonly: true,
                    value: "{qs_ref.main}",
                }
            }
        }
    }
}
