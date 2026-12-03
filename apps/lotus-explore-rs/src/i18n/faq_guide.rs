// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The long-form reference behind the short answers: why the tool answers as it does.
//!
//! Headings, summaries and category labels are translated; the body prose is English
//! and the page says so where the reader sees it. A wrong statement about when a lookup
//! runs is worse than an honest English one.

mod sections;

use crate::i18n::Locale;
pub use sections::SECTIONS;

/// One collapsible section of the reference.
pub struct GuideSection {
    /// Stable anchor, and the `#fragment` that links to this section.
    pub id: &'static str,
    /// The heading, and the label on the disclosure control.
    pub(super) titles: Labels,
    /// One sentence shown when the section is collapsed. It has to stand alone: a
    /// reader sees it before deciding to open anything.
    pub(super) summaries: Labels,
    /// The section's body. English.
    pub blocks: &'static [FaqBlock],
}

/// A piece of a section's body. `Copy` because a block is static data and the
/// renderer takes it by value, which keeps the `rsx!` arms free of lifetime noise.
#[derive(Clone, Copy)]
pub enum FaqBlock {
    /// A subheading, one level below the section.
    Heading(&'static str),
    /// A paragraph.
    Text(&'static str),
    /// A table. The first row is the header.
    Table(&'static [&'static [&'static str]]),
    /// A caveat worth setting apart: a limitation, or a deliberate omission.
    Note(&'static str),
}

/// The four translations of a section's own words. A tuple because the pairing is
/// checked by a test; a map would be a runtime lookup for a compile-time value.
#[derive(Clone, Copy)]
pub(super) struct Labels {
    pub(super) en: &'static str,
    pub(super) fr: &'static str,
    pub(super) de: &'static str,
    pub(super) it: &'static str,
}

impl Labels {
    const fn pick(self, locale: Locale) -> &'static str {
        match locale {
            Locale::En => self.en,
            Locale::Fr => self.fr,
            Locale::De => self.de,
            Locale::It => self.it,
        }
    }
}

/// The notice shown above the reference when the reader's locale is not English.
pub const fn untranslated_notice(locale: Locale) -> Option<(&'static str, &'static str)> {
    match locale {
        Locale::En => None,
        Locale::Fr => Some((
            "Cette section est en anglais",
            "Les titres sont traduits, mais le texte détaillé est la source : la taxonomie et le \
             SPARQL sont expliqués mot pour mot, et une traduction automatique se tromperait \
             précisément sur les chiffres et les délais.",
        )),
        Locale::De => Some((
            "Dieser Abschnitt ist auf Englisch",
            "Die Überschriften sind übersetzt, der Fließtext ist die Quelle: Taxonomie und SPARQL \
             werden wörtlich erklärt, und eine automatische Übersetzung würde gerade bei Zahlen \
             und Zeiten danebenliegen.",
        )),
        Locale::It => Some((
            "Questa sezione è in inglese",
            "Le intestazioni sono tradotte, ma il testo è l'originale: tassonomia e SPARQL sono \
             spiegati alla lettera, e una traduzione automatica sbaglierebbe proprio sui numeri \
             e sui tempi.",
        )),
    }
}

impl GuideSection {
    /// The section title in `locale`.
    #[must_use]
    pub const fn title(&self, locale: Locale) -> &'static str {
        self.titles.pick(locale)
    }

    /// The collapsed-section summary in `locale`.
    #[must_use]
    pub const fn summary(&self, locale: Locale) -> &'static str {
        self.summaries.pick(locale)
    }
}

#[cfg(test)]
#[path = "faq_guide/tests.rs"]
mod tests;
