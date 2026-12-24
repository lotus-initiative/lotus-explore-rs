// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `build_query`, in their own file.

use super::*;
use lotus_model::SearchCriteria;
use lotus_model::SmilesSearchType;

/// The year the tests pin. The core has no clock, so the year is an argument.
const YEAR: u16 = 2026;

#[test]
fn empty_smiles_and_no_taxon_returns_all_compounds_query() {
    let crit = SearchCriteria::up_to_year(YEAR);
    let q = build_sparql_query(&ResolvedStructure::unresolved(""), &crit, None);
    assert_eq!(
        q,
        lotus_query::all_compounds_including_untaxonomised_query(),
        "an empty taxon box must include untaxonomised compounds"
    );
}

#[test]
fn a_reference_alone_requires_an_occurrence() {
    // A reference names occurrences. With occurrences optional, the `VALUES ?r`
    // the filter adds joins every compound that has none, so a reference-only
    // search returned the whole graph with that reference attached to it.
    let crit = SearchCriteria {
        reference: "Q108766178".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };
    let q = build_sparql_query(&ResolvedStructure::unresolved(""), &crit, None);
    assert_eq!(q, lotus_query::all_compounds_query());
}

#[test]
fn taxon_qid_only_generates_by_taxon_query() {
    let crit = SearchCriteria {
        taxon: "Gentiana lutea".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };
    let q = build_sparql_query(&ResolvedStructure::unresolved(""), &crit, Some("Q156598"));
    assert!(q.contains("Q156598"), "query must reference the taxon QID");
}

#[test]
fn wild_star_taxon_qid_generates_all_compounds_query() {
    let crit = SearchCriteria::up_to_year(YEAR);
    let q = build_sparql_query(&ResolvedStructure::unresolved(""), &crit, Some("*"));
    assert!(!q.contains("Q156598"), "wildcard must not filter by QID");
}

#[test]
fn a_structure_that_resolved_to_nothing_still_calls_the_service() {
    // The common case for a SMILES: not a compound Wikidata has. `Exact` then
    // means the same molecule, the only answer the service can give about a
    // structure.
    let crit = SearchCriteria {
        structure: "c1ccccc1".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };
    let q = build_sparql_query(&ResolvedStructure::unresolved("c1ccccc1"), &crit, None);
    assert!(q.contains("SERVICE"), "expected the structure service: {q}");
    assert!(
        q.contains(r#"sachem:cutoff "1"^^xsd:double"#),
        "exact means an identical fingerprint: {q}"
    );
}

#[test]
fn an_exact_search_of_a_resolved_compound_never_calls_the_service() {
    let crit = SearchCriteria {
        structure: "amarogentina".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };
    let resolved = ResolvedStructure {
        compounds: vec!["Q3613679".into()],
        compound: Some("Q3613679".into()),
        structure: "CC1=C2C(=CC=C1)C(=COC2=O)O".into(),
    };
    let q = build_sparql_query(&resolved, &crit, None);
    assert!(q.contains("VALUES ?c { wd:Q3613679 }"), "{q}");
    assert!(!q.contains("SERVICE"), "exact must not call it: {q}");
}

/// Every match the structure service returned is searched, not just the one
/// the notice names.
///
/// The bug this is about: `pick` took the first match, and for `C[C@H](O)CO` that
/// is the achiral `Q161495`, which has no occurrence in Wikidata, while
/// `Q27093218` -- the (R) form actually typed -- has six. Asking only the first
/// asked an arbitrary question.
#[test]
fn an_exact_search_asks_about_every_compound_the_structure_resolved_to() {
    let crit = SearchCriteria {
        structure: "C[C@H](O)CO".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };
    let resolved = ResolvedStructure {
        compounds: vec!["Q161495".into(), "Q27093218".into(), "Q27095160".into()],
        compound: Some("Q161495".into()),
        structure: "C[C@H](O)CO".into(),
    };
    let q = build_sparql_query(&resolved, &crit, None);
    for qid in ["Q161495", "Q27093218", "Q27095160"] {
        assert!(
            q.contains(&format!("wd:{qid}")),
            "{qid} is missing from: {q}"
        );
    }
    // One request, not one per candidate.
    assert_eq!(
        q.matches("VALUES ?c {").count(),
        2,
        "the seed list is emitted once per position in the query, not once \
         per compound"
    );
}

#[test]
fn a_substructure_search_of_a_resolved_compound_does_call_the_service() {
    // A question about *other* compounds, so it overrides the resolution: it needs
    // the service, and gets the compound's own structure, not the text that
    // named it.
    let crit = SearchCriteria {
        structure: "amarogentina".into(),
        structure_search: SmilesSearchType::Substructure,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let resolved = ResolvedStructure {
        compounds: Vec::new(),
        compound: Some("Q3613679".into()),
        structure: "CC1=C2C(=CC=C1)C(=COC2=O)O".into(),
    };
    let q = build_sparql_query(&resolved, &crit, None);
    assert!(q.contains("sachem:substructureSearch"), "{q}");
    assert!(
        q.contains("CC1=C2C(=CC=C1)C(=COC2=O)O"),
        "the compound's canonical SMILES is what is searched: {q}"
    );
}

#[test]
fn a_similarity_search_of_a_resolved_compound_carries_its_cutoff() {
    let crit = SearchCriteria {
        structure: "Q23118".into(),
        structure_search: SmilesSearchType::Similarity,
        structure_threshold: 0.9,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let resolved = ResolvedStructure {
        compounds: Vec::new(),
        compound: Some("Q23118".into()),
        structure: "CCN(CC)C(=O)C1=CN(C2=CC=CC=C12)C".into(),
    };
    let q = build_sparql_query(&resolved, &crit, None);
    assert!(q.contains("sachem:similarCompoundSearch"), "{q}");
    assert!(q.contains(r#"sachem:cutoff "0.9"^^xsd:double"#), "{q}");
}

#[test]
fn normalize_smiles_trims_plain_smiles() {
    assert_eq!(normalize_smiles("  CC=O  "), "CC=O");
}

#[test]
fn normalize_smiles_unifies_line_endings() {
    let raw = "CC\r\nCC";
    let got = normalize_smiles(raw);
    assert!(!got.contains('\r'), "carriage returns must be removed");
    assert!(got.contains('\n'), "newline must be present");
}

#[test]
fn normalize_smiles_preserves_molfile_block() {
    // A minimal V2000 molfile starts with 3 header lines followed by counts.
    let molfile = "\n\n\n  1  0  0  0  0  0  0  0  0  0999 V2000\n    0.0000    0.0000    0.0000 C   0  0  0  0  0  0\nM  END\n";
    let got = normalize_smiles(molfile);
    // Molfile content should NOT be stripped.
    assert!(got.contains("V2000"));
}

#[test]
fn the_wildcard_taxon_with_no_structure_is_exactly_the_all_compounds_query() {
    let crit = SearchCriteria::up_to_year(YEAR);
    assert_eq!(
        build_sparql_query(&ResolvedStructure::unresolved(""), &crit, Some("*")),
        lotus_query::all_compounds_query()
    );
    let unresolved_wildcard = SearchCriteria {
        taxon: " * ".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };
    assert_eq!(
        build_sparql_query(
            &ResolvedStructure::unresolved(""),
            &unresolved_wildcard,
            None
        ),
        lotus_query::all_compounds_query(),
        "an unresolved wildcard in criteria.taxon must still require an occurrence"
    );
}

#[test]
fn an_exact_search_filters_by_real_taxon_or_wildcard_and_keeps_empty_optional() {
    let crit = SearchCriteria {
        structure: "amarogentina".into(),
        ..SearchCriteria::up_to_year(YEAR)
    };
    let compounds = vec!["Q3613679".to_owned()];
    let resolved = ResolvedStructure {
        compounds: compounds.clone(),
        compound: Some("Q3613679".into()),
        structure: "CCO".into(),
    };
    let nomenclature = lotus_query::Nomenclature::from(&crit);

    assert_eq!(
        build_sparql_query(&resolved, &crit, None),
        lotus_query::exact_compounds_query(&compounds, None),
        "empty taxon and empty reference must leave occurrence optional"
    );
    assert_eq!(
        build_sparql_query(&resolved, &crit, Some("Q156598")),
        lotus_query::exact_compounds_query(&compounds, Some(("Q156598", &nomenclature)))
    );
    assert_eq!(
        build_sparql_query(&resolved, &crit, Some("*")),
        lotus_query::exact_compounds_query(&compounds, Some(("*", &nomenclature))),
        "wildcard taxon must require an occurrence in Exact mode without P171* closure"
    );

    let wildcard_text = SearchCriteria {
        taxon: " * ".into(),
        ..crit.clone()
    };
    assert_eq!(
        build_sparql_query(&resolved, &wildcard_text, None),
        lotus_query::exact_compounds_query(&compounds, Some(("*", &nomenclature))),
        "unresolved wildcard text must require an occurrence in Exact mode"
    );

    let with_ref = SearchCriteria {
        reference: "10.7554/eLife.70780".into(),
        ..crit
    };
    assert_eq!(
        build_sparql_query(&resolved, &with_ref, Some("*")),
        lotus_query::exact_compounds_query(&compounds, Some(("*", &nomenclature))),
        "exact compound + reference without named taxon must require an occurrence"
    );
}

#[test]
fn a_wildcard_taxon_substructure_search_requires_occurrence_without_biota_closure() {
    let crit = SearchCriteria {
        taxon: "*".into(),
        structure: "c1ccc2[nH]ccc2c1".into(),
        structure_search: SmilesSearchType::Substructure,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let q = build_sparql_query(
        &ResolvedStructure::unresolved("c1ccc2[nH]ccc2c1"),
        &crit,
        Some("*"),
    );
    assert!(
        q.contains("sachem:substructureSearch"),
        "expected substructure search:\n{q}"
    );
    assert!(
        q.contains("?c p:P703 ?statement_id .") && !q.contains("OPTIONAL {\n    ?c p:P703"),
        "wildcard taxon substructure search must require an occurrence:\n{q}"
    );
    assert!(
        !q.contains("Q2382443") && !q.contains("P171*"),
        "wildcard taxon must not rewrite to Biota P171* closure:\n{q}"
    );
}

#[test]
fn server_filters_are_the_query_crates_filters() {
    let crit = SearchCriteria {
        mass_min: 100.0,
        mass_max: 200.0,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let base = lotus_query::all_compounds_query();
    let filtered = apply_server_filters(&base, &crit, YEAR);
    assert_eq!(filtered, lotus_query::with_filters(&base, &crit, YEAR));
    assert_ne!(filtered, base, "a mass range adds a constraint");
}

#[test]
fn build_sparql_query_matches_lotus_search_across_the_matrix() {
    let taxa = [
        ("", None, None),
        ("*", Some("*"), None),
        (" * ", None, None),
        ("Q156598", Some("Q156598"), Some("Q156598")),
    ];
    let structures = [
        (
            "",
            SmilesSearchType::Exact,
            ResolvedStructure::unresolved(""),
            lotus_search::ResolvedInputs::default(),
        ),
        (
            "CCO",
            SmilesSearchType::Substructure,
            ResolvedStructure::unresolved("CCO"),
            lotus_search::ResolvedInputs::default(),
        ),
        (
            "amarogentina",
            SmilesSearchType::Exact,
            ResolvedStructure {
                compound: Some("Q3613679".into()),
                compounds: vec!["Q3613679".into()],
                structure: "CCO".into(),
            },
            lotus_search::ResolvedInputs {
                compounds: vec!["Q3613679".into()],
                smiles: Some("CCO".into()),
                ..lotus_search::ResolvedInputs::default()
            },
        ),
    ];
    let references = ["", "Q999"];

    for (taxon_input, web_qid, search_qid) in taxa {
        for (structure_input, mode, resolved, resolved_inputs) in &structures {
            for reference in references {
                let crit = SearchCriteria {
                    taxon: taxon_input.into(),
                    structure: (*structure_input).into(),
                    structure_search: *mode,
                    reference: reference.into(),
                    ..SearchCriteria::up_to_year(YEAR)
                };
                let web_query = apply_server_filters(
                    &build_sparql_query(resolved, &crit, web_qid),
                    &crit,
                    YEAR,
                );
                let search_query = lotus_search::build_execution_query_with(
                    &lotus_search::SearchRequest::new(crit, YEAR),
                    search_qid,
                    resolved_inputs,
                );
                assert_eq!(
                    web_query, search_query,
                    "web and lotus-search queries diverged for taxon={taxon_input:?} web_qid={web_qid:?} structure={structure_input:?} mode={mode:?} reference={reference:?}"
                );
            }
        }
    }
}
