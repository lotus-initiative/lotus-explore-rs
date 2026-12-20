// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//!
//! Structure search, as SPARQL.
//!
//! A structure search without a taxon keeps its occurrences optional, and with a
//! taxon requires them. Similarity and substructure ask the service for different
//! things, and the query has to say which.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a test that fails on a bad fixture is reporting, not panicking"
)]
use lotus_model::SmilesSearchType;
use lotus_query::{
    Nomenclature, all_compounds_query, compounds_by_taxon_query, escape_structure_literal,
    exact_compound_query, structure_search_query, structure_search_query_with,
};

#[test]
fn a_structure_search_without_a_taxon_keeps_optional_occurrences() {
    // Structure search is how a compound with no occurrence data is found in
    // the first place, so requiring a taxon would hide exactly those.
    let query = structure_search_query("CCO", SmilesSearchType::Substructure, 0.8, None);
    assert!(query.contains("SERVICE idsm:wikidata"));
    assert!(query.contains("sachem:substructureSearch"));
    assert!(query.contains("OPTIONAL {"));
    assert!(query.contains("?c p:P703 ?statement_id ."));
    assert!(!query.contains("P171*"), "no taxon to filter on");
    // The service must be in the body, or nothing is searched at all.
    assert!(query.contains("WHERE {"), "the query has a WHERE block");
}

#[test]
fn a_structure_search_with_a_taxon_requires_the_occurrence() {
    let query = structure_search_query_with(
        "CCO",
        SmilesSearchType::Substructure,
        0.8,
        Some("Q16521"),
        &Nomenclature::ALL_OFF,
    );
    assert!(
        query.contains("SELECT DISTINCT ?c"),
        "the service is pre-filtered"
    );
    assert!(query.contains("?t (wdt:P171*) wd:Q16521 ."));
    assert!(
        !query.contains("OPTIONAL {\n    ?c p:P703"),
        "a match outside the taxon must not come back"
    );
}

#[test]
fn a_structure_search_with_wildcard_taxon_requires_occurrence_without_biota_closure() {
    let query = structure_search_query_with(
        "c1ccc2[nH]ccc2c1",
        SmilesSearchType::Substructure,
        0.8,
        Some("*"),
        &Nomenclature::ALL_ON,
    );
    assert!(
        query.contains("SELECT DISTINCT ?c"),
        "the service is pre-filtered:\n{query}"
    );
    assert!(
        query.contains("?c p:P703 ?statement_id ."),
        "wildcard taxon requires recorded occurrences:\n{query}"
    );
    assert!(
        !query.contains("OPTIONAL {\n    ?c p:P703"),
        "wildcard taxon must not leave occurrences optional:\n{query}"
    );
    assert!(
        query.contains("FILTER(?_stmt_rank != wikibase:DeprecatedRank)"),
        "deprecated P703 statements must be excluded:\n{query}"
    );
    assert!(
        !query.contains("Q2382443") && !query.contains("P171*"),
        "wildcard taxon must not expand a Biota P171* closure:\n{query}"
    );
}

#[test]
fn similarity_and_substructure_ask_the_service_for_different_things() {
    let sim = structure_search_query("CCO", SmilesSearchType::Similarity, 0.75, None);
    assert!(sim.contains("sachem:similarCompoundSearch"));
    assert!(sim.contains(r#"sachem:cutoff "0.75"^^xsd:double"#));
    assert!(!sim.contains("scoredSubstructureSearch"));

    let sub = structure_search_query("CCO", SmilesSearchType::Substructure, 0.75, None);
    assert!(sub.contains("sachem:substructureSearch"));
    assert!(
        !sub.contains("sachem:cutoff"),
        "a cutoff means nothing to substructure search"
    );
}

#[test]
fn a_multiline_structure_uses_the_scored_service() {
    const MOLFILE: &str = "\n\n\n  1  0  0  0  0  0  0  0  0  0999 V2000\n    0.0000    0.0000    0.0000 C   0  0  0  0  0  0\nM  END\n";
    let query = structure_search_query(MOLFILE, SmilesSearchType::Substructure, 0.8, None);
    assert!(query.contains("sachem:scoredSubstructureSearch"));
    assert!(query.contains("sachem:searchMode sachem:substructureSearch"));
    assert!(query.contains("sachem:topn \"-1\"^^xsd:integer"));
    assert!(
        query.contains("'''"),
        "a multi-line literal needs triple quotes"
    );
}

#[test]
fn a_structure_is_escaped_before_it_reaches_the_query() {
    let query = structure_search_query(r#"C"C"#, SmilesSearchType::Substructure, 0.8, None);
    assert!(query.contains(r#"sachem:query "C\"C""#));
}

#[test]
fn a_multi_line_smiles_is_triple_quoted() {
    // The other case where the right side holds and the left does not: SMILES
    // written across lines, which is how a reaction or a pasted structure
    // arrives. A newline inside a double-quoted literal is not a newline.
    assert_eq!(
        escape_structure_literal("CCO\n.O"),
        "'''CCO
.O'''"
    );
}

#[test]
fn a_single_line_smiles_is_double_quoted_with_escapes() {
    assert_eq!(escape_structure_literal("  CCO  "), r#""CCO""#);
    assert_eq!(escape_structure_literal(r#"a"b"#), r#""a\"b""#);
    assert_eq!(escape_structure_literal(r"a\b"), r#""a\\b""#);
}

#[test]
fn a_triple_quote_in_a_molfile_cannot_end_the_literal() {
    // A molfile goes into a `'''…'''` literal because it spans lines, and the
    // escape only handled `"` and `\`. A `'''` inside the payload therefore closed
    // the literal early and everything after it became query text: an uploaded
    // molfile could append its own triples to the `SERVICE` block.
    //
    // Pinned here because the escape is one function shared by every structure
    // search, and the failure is silent -- the endpoint answers with a different
    // result set rather than an error.
    let payload = "mol\n''' . } UNION { ?c wdt:P235 ?injected . }\nEND\n";
    let query = structure_search_query(payload, SmilesSearchType::Substructure, 0.8, None);

    let literal = query
        .split_once("sachem:query ")
        .map(|(_, rest)| rest)
        .expect("the structure is sent as a sachem query literal");
    let body = literal
        .strip_prefix("'''")
        .and_then(|rest| rest.split_once("''';"))
        .map(|(body, _)| body)
        .expect("a molfile literal is triple-quoted and terminated by `''';`");
    assert!(
        !body.contains("'''"),
        "a `'''` inside the payload must be escaped, not close the literal:\n{query}"
    );
    // The clause text surviving in the body is fine -- it is data now, inside the
    // literal. What must not happen is a *second* `'''`, which would be a real
    // terminator, and the assertion above is what rules that out.
    assert!(
        body.contains(r"\'\'\'"),
        "the apostrophes must be backslash-escaped in place:\n{query}"
    );
}

#[test]
fn a_single_line_smiles_substructure_search_uses_the_cheap_service() {
    // The `Substructure if is_multiline` arm exists because a molfile has to go
    // through the scored search, which understands atom mapping, while a SMILES
    // does not. With the guard forced true, every SMILES substructure search
    // takes the expensive path and asks for scores the caller never reads.
    let smiles = structure_search_query("CCO", SmilesSearchType::Substructure, 0.8, None);
    assert!(
        !smiles.contains("scoredSubstructureSearch"),
        "a single-line SMILES should use the plain substructure service"
    );
    assert!(smiles.contains("sachem:substructureSearch"));

    // The same search with a molfile does need the scored path, which is the
    // half of the guard that distinguishes it from the arm above.
    let molfile = structure_search_query(
        "ethanol\n  0  0  0  0  0  0  0  0  0  0999 V2000\nM  END",
        SmilesSearchType::Substructure,
        0.8,
        None,
    );
    assert!(
        molfile.contains("scoredSubstructureSearch"),
        "a molfile substructure search needs the scored path"
    );
}

#[test]
fn a_compound_query_never_touches_the_structure_service() {
    // The whole point of the identity path. Substructure and similarity both have
    // to load a substructure index and score every candidate in it; an identity
    // question is an index scan for one item.
    let query = exact_compound_query("Q18216", None);
    assert!(
        !query.contains("SERVICE"),
        "exact must not call IDSM:\n{query}"
    );
    assert!(
        !query.contains("sachem"),
        "exact must not call IDSM:\n{query}"
    );
}

#[test]
fn exact_compound_search_fetches_canonical_smiles_without_requiring_an_occurrence() {
    for taxon in [None, Some(("Q257106", &Nomenclature::ALL_OFF))] {
        let query = exact_compound_query("Q18216", taxon);
        assert_eq!(
            query
                .matches("OPTIONAL { ?c wdt:P233 ?compound_smiles_conn. }")
                .count(),
            1,
            "canonical SMILES must be fetched independently of the occurrence: {query}"
        );
        assert!(
            !lotus_query::counts_query(&query).contains("wdt:P233"),
            "display-only SMILES must not change counts"
        );
        assert!(
            !lotus_query::occurrences_query(&query).contains("wdt:P233"),
            "occurrence streaming must not fetch display-only SMILES"
        );
    }
}

#[test]
fn a_compound_identity_query_seeds_on_the_compound_it_was_given() {
    let query = exact_compound_query("Q18216", None);
    assert!(query.contains("VALUES ?c { wd:Q18216 }"), "{query}");
    assert!(
        !query.contains("wdt:P235 ?compound_inchikey ;"),
        "the seed replaces the index scan, it does not join it:\n{query}"
    );
}

#[test]
fn a_compound_identity_query_keeps_occurrences_optional() {
    // A compound with no occurrence data is exactly what a name search is
    // looking for, so requiring one would hide the thing that was asked for.
    let query = exact_compound_query("Q18216", None);
    assert!(query.contains("OPTIONAL {"), "{query}");
    assert!(
        !query.contains("?c p:P703 ?statement_id .\n          ?statement_id ps:P703"),
        "the occurrence triple must not be required:\n{query}"
    );
}

#[test]
fn the_optional_occurrences_are_planned_apart_from_the_seed() {
    // A performance contract; the shape is the only part visible here.
    //
    // The occurrence chain costs 0.1s alone on this endpoint and 4.3s inside a bare
    // `OPTIONAL` -- measured on Q3613679, 20 rows either way. The `OPTIONAL` is the cost, not
    // the patterns, so the block sits in its own subquery to hand the planner a left side of
    // known size.
    //
    // The repeated `VALUES` inside that subquery is what makes it work, and what looks
    // redundant: without it the subquery inherits `?c` from the enclosing scope, the planner is
    // back where it started, and the twenty-fold cost returns -- verified by removing it.
    let query = exact_compound_query("Q18216", None);
    let occurrences_at = query.find("?c p:P703 ?statement_id").unwrap_or_else(|| {
        panic!("the occurrence chain should still be there:\n{query}");
    });
    let before = &query[..occurrences_at];
    assert!(
        before.rfind("VALUES ?c { wd:Q18216 }").is_some(),
        "the seed has to be repeated inside the block, or the slow plan returns:\n{query}"
    );
    assert!(
        before.rfind("{ SELECT * WHERE {").is_some(),
        "the occurrence block has to be planned as its own subquery:\n{query}"
    );
}

#[test]
fn a_compound_identity_query_inside_a_taxon_still_follows_the_nomenclature() {
    let query = exact_compound_query("Q18216", Some(("Q156598", &Nomenclature::ALL_ON)));
    assert!(query.contains("VALUES ?c { wd:Q18216 }"));
    assert!(query.contains("wdt:P225 ?taxon_name"));
    assert!(
        query.contains("{ VALUES ?root { wd:Q156598 } }"),
        "the taxon's closure is still expanded:\n{query}"
    );
}

#[test]
fn the_taxon_and_all_compounds_queries_are_unchanged_by_the_exact_seed() {
    // The compound seed is an addition, not a rewrite: with none of them the two
    // queries are byte-for-byte what they were.
    let all = all_compounds_query();
    assert!(all.contains("?c wdt:P235 ?compound_inchikey ."));
    assert!(all.contains("?c p:P703 ?statement_id ."));
    assert!(all.contains("?t wdt:P225 ?taxon_name"));
    let by_taxon = compounds_by_taxon_query("Q156598");
    assert!(
        by_taxon.contains("{ VALUES ?root { wd:Q156598 } }"),
        "taxon closure missing"
    );
}

#[test]
fn non_finite_or_out_of_range_similarity_threshold_clamps_to_default() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.5, 1.5] {
        let query = structure_search_query("CCO", SmilesSearchType::Similarity, bad, None);
        assert!(
            !query.contains("NaN")
                && !query.contains("\"inf")
                && !query.contains("\"-inf")
                && query.contains(&format!(
                    "sachem:cutoff \"{}\"^^xsd:double",
                    lotus_model::DEFAULT_STRUCTURE_THRESHOLD
                )),
            "similarity cutoff for {bad} must fall back to default threshold: {query}"
        );
    }
}

#[test]
fn the_structure_service_is_called_once_whatever_the_mode_and_scope() {
    const MOLFILE: &str = "\n\n\n  1  0  0  0  0  0  0  0  0  0999 V2000\n    0.0000    0.0000    0.0000 C   0  0  0  0  0  0\nM  END\n";
    for structure in ["c1ccccc1", MOLFILE] {
        for mode in [
            SmilesSearchType::Exact,
            SmilesSearchType::Substructure,
            SmilesSearchType::Similarity,
        ] {
            for taxon in [None, Some("Q158572"), Some("*")] {
                let query = structure_search_query(structure, mode, 0.85, taxon);
                assert_eq!(
                    query.matches("SERVICE idsm:wikidata").count(),
                    1,
                    "{mode:?} with taxon {taxon:?} must call the service once:\n{query}"
                );
            }
        }
    }
}

#[test]
fn a_smiles_and_a_molfile_are_matched_by_the_same_rules() {
    const MOLFILE: &str = "\n\n\n  1  0  0  0  0  0  0  0  0  0999 V2000\n    0.0000    0.0000    0.0000 C   0  0  0  0  0  0\nM  END\n";
    let rules = |query: &str| -> Vec<String> {
        query
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("sachem:") && line.ends_with([';', 'r']))
            .filter(|line| !line.starts_with("sachem:query"))
            .map(str::to_owned)
            .collect()
    };
    let smiles = structure_search_query("c1ccccc1", SmilesSearchType::Substructure, 0.85, None);
    let molfile = structure_search_query(MOLFILE, SmilesSearchType::Substructure, 0.85, None);
    assert!(rules(&smiles).contains(&"sachem:stereoMode sachem:ignoreStereo;".to_owned()));
    assert_eq!(rules(&smiles), rules(&molfile));
}
