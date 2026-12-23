// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `dto`, in their own file.

#![allow(clippy::expect_used)]

use super::*;

/// The year the tests pin, so "is this year bound in the future?" has one
/// answer rather than the answer the day the suite runs.
const YEAR: u16 = 2026;

#[test]
fn request_builder_keeps_large_formula_ranges() {
    let mut criteria = SearchCriteria {
        taxon: "*".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };
    criteria.formula_enabled = true;
    criteria.c_max = 300;
    criteria.h_max = 900;

    let request = SearchRequest::from_criteria(&criteria, 123, true, YEAR);
    assert_eq!(request.c_max, Some(300));
    assert_eq!(request.h_max, Some(900));
    assert_eq!(request.limit, Some(123));
    assert_eq!(request.include_counts, Some(true));
}

#[test]
fn request_builder_preserves_multiline_molfile_whitespace() {
    let criteria = SearchCriteria {
        taxon: "*".into(),
        structure: "\n  Mrv\n\n  0  0  0  0  0  0            999 V3000\nM  END\n".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };

    let request = SearchRequest::from_criteria(&criteria, 10, false, YEAR);
    let smiles = request.structure.expect("smiles payload");
    assert!(smiles.starts_with('\n'));
    assert!(smiles.contains("V3000"));
}

#[test]
fn request_builder_omits_the_year_bounds_when_no_year_filter_is_set() {
    let criteria = SearchCriteria {
        taxon: "*".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };

    let request = SearchRequest::from_criteria(&criteria, 10, false, YEAR);
    assert_eq!(request.year_min, None);
    assert_eq!(request.year_max, None);
}

#[test]
fn normalize_statement_strips_wikidata_prefix() {
    assert_eq!(
        normalize_statement(Some(
            "http://www.wikidata.org/entity/statement/S123".to_string()
        )),
        Some("S123".to_string())
    );
    assert_eq!(
        normalize_statement(Some("S124".to_string())),
        Some("S124".to_string())
    );
    assert_eq!(normalize_statement(Some("   ".to_string())), None);
}

#[test]
fn request_builder_sends_trimmed_text_fields_and_omits_blank_ones() {
    let filled = SearchCriteria {
        taxon: "  Gentiana lutea ".into(),
        reference: " 10.1000/xyz ".into(),
        formula_exact: " C15H10O5 ".into(),
        formula_enabled: true,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let request = SearchRequest::from_criteria(&filled, 10, false, YEAR);
    assert_eq!(request.taxon.as_deref(), Some("Gentiana lutea"));
    assert_eq!(request.reference.as_deref(), Some("10.1000/xyz"));
    assert_eq!(request.formula_exact.as_deref(), Some("C15H10O5"));

    let blank = SearchCriteria {
        taxon: "   ".into(),
        reference: " ".into(),
        formula_exact: "  ".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };
    let request = SearchRequest::from_criteria(&blank, 10, false, YEAR);
    assert_eq!(request.taxon, None);
    assert_eq!(request.reference, None);
    assert_eq!(request.formula_exact, None);
}

#[test]
fn request_builder_sends_a_threshold_only_for_a_similarity_search_with_a_structure() {
    let request_for = |structure: &str, structure_search| {
        let criteria = SearchCriteria {
            taxon: "*".into(),
            structure: structure.into(),
            structure_search,
            structure_threshold: 0.85,
            ..SearchCriteria::up_to_year(YEAR)
        };
        SearchRequest::from_criteria(&criteria, 10, false, YEAR).structure_threshold
    };

    assert_eq!(request_for("CCO", SmilesSearchType::Similarity), Some(0.85));
    assert_eq!(request_for("CCO", SmilesSearchType::Exact), None);
    assert_eq!(request_for("CCO", SmilesSearchType::Substructure), None);
    assert_eq!(request_for("  ", SmilesSearchType::Similarity), None);
}

#[test]
fn request_builder_serializes_disabled_taxon_nomenclature_switches_only() {
    let default_req =
        SearchRequest::from_criteria(&SearchCriteria::up_to_year(YEAR), 10, false, YEAR);
    assert_eq!(default_req.taxon_accepted_synonyms, None);
    assert_eq!(default_req.taxon_basionyms, None);
    assert_eq!(default_req.taxon_protonyms, None);
    assert_eq!(default_req.taxon_replacements, None);

    let mut narrowed = SearchCriteria::up_to_year(YEAR);
    narrowed.taxon_names.accepted_synonyms = false;
    narrowed.taxon_names.basionyms = false;
    narrowed.taxon_names.protonyms = false;
    narrowed.taxon_names.replacements = false;
    let narrowed_req = SearchRequest::from_criteria(&narrowed, 10, false, YEAR);
    assert_eq!(narrowed_req.taxon_accepted_synonyms, Some(false));
    assert_eq!(narrowed_req.taxon_basionyms, Some(false));
    assert_eq!(narrowed_req.taxon_protonyms, Some(false));
    assert_eq!(narrowed_req.taxon_replacements, Some(false));
}

/// A formula typed and then switched off is not a filter: the local query
/// builder and the URL codec both ignore it, and the server treats any
/// `formula_exact` it receives as switched on. So it must not be sent.
#[test]
fn a_switched_off_formula_is_not_sent() {
    let criteria = SearchCriteria {
        taxon: "Gentiana lutea".into(),
        formula_exact: "C6H6".into(),
        formula_enabled: false,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let request = SearchRequest::from_criteria(&criteria, 10, false, YEAR);
    assert_eq!(request.formula_exact, None);
}

#[test]
fn api_enums_convert_every_variant_into_domain_types() {
    assert_eq!(
        SmilesSearchType::from(ApiSmilesSearchType::Exact),
        SmilesSearchType::Exact
    );
    assert_eq!(
        SmilesSearchType::from(ApiSmilesSearchType::Substructure),
        SmilesSearchType::Substructure
    );
    assert_eq!(
        SmilesSearchType::from(ApiSmilesSearchType::Similarity),
        SmilesSearchType::Similarity
    );
    assert_eq!(
        ElementState::from(ApiElementState::Allowed),
        ElementState::Allowed
    );
    assert_eq!(
        ElementState::from(ApiElementState::Required),
        ElementState::Required
    );
    assert_eq!(
        ElementState::from(ApiElementState::Excluded),
        ElementState::Excluded
    );
}

#[test]
fn row_dto_converts_all_fields_into_compound_entry() {
    let dto = RowDto {
        compound_qid: "Q1".to_string(),
        name: "Quercetin".to_string(),
        inchikey: Some("REFJWTPEDVJJIY-UHFFFAOYSA-N".to_string()),
        smiles: Some("O=C1C(O)=C(c2ccc(O)c(O)c2)Oc2cc(O)cc(O)c12".to_string()),
        smiles_isomeric: false,
        mass: Some(302.24),
        formula: Some("C15H10O7".to_string()),
        taxon_qid: "Q42".to_string(),
        taxon_name: "Gentiana lutea".to_string(),
        reference_qid: "Q99".to_string(),
        ref_title: Some("A study".to_string()),
        ref_doi: Some("10.1000/test".to_string()),
        pub_year: Some(2024),
        statement: Some("http://www.wikidata.org/entity/statement/S123".to_string()),
    };

    let entry = CompoundEntry::from(dto);
    assert_eq!(entry.compound_qid.as_ref(), "Q1");
    assert_eq!(entry.name.as_ref(), "Quercetin");
    assert_eq!(
        entry.inchikey.as_deref(),
        Some("REFJWTPEDVJJIY-UHFFFAOYSA-N")
    );
    assert_eq!(
        entry.smiles.as_deref(),
        Some("O=C1C(O)=C(c2ccc(O)c(O)c2)Oc2cc(O)cc(O)c12")
    );
    assert_eq!(entry.mass, Some(302.24));
    assert_eq!(entry.formula.as_deref(), Some("C15H10O7"));
    assert_eq!(entry.taxon_qid.as_ref(), "Q42");
    assert_eq!(entry.taxon_name.as_ref(), "Gentiana lutea");
    assert_eq!(entry.reference_qid.as_ref(), "Q99");
    assert_eq!(entry.reference_node.as_ref(), "");
    assert_eq!(entry.ref_title.as_deref(), Some("A study"));
    assert_eq!(entry.ref_doi.as_deref(), Some("10.1000/test"));
    assert_eq!(entry.pub_year, Some(2024));
    assert_eq!(entry.statement.as_deref(), Some("S123"));
}

#[test]
fn search_request_omits_none_fields_when_serialized() {
    let criteria = SearchCriteria {
        taxon: "Gentiana".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };
    let request = SearchRequest::from_criteria(&criteria, 10, false, YEAR);
    let value = serde_json::to_value(&request).expect("valid JSON");
    let obj = value.as_object().expect("JSON object");
    assert_eq!(
        obj.get("taxon").and_then(serde_json::Value::as_str),
        Some("Gentiana")
    );
    assert!(
        !obj.contains_key("reference"),
        "None field must be omitted: {value}"
    );
    assert!(
        !obj.contains_key("structure"),
        "None field must be omitted: {value}"
    );
    assert!(
        !obj.contains_key("c_min"),
        "None field must be omitted: {value}"
    );
}

#[test]
fn request_builder_omits_mass_bounds_when_either_is_non_finite() {
    for (min, max) in [
        (f64::NAN, 500.0),
        (100.0, f64::INFINITY),
        (f64::NEG_INFINITY, f64::INFINITY),
    ] {
        let criteria = SearchCriteria {
            taxon: "*".into(),
            mass_min: min,
            mass_max: max,
            ..SearchCriteria::up_to_year(YEAR)
        };
        let req = SearchRequest::from_criteria(&criteria, 10, false, YEAR);
        assert_eq!(req.mass_min, None, "non-finite bound must omit mass_min");
        assert_eq!(req.mass_max, None, "non-finite bound must omit mass_max");
    }
    let valid = SearchCriteria {
        taxon: "*".into(),
        mass_min: 100.0,
        mass_max: 500.0,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let req = SearchRequest::from_criteria(&valid, 10, false, YEAR);
    assert_eq!(req.mass_min, Some(100.0));
    assert_eq!(req.mass_max, Some(500.0));
}
