// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

//! Site footer component shared across pages.

use crate::hooks::use_locale::use_locale;
use crate::i18n::{Locale, TextKey, t};
use dioxus::prelude::*;

const FOOTER_PAIR_CLASS: &str = "flex flex-col gap-3 py-1 border-b border-panel-border last:border-b-0 sm:flex-row sm:items-start sm:gap-x-6 sm:gap-y-0";
const FOOTER_GROUP_CLASS: &str =
    "flex flex-wrap items-start gap-2 sm:flex-[1_1_280px] sm:min-w-[280px]";
const FOOTER_LABEL_CLASS: &str =
    "inline-flex min-h-[44px] shrink-0 items-center text-ui text-subtle";
const FOOTER_UL_CLASS: &str =
    "flex flex-1 min-w-0 flex-wrap items-center gap-x-2 gap-y-1 list-none m-0 p-0";
const FOOTER_LINK_CLASS: &str = "text-text no-underline text-ui leading-snug min-h-[44px] min-w-[44px] inline-flex items-center px-3 py-2 rounded-lg hover:underline hover:bg-bg focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2 font-medium";

#[component]
pub fn Footer() -> Element {
    let locale = use_locale();
    rsx! {
        div {
            class: FOOTER_PAIR_CLASS,
            div {
                class: FOOTER_GROUP_CLASS,
                span {
                    class: FOOTER_LABEL_CLASS,
                    "{t(locale, TextKey::FooterArchive)}"
                }
                ul {
                    class: FOOTER_UL_CLASS,
                    li {
                        a {
                            class: FOOTER_LINK_CLASS,
                            href: "https://doi.org/10.5281/zenodo.5794106",
                            target: "_blank",
                            rel: "noopener noreferrer",
                            "LOTUS Frozen"
                        }
                    }
                }
            }
            FooterCitationRow { locale }
        }
        div {
            class: FOOTER_PAIR_CLASS,
            div {
                class: FOOTER_GROUP_CLASS,
                span {
                    class: FOOTER_LABEL_CLASS,
                    "{t(locale, TextKey::FooterCode)}"
                }
                ul {
                    class: FOOTER_UL_CLASS,
                    li {
                        a {
                            class: FOOTER_LINK_CLASS,
                            href: env!("CARGO_PKG_REPOSITORY"),
                            target: "_blank",
                            rel: "noopener noreferrer",
                            "lotus-explore-rs"
                        }
                    }
                }
            }
            div {
                class: FOOTER_GROUP_CLASS,
                span {
                    class: FOOTER_LABEL_CLASS,
                    "{t(locale, TextKey::FooterData)}"
                }
                ul {
                    class: FOOTER_UL_CLASS,
                    li {
                        a {
                            class: FOOTER_LINK_CLASS,
                            href: "https://www.wikidata.org/wiki/Q104225190",
                            target: "_blank",
                            rel: "noopener noreferrer",
                            "LOTUS Initiative"
                        }
                    }
                    li {
                        a {
                            class: FOOTER_LINK_CLASS,
                            href: "https://www.wikidata.org/",
                            target: "_blank",
                            rel: "noopener noreferrer",
                            "Wikidata"
                        }
                    }
                }
            }
        }
        div {
            class: FOOTER_PAIR_CLASS,
            div {
                class: FOOTER_GROUP_CLASS,
                span {
                    class: FOOTER_LABEL_CLASS,
                    "{t(locale, TextKey::FooterPrograms)}"
                }
                ul {
                    class: FOOTER_UL_CLASS,
                    li {
                        a {
                            class: FOOTER_LINK_CLASS,
                            href: "https://github.com/cdk/depict",
                            target: "_blank",
                            rel: "noopener noreferrer",
                            "CDK Depict"
                        }
                    }
                    li {
                        a {
                            class: FOOTER_LINK_CLASS,
                            href: "https://citation.js.org",
                            target: "_blank",
                            rel: "noopener noreferrer",
                            "Citation.js"
                        }
                    }
                    li {
                        a {
                            class: FOOTER_LINK_CLASS,
                            href: "https://lifescience.opensource.epam.com/ketcher",
                            target: "_blank",
                            rel: "noopener noreferrer",
                            "Ketcher"
                        }
                    }
                    li {
                        a {
                            class: FOOTER_LINK_CLASS,
                            href: "https://qlever.dev/wikidata",
                            target: "_blank",
                            rel: "noopener noreferrer",
                            "QLever SPARQL"
                        }
                    }
                    li {
                        a {
                            class: FOOTER_LINK_CLASS,
                            href: "https://www.rdkitjs.com",
                            target: "_blank",
                            rel: "noopener noreferrer",
                            "RDKit.js"
                        }
                    }
                    li {
                        a {
                            class: FOOTER_LINK_CLASS,
                            href: "https://doi.org/10.1186/s13321-018-0282-y",
                            target: "_blank",
                            rel: "noopener noreferrer",
                            "Sachem"
                        }
                    }
                }
            }
            FooterLicenseRow { locale }
        }
    }
}

#[allow(
    clippy::volatile_composites,
    reason = "expands from Dioxus's `asset!` macro, which reads bytes through a volatile pointer; the shape is fixed by the macro"
)]
#[component]
fn FooterCitationRow(locale: Locale) -> Element {
    rsx! {
        div {
            class: FOOTER_GROUP_CLASS,
            span {
                class: FOOTER_LABEL_CLASS,
                "{t(locale, TextKey::FooterCitation)}"
            }
            ul {
                class: FOOTER_UL_CLASS,
                li {
                    a {
                        class: FOOTER_LINK_CLASS,
                        href: "https://doi.org/10.7554/eLife.70780",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        "LOTUS Article"
                    }
                }
                li {
                    a {
                        class: FOOTER_LINK_CLASS,
                        href: asset!("/public/docs/references.bib"),
                        download: "references.bib",
                        "BibTeX"
                    }
                }
            }
        }
    }
}

#[component]
fn FooterLicenseRow(locale: Locale) -> Element {
    rsx! {
        div {
            class: FOOTER_GROUP_CLASS,
            span {
                class: FOOTER_LABEL_CLASS,
                "{t(locale, TextKey::FooterLicense)}"
            }
            ul {
                class: FOOTER_UL_CLASS,
                li {
                    class: "inline-flex flex-wrap items-center gap-x-1",
                    a {
                        class: FOOTER_LINK_CLASS,
                        href: "https://creativecommons.org/publicdomain/zero/1.0/",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        "CC0 1.0"
                    }
                    span {
                        class: "text-subtle text-ui",
                        "({t(locale, TextKey::FooterForData)})"
                    }
                }
                li {
                    class: "inline-flex flex-wrap items-center gap-x-1",
                    a {
                        class: FOOTER_LINK_CLASS,
                        href: "https://www.gnu.org/licenses/agpl-3.0.html",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        "AGPL-3.0"
                    }
                    span {
                        class: "text-subtle text-ui",
                        "({t(locale, TextKey::FooterForCode)})"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "footer/tests.rs"]
mod tests;
