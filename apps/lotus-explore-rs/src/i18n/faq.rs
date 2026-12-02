// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Localized FAQ entries, page chrome labels, and JSON-LD output.

mod entries;
mod json_ld;

use crate::i18n::Locale;
pub use entries::ENTRIES;
pub use json_ld::faq_json_ld;

/// One FAQ entry and its localized `(question, answer)` translations.
#[derive(Clone, Copy)]
pub struct FaqEntry {
    /// Stable anchor slug used for URL fragments.
    pub id: &'static str,
    /// Category heading this question sits under.
    pub category: FaqCategory,
    /// `(locale, question, answer)` translations for each supported locale.
    pub translations: &'static [(Locale, &'static str, &'static str)],
}

impl FaqEntry {
    /// The question in `locale`, falling back to English.
    #[must_use]
    pub fn question(&self, locale: Locale) -> &'static str {
        self.pick(locale)
            .or_else(|| self.pick(Locale::En))
            .map_or("", |(question, _)| question)
    }

    /// The answer in `locale`, falling back to English.
    #[must_use]
    pub fn answer(&self, locale: Locale) -> &'static str {
        self.pick(locale)
            .or_else(|| self.pick(Locale::En))
            .map_or("", |(_, answer)| answer)
    }

    fn pick(&self, locale: Locale) -> Option<(&'static str, &'static str)> {
        self.translations
            .iter()
            .find(|(l, _, _)| *l == locale)
            .map(|(_, q, a)| (*q, *a))
    }
}

/// FAQ category groups in display order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FaqCategory {
    About,
    Searching,
    Results,
    Export,
}

impl FaqCategory {
    /// Every category, in display order.
    pub const ALL: [Self; 4] = [Self::About, Self::Searching, Self::Results, Self::Export];

    /// Heading for this category in `locale`.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        let pick =
            |en: &'static str, fr: &'static str, de: &'static str, it: &'static str| match locale {
                Locale::En => en,
                Locale::Fr => fr,
                Locale::De => de,
                Locale::It => it,
            };
        match self {
            Self::About => pick(
                "About LOTUS",
                "À propos de LOTUS",
                "Über LOTUS",
                "Informazioni su LOTUS",
            ),
            Self::Searching => pick("Searching", "Recherche", "Suchen", "Ricerca"),
            Self::Results => pick(
                "Results and identifiers",
                "Résultats et identifiants",
                "Ergebnisse und Kennungen",
                "Risultati e identificatori",
            ),
            Self::Export => pick(
                "Export and data",
                "Export et données",
                "Export und Daten",
                "Esportazione e dati",
            ),
        }
    }
}

/// Localized labels for the FAQ page chrome and navigation headings.
pub struct FaqChrome {
    /// The page heading.
    pub heading: &'static str,
    /// One sentence under the heading.
    pub intro: &'static str,
    /// `aria-label` on the contents nav.
    pub contents_label: &'static str,
    /// Heading above the long-form reference.
    pub reference_heading: &'static str,
    /// One line introducing it.
    pub reference_intro: &'static str,
    /// The contents list's own heading.
    pub contents_heading: &'static str,
}

/// Returns the FAQ page chrome strings for `locale`.
#[must_use]
pub const fn faq_chrome(locale: Locale) -> FaqChrome {
    match locale {
        Locale::En => FaqChrome {
            heading: "Frequently asked questions",
            intro: "What this searches, what the identifiers mean, and what comes out of an export.",
            contents_label: "Sections",
            contents_heading: "On this page",
            reference_heading: "How it works",
            reference_intro: "Why the tool answers the way it does. Open a section for the detail.",
        },
        Locale::Fr => FaqChrome {
            heading: "Questions fréquentes",
            intro: "Ce que recherche cet outil, ce que signifient les identifiants, et ce que contient un export.",
            contents_label: "Sections",
            contents_heading: "Sur cette page",
            reference_heading: "Comment ça marche",
            reference_intro: "Pourquoi l’outil répond comme il le fait. Ouvrez une section pour le détail.",
        },
        Locale::De => FaqChrome {
            heading: "Häufige Fragen",
            intro: "Wonach hier gesucht wird, was die Kennungen bedeuten und was ein Export enthält.",
            contents_label: "Abschnitte",
            contents_heading: "Auf dieser Seite",
            reference_heading: "So funktioniert es",
            reference_intro: "Warum das Werkzeug so antwortet, wie es antwortet. Abschnitt für Details öffnen.",
        },
        Locale::It => FaqChrome {
            heading: "Domande frequenti",
            intro: "Che cosa cerca questo strumento, cosa significano gli identificatori e cosa contiene un'esportazione.",
            contents_label: "Sezioni",
            contents_heading: "In questa pagina",
            reference_heading: "Come funziona",
            reference_intro: "Perché lo strumento risponde in questo modo. Apri una sezione per i dettagli.",
        },
    }
}

/// The FAQ's label in the view switcher.
#[must_use]
pub const fn faq_nav_label(_locale: Locale) -> &'static str {
    "FAQ"
}

#[cfg(test)]
use json_ld::json_string;
#[cfg(test)]
#[path = "faq/tests.rs"]
mod tests;
