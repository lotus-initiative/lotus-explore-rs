// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Locale coverage tests for [`row_text`].

#![allow(clippy::indexing_slicing)]

use super::*;
use crate::i18n::Locale;

#[test]
fn all_row_text_fields_are_non_empty_for_every_locale() {
    for locale in [Locale::En, Locale::Fr, Locale::De, Locale::It] {
        let text = row_text(locale);
        assert!(!text.open_doi.is_empty(), "locale {locale:?}: open_doi");
        assert!(!text.statement.is_empty(), "locale {locale:?}: statement");
    }
}

#[test]
fn row_text_fields_are_pairwise_distinct_for_default_locale() {
    let text = row_text(Locale::En);
    assert_ne!(text.open_doi, text.statement);
}
