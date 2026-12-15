// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Locale parity suite for `i18n::curation` across all four locales.

use super::*;

const LOCALES: [Locale; 4] = [Locale::En, Locale::Fr, Locale::De, Locale::It];

fn assert_clean_localized(label: &str, locale: Locale, text: &str) {
    assert!(
        !text.trim().is_empty(),
        "curation i18n `{label}` must be non-empty in {locale:?}"
    );
    assert!(
        !text.contains('{') && !text.contains('}'),
        "curation i18n `{label}` in {locale:?} has an unsubstituted placeholder: {text:?}"
    );
}

type StaticMsg = (&'static str, fn(Locale) -> &'static str);
type DynamicMsg = (&'static str, fn(Locale) -> String);

#[test]
fn all_static_curation_labels_are_populated_across_every_locale() {
    let static_fns: [StaticMsg; 50] = [
        ("heading_add_one_row", heading_add_one_row),
        ("heading_tsv_import", heading_tsv_import),
        ("heading_queued_rows", heading_queued_rows),
        ("heading_results", heading_results),
        ("heading_quickstatements", heading_quickstatements),
        (
            "heading_quickstatements_dependencies",
            heading_quickstatements_dependencies,
        ),
        ("placeholder_molecule_name", placeholder_molecule_name),
        ("placeholder_taxon_optional", placeholder_taxon_optional),
        ("placeholder_doi_optional", placeholder_doi_optional),
        ("button_add_row", button_add_row),
        ("button_load_example_rows", button_load_example_rows),
        ("button_append_tsv_rows", button_append_tsv_rows),
        (
            "button_generate_quickstatements",
            button_generate_quickstatements,
        ),
        ("button_generating", button_generating),
        ("button_remove", button_remove),
        ("col_name", col_name),
        ("col_action", col_action),
        ("col_original_smiles", col_original_smiles),
        ("col_canonical_smiles", col_canonical_smiles),
        ("col_isomeric_smiles", col_isomeric_smiles),
        ("col_exact_mass", col_exact_mass),
        ("col_status", col_status),
        ("label_new_item", label_new_item),
        ("hint_expected_tsv_headers", hint_expected_tsv_headers),
        ("hint_scroll_curation_results", hint_scroll_curation_results),
        ("msg_two_step_hint", msg_two_step_hint),
        ("button_second_pass", button_second_pass),
        ("msg_second_pass_running", msg_second_pass_running),
        ("msg_second_pass_done", msg_second_pass_done),
        ("msg_curation_rate_limited", msg_curation_rate_limited),
        (
            "curation_badge_prerequisite_pending",
            curation_badge_prerequisite_pending,
        ),
        ("curation_badge_mass_missing", curation_badge_mass_missing),
        (
            "curation_badge_second_pass_required",
            curation_badge_second_pass_required,
        ),
        ("curation_mass_warning_title", curation_mass_warning_title),
        ("msg_delay_advice", msg_delay_advice),
        ("curation_qs_dev_label", curation_qs_dev_label),
        ("curation_qs_dev_prereq_hint", curation_qs_dev_prereq_hint),
        ("curation_qs_dev_main_hint", curation_qs_dev_main_hint),
        (
            "curation_note_existing_complete",
            curation_note_existing_complete,
        ),
        (
            "curation_note_existing_updates",
            curation_note_existing_updates,
        ),
        ("curation_note_revised", curation_note_revised),
        ("curation_note_new_compound", curation_note_new_compound),
        (
            "curation_note_dependencies_pending",
            curation_note_dependencies_pending,
        ),
        ("curation_note_missing_doi", curation_note_missing_doi),
        ("view_switch_aria", view_switch_aria),
        ("view_label_explorer", view_label_explorer),
        ("view_label_network", view_label_network),
        ("view_label_curation_explorer", view_label_curation_explorer),
        ("view_label_draw", view_label_draw),
        ("curation_status_label_unknown", |loc| {
            curation_status_label(loc, "unexpected_key")
        }),
    ];

    for (name, f) in static_fns {
        for locale in LOCALES {
            assert_clean_localized(name, locale, f(locale));
        }
    }
}

#[test]
fn all_formatted_curation_messages_preserve_arguments_in_every_locale() {
    let no_arg_fns: [DynamicMsg; 7] = [
        ("msg_name_smiles_required", msg_name_smiles_required),
        ("msg_duplicate_row_skipped", msg_duplicate_row_skipped),
        ("msg_no_valid_tsv_rows", msg_no_valid_tsv_rows),
        ("msg_add_row_before_generate", msg_add_row_before_generate),
        ("msg_running_checks", msg_running_checks),
        ("msg_done_review_copy", msg_done_review_copy),
        ("msg_done_nothing_to_copy", msg_done_nothing_to_copy),
    ];

    for (name, f) in no_arg_fns {
        for locale in LOCALES {
            let rendered = f(locale);
            assert_clean_localized(name, locale, &rendered);
        }
    }

    for locale in LOCALES {
        for (name, rendered, expected_substr) in [
            (
                "msg_tsv_missing_column",
                msg_tsv_missing_column(locale, "smiles"),
                "smiles",
            ),
            (
                "msg_prerequisites_pending",
                msg_prerequisites_pending(locale, 3),
                "3",
            ),
            ("msg_rows_failed", msg_rows_failed(locale, 5), "5"),
            (
                "msg_second_pass_still_pending_count",
                msg_second_pass_still_pending_count(locale, 4),
                "4",
            ),
            (
                "curation_pending_taxon",
                curation_pending_taxon(locale, "Gentiana lutea"),
                "Gentiana lutea",
            ),
            (
                "curation_pending_reference",
                curation_pending_reference(locale, "10.1000/xyz"),
                "10.1000/xyz",
            ),
            (
                "msg_curation_failed",
                msg_curation_failed(locale, "timeout"),
                "timeout",
            ),
        ] {
            assert_clean_localized(name, locale, &rendered);
            assert!(
                rendered.contains(expected_substr),
                "curation `{name}` in {locale:?} dropped `{expected_substr}`: {rendered:?}"
            );
        }

        let tsv_done = msg_tsv_import_complete(locale, 5, 2);
        assert_clean_localized("msg_tsv_import_complete", locale, &tsv_done);
        assert!(
            tsv_done.contains('5') && tsv_done.contains('2'),
            "msg_tsv_import_complete in {locale:?} dropped counts: {tsv_done:?}"
        );

        let ex_done = msg_examples_loaded(locale, 7, 1);
        assert_clean_localized("msg_examples_loaded", locale, &ex_done);
        assert!(
            ex_done.contains('7') && ex_done.contains('1'),
            "msg_examples_loaded in {locale:?} dropped counts: {ex_done:?}"
        );

        let mut labels = std::collections::BTreeSet::new();
        for status_key in [
            "existing_complete",
            "existing_updates",
            "new_compound",
            "pending_dependencies",
            "not_checked",
            "error",
        ] {
            let label = curation_status_label(locale, status_key);
            assert_clean_localized(status_key, locale, label);
            assert!(
                labels.insert(label),
                "duplicate curation status label {label:?} in {locale:?}"
            );
        }
    }
}
