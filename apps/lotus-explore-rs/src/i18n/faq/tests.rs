// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `faq`, in their own file.

use super::{ENTRIES, FaqCategory, FaqEntry};
use crate::i18n::Locale;

const LOCALES: [Locale; 4] = [Locale::En, Locale::Fr, Locale::De, Locale::It];

/// A string field of a JSON value, or `None` if absent or not a string.
///
/// A function rather than `value["key"]` because the workspace denies
/// `indexing_slicing`: an index returning `Null` fails the assertion noisily.
fn text<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(serde_json::Value::as_str)
}

#[test]
fn every_question_has_an_answer_in_every_locale() {
    for entry in ENTRIES {
        for locale in LOCALES {
            assert!(
                !entry.question(locale).is_empty(),
                "{} has no question in {locale:?}",
                entry.id
            );
            assert!(
                !entry.answer(locale).is_empty(),
                "{} has no answer in {locale:?}",
                entry.id
            );
        }
    }
}

#[test]
fn every_locale_gives_a_distinct_translation() {
    // A locale that silently fell back to English would look fine in the app and
    // be wrong, which is the failure this catches: four rows of English presented
    // as four locales.
    for entry in ENTRIES {
        let english = entry.question(Locale::En);
        for locale in [Locale::Fr, Locale::De, Locale::It] {
            assert_ne!(
                entry.question(locale),
                english,
                "{} is untranslated for {locale:?}",
                entry.id
            );
        }
    }
}

#[test]
fn question_anchors_are_unique_and_usable_in_a_url() {
    let mut seen: Vec<&str> = Vec::new();
    for entry in ENTRIES {
        assert!(
            !seen.contains(&entry.id),
            "duplicate anchor {} would make one question unlinkable",
            entry.id
        );
        assert!(
            entry
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "{} is not a clean URL fragment",
            entry.id
        );
        seen.push(entry.id);
    }
}

#[test]
fn every_question_belongs_to_a_category_that_is_shown() {
    for entry in ENTRIES {
        assert!(
            FaqCategory::ALL.contains(&entry.category),
            "{} is filed under a category the page never renders",
            entry.id
        );
    }
}

#[test]
fn the_json_ld_is_valid_and_covers_every_question() {
    // Built by hand rather than through `serde_json`, so this checks the shape a
    // consumer actually parses: a `FAQPage` whose `mainEntity` is a Question per
    // entry, each with a non-empty `Answer`.
    let json = super::faq_json_ld(Locale::En);
    // Parsed rather than string-matched, because the shape is the contract: a
    // consumer reads `@type` and `acceptedAnswer`, so a JSON blob that merely
    // contains the right words in the wrong place is not a pass.
    let typed: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    assert_eq!(text(&typed, "@type"), Some("FAQPage"));
    let entities = typed
        .get("mainEntity")
        .and_then(serde_json::Value::as_array)
        .map_or(&[][..], std::vec::Vec::as_slice);
    assert_eq!(entities.len(), ENTRIES.len(), "one entity per question");

    // The `@id` is what makes a question addressable from outside the page, so it
    // has to be the same fragment the heading renders.
    for (entry, entity) in ENTRIES.iter().zip(entities) {
        assert_eq!(
            text(entity, "@id"),
            Some(format!("#{}", entry.id).as_str()),
            "the @id must be the same fragment the heading renders"
        );
        assert_eq!(text(entity, "@type"), Some("Question"));

        let answer = entity.get("acceptedAnswer");
        let answer_type = answer.and_then(|answer| text(answer, "@type"));
        assert_eq!(answer_type, Some("Answer"));
        assert!(
            answer
                .and_then(|answer| text(answer, "text"))
                .is_some_and(|text| !text.is_empty()),
            "{} has an empty answer in the structured data",
            entry.id
        );
    }
}

#[test]
fn answers_are_short_enough_to_be_answers() {
    // A FAQ answer that runs long is documentation wearing a FAQ costume. The
    // long-form text already exists in `docs/`, linked from the answers that need
    // it, so anything past this is a sign of restating a document here.
    for entry in ENTRIES {
        assert!(
            entry.answer(Locale::En).chars().count() < 400,
            "{} is {} characters: that belongs in docs/, not an answer",
            entry.id,
            entry.answer(Locale::En).chars().count()
        );
    }
}

#[test]
fn the_page_furniture_is_translated_rather_than_left_in_english() {
    // The page's own words went in hardcoded while every answer under them was
    // translated, so a French or German reader got an English heading above twelve
    // translated answers. That is worse than an untranslated page: it looks like the
    // translation is broken rather than absent.
    for locale in LOCALES {
        let chrome = super::faq_chrome(locale);
        for (field, value) in [
            ("heading", chrome.heading),
            ("intro", chrome.intro),
            ("contents_label", chrome.contents_label),
            ("contents_heading", chrome.contents_heading),
        ] {
            assert!(
                !value.trim().is_empty(),
                "the FAQ {field} is empty in {locale:?}"
            );
        }
    }
    // Every locale differs from English somewhere. "FAQ" is deliberately identical
    // everywhere -- it is an initialism -- so it is not part of this.
    let english = super::faq_chrome(Locale::En);
    for locale in [Locale::Fr, Locale::De, Locale::It] {
        let chrome = super::faq_chrome(locale);
        assert_ne!(
            chrome.heading, english.heading,
            "untranslated heading in {locale:?}"
        );
        assert_ne!(
            chrome.intro, english.intro,
            "untranslated intro in {locale:?}"
        );
        assert_ne!(
            chrome.contents_heading, english.contents_heading,
            "untranslated contents heading in {locale:?}"
        );
    }
}

#[test]
fn entries_declare_the_locales_they_carry() {
    for entry in ENTRIES {
        let declared: Vec<Locale> = entry.translations.iter().map(|(l, _, _)| *l).collect();
        for locale in LOCALES {
            assert!(
                declared.contains(&locale),
                "{} does not declare {locale:?}",
                entry.id
            );
        }
        let _: &FaqEntry = entry;
    }
}

/// `{name}` placeholders, in the order they appear.
fn placeholders(text: &str) -> Vec<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|tail| tail.split_once('}').map(|(name, _)| name))
        .collect()
}

#[test]
fn every_locale_answers_the_same_questions_with_the_same_placeholders() {
    // An English answer with a placeholder and a French one without renders as a
    // sentence with a hole in it, and nothing upstream notices: the page renders,
    // the JSON-LD parses, and the gate is green. The FAQ is four parallel tables
    // in one file, so this is checkable rather than a review problem.
    for entry in ENTRIES {
        let english_question = entry.question(Locale::En);
        let english_answer = entry.answer(Locale::En);
        for locale in LOCALES {
            assert_eq!(
                placeholders(entry.question(locale)),
                placeholders(english_question),
                "{}: the {locale:?} question has a different placeholder set",
                entry.id
            );
            assert_eq!(
                placeholders(entry.answer(locale)),
                placeholders(english_answer),
                "{}: the {locale:?} answer has a different placeholder set",
                entry.id
            );
        }
    }
}

#[test]
fn no_answer_carries_markup_the_page_would_print() {
    // The page renders an answer as plain text, so a backtick is shown as one.
    for entry in ENTRIES {
        for locale in LOCALES {
            assert!(
                !entry.question(locale).contains('`') && !entry.answer(locale).contains('`'),
                "{} has a literal backtick in {locale:?}",
                entry.id
            );
        }
    }
}

#[test]
fn the_answers_about_limits_and_privacy_say_what_the_code_does() {
    let answer = |id: &str| {
        ENTRIES
            .iter()
            .find(|entry| entry.id == id)
            .map_or("", |entry| entry.answer(Locale::En))
    };
    assert_eq!(
        answer("how-many-rows"),
        "Every row that matches, as long as the query service can send them within its time limit. When it cannot, a message says the result is incomplete. The counts above the table are computed from the rows in the table."
    );
    assert!(
        answer("does-anything-leave-my-browser").starts_with("Yes: what you search for."),
        "unexpected privacy answer"
    );
    assert!(
        answer("what-is-lotus").starts_with("LOTUS is an open collection"),
        "unexpected LOTUS intro answer"
    );
}

#[test]
fn faq_json_ld_is_valid_json_and_escapes_script_delimiters() {
    let raw = serde_json::to_string(&serde_json::json!({
        "text": "line1\nline2\r\t\x07\"\\</script>&"
    }))
    .unwrap_or_default();
    assert!(!raw.is_empty(), "json serialization must succeed");
    let escaped = crate::components::layout::structured_data::escape_for_script_element(&raw);
    assert!(
        !escaped.contains("</script") && !escaped.contains('<'),
        "script-safe JSON-LD escaping must neutralize closing script delimiters: {escaped}"
    );
    let parsed: Result<serde_json::Value, _> = serde_json::from_str(&escaped);
    assert_eq!(
        parsed
            .ok()
            .and_then(|v| v
                .get("text")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned))
            .as_deref(),
        Some("line1\nline2\r\t\x07\"\\</script>&"),
        "JSON roundtrip must recover the exact original string"
    );
}
