// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `identify`, in their own file.

use lotus_model::*;

#[test]
fn qids_arrive_in_four_shapes_and_leave_as_one() {
    for input in [
        "http://www.wikidata.org/entity/Q12345",
        "https://www.wikidata.org/entity/Q12345",
        "\"456\"^^<http://www.w3.org/2001/XMLSchema#integer>",
        "Q789",
        "456",
        "  Q1  ",
    ] {
        let out = normalize_qid(input);
        assert!(
            out.starts_with('Q') && out[1..].bytes().all(|b| b.is_ascii_digit()),
            "{input:?} produced {out:?}"
        );
    }
    assert_eq!(
        normalize_qid("http://www.wikidata.org/entity/Q12345"),
        "Q12345"
    );
    assert_eq!(
        normalize_qid("\"456\"^^<http://www.w3.org/2001/XMLSchema#integer>"),
        "Q456"
    );
    assert_eq!(
        normalize_qid("https://www.wikidata.org/entity/q12345"),
        "Q12345"
    );
    assert_eq!(normalize_qid("q16521"), "Q16521");
    assert_eq!(normalize_qid("456"), "Q456");
    assert_eq!(
        normalize_qid("\"<http://www.wikidata.org/entity/Q12345>\""),
        "Q12345"
    );
    assert_eq!(
        normalize_qid("<https://www.wikidata.org/entity/Q12345>"),
        "Q12345"
    );
}

#[test]
fn a_non_entity_yields_nothing() {
    // A property QID, a lexeme, a blank node and an empty cell are all
    // "no entity here" — the caller keys on the result directly.
    for input in [
        "P31",
        "L123",
        "_:b0",
        "",
        "   ",
        "Q",
        "http://example.org/Q1",
        "http://www.wikidata.org/entity/123",
    ] {
        assert_eq!(normalize_qid(input), "", "input {input:?}");
    }
}

#[test]
fn dois_are_prefixed_stripped_and_upper_cased() {
    assert_eq!(normalize_doi("10.1/a").as_deref(), Some("10.1/A"));
    assert_eq!(
        normalize_doi("https://doi.org/10.1/a").as_deref(),
        Some("10.1/A")
    );
    assert_eq!(
        normalize_doi("HTTPS://DOI.ORG/10.1000/ABC").as_deref(),
        Some("10.1000/ABC")
    );
    assert_eq!(normalize_doi("  10.1/B  ").as_deref(), Some("10.1/B"));
}

#[test]
fn a_doi_with_nothing_in_it_is_absent() {
    for input in ["", "   ", "https://doi.org/", "doi.org/"] {
        assert_eq!(normalize_doi(input), None, "input {input:?}");
    }
}

#[test]
fn doi_url_percent_encodes_rfc3987_disallowed_chars() {
    assert_eq!(
        lotus_model::doi_url("10.1000/xyz").as_deref(),
        Some("https://doi.org/10.1000/xyz")
    );
    assert_eq!(
        lotus_model::doi_url("https://dx.doi.org/10.1000/xyz").as_deref(),
        Some("https://doi.org/10.1000/xyz")
    );
    assert_eq!(
        lotus_model::doi_url(
            "10.1002/(SICI)1521-3773(19991102)38:21<3194::AID-ANIE3194>3.0.CO;2-2"
        )
        .as_deref(),
        Some(
            "https://doi.org/10.1002/(SICI)1521-3773(19991102)38:21%3C3194::AID-ANIE3194%3E3.0.CO;2-2"
        )
    );
    assert_eq!(
        lotus_model::doi_url(
            "10.1002/(SICI)1521-3951(199911)216:1<135::AID-PSSB135>3.0.CO;2-#"
        )
        .as_deref(),
        Some(
            "https://doi.org/10.1002/(SICI)1521-3951(199911)216:1%3C135::AID-PSSB135%3E3.0.CO;2-%23"
        )
    );
    assert_eq!(
        lotus_model::doi_url("10.1000/foo?bar").as_deref(),
        Some("https://doi.org/10.1000/foo%3Fbar")
    );
    assert_eq!(
        lotus_model::doi_url("10.1000/a[1]").as_deref(),
        Some("https://doi.org/10.1000/a%5B1%5D")
    );
    assert_eq!(lotus_model::doi_url("   "), None);
    assert_eq!(lotus_model::doi_url("https://doi.org/"), None);
}

#[test]
fn emptiness_is_measured_after_trimming() {
    assert_eq!(non_empty("  x "), Some("x"));
    assert_eq!(non_empty(""), None);
    assert_eq!(non_empty("  \t "), None);
}

#[test]
fn formula_subscripts_fold_all_ten_digits_to_ascii() {
    assert_eq!(
        normalize_formula_subscripts("C₀H₁N₂O₃P₄S₅F₆Cl₇Br₈I₉"),
        "C0H1N2O3P4S5F6Cl7Br8I9"
    );
    assert_eq!(normalize_formula_subscripts("C17H12O7"), "C17H12O7");
}

#[test]
fn normalize_doi_strips_doi_scheme_and_dx_resolver_prefixes() {
    assert_eq!(
        normalize_doi("doi:10.1000/xyz").as_deref(),
        Some("10.1000/XYZ"),
        "a doi: prefix must normalize cleanly"
    );
    assert_eq!(
        normalize_doi("DOI: 10.1000/xyz").as_deref(),
        Some("10.1000/XYZ"),
        "case-insensitive doi: prefix with whitespace must normalize"
    );
    assert_eq!(
        normalize_doi("https://dx.doi.org/10.1000/xyz").as_deref(),
        Some("10.1000/XYZ"),
        "legacy dx.doi.org resolver URLs must strip cleanly"
    );
    assert_eq!(
        normalize_doi("doi:   "),
        None,
        "a bare doi: prefix with no identifier has no DOI"
    );
}

#[test]
fn a_taxon_name_is_standardised_before_it_is_looked_up() {
    assert_eq!(standardize_taxon_name("gentiana_lutea"), "Gentiana lutea");
    assert_eq!(standardize_taxon_name("Gentiana_lutea"), "Gentiana lutea");
    assert_eq!(standardize_taxon_name("gentiana lutea"), "Gentiana lutea");
    assert_eq!(
        standardize_taxon_name("gentiana LUTEA"),
        "Gentiana LUTEA",
        "only the genus is recased"
    );
    assert_eq!(standardize_taxon_name("gentianella"), "Gentianella");
    assert_eq!(standardize_taxon_name(""), "");
    assert_eq!(standardize_taxon_name("   "), "");
    assert_eq!(standardize_taxon_name("_"), "");
    assert_eq!(
        standardize_taxon_name("voacanga africana"),
        "Voacanga africana"
    );
    assert_eq!(
        standardize_taxon_name("VOACANGA africana"),
        "Voacanga africana"
    );
    assert_eq!(
        standardize_taxon_name("__gentiana_lutea__"),
        "Gentiana lutea"
    );
}

#[test]
fn a_bare_qid_is_recognised_and_nothing_else_is() {
    assert!(is_qid("Q16521"));
    assert!(is_qid("q16521"), "a lower-case q is still a QID");
    assert!(!is_qid("Q"), "a lone Q is a search term, not an identifier");
    assert!(!is_qid("q"), "nor in lower case");
    assert!(!is_qid(""), "nor is an empty string");
    assert!(!is_qid("Q16521a"), "nor a QID with a suffix");
    assert!(!is_qid("P16521"), "a property is not an entity");
    assert!(!is_qid("Q-16521"), "nor a QID with a sign");
    assert!(!is_qid("Gentiana lutea"), "nor a name");
}

#[test]
fn escape_double_quoted_escapes_special_chars_and_preserves_plain_text() {
    assert_eq!(
        escape_double_quoted("plain ASCII 123"),
        "plain ASCII 123",
        "plain ASCII without specials must be unchanged"
    );
    assert_eq!(
        escape_double_quoted("a\\b\"c\nd\re\tf"),
        r#"a\\b\"c\nd\re\tf"#,
        "backslash, quote, newline, CR, and tab must be escaped"
    );
}

#[test]
fn sanitize_qid_trims_and_uppercases_valid_qids_only() {
    assert_eq!(sanitize_qid("  q158572 "), Some("Q158572".to_owned()));
    assert_eq!(sanitize_qid("Q21754"), Some("Q21754".to_owned()));
    assert_eq!(sanitize_qid("P703"), None);
    assert_eq!(sanitize_qid(""), None);
}

#[test]
fn qid_number_parses_numeric_suffix_and_places_invalid_last() {
    assert_eq!(qid_number("Q20"), 20);
    assert_eq!(qid_number("Q0"), 0);
    assert_eq!(qid_number("invalid"), u64::MAX);
    assert_eq!(qid_number("q20"), u64::MAX);
}
