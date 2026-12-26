// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

//! Every query this crate builds, and every rewrite of it, is valid SPARQL 1.1.
//!
//! The other suites pin what the text of a query says; this one pins that an
//! endpoint can read it at all. A rewrite that leaves an unbalanced brace or a
//! `BIND` to a variable already in scope passes a `contains` check and fails at
//! the endpoint, where the user sees it as a broken search.

#![allow(unused_crate_dependencies, clippy::panic)]

use lotus_model::{SearchCriteria, SmilesSearchType};
use lotus_query::{
    COMPOUND_TAXON_REFERENCE_QUERY, EXPORT_COMPOUNDS_QUERY, EXPORT_REFERENCES_QUERY,
    EXPORT_TAXA_QUERY, compound_inchikey_query, compound_inchikey_skeleton_query,
    compounds_by_taxon_query, counts_query, entity_dictionary_query, occurrences_query,
    reference_by_doi_query, reference_dictionary_query, structure_search_query, wdqs_fallback,
    with_filters,
};

fn assert_parses(label: &str, query: &str) {
    if let Err(err) = spargebra::SparqlParser::new().parse_query(query) {
        panic!("{label} is not valid SPARQL: {err}\n{query}");
    }
}

fn year_filtered(base: &str) -> String {
    let criteria = SearchCriteria {
        year_min: 2000,
        ..SearchCriteria::up_to_year(2020)
    };
    with_filters(base, &criteria, 2026)
}

fn queries() -> Vec<(&'static str, String)> {
    let base = compounds_by_taxon_query("Q16521");
    let filtered = year_filtered(&base);
    vec![
        ("taxon query", base.clone()),
        ("year-filtered taxon query", filtered.clone()),
        ("counts", counts_query(&filtered)),
        ("occurrences", occurrences_query(&filtered)),
        ("occurrences, no filter", occurrences_query(&base)),
        ("reference dictionary", reference_dictionary_query(&[1, 2])),
        ("entity dictionary", entity_dictionary_query(&[1, 2], &[3])),
        ("DOI lookup", reference_by_doi_query("10.1000/xyz")),
        (
            "substructure search",
            structure_search_query("c1ccccc1", SmilesSearchType::Substructure, 0.85, None),
        ),
        (
            "similarity search in a clade",
            structure_search_query("CCO", SmilesSearchType::Similarity, 0.85, Some("Q16521")),
        ),
        (
            "InChIKey lookup",
            compound_inchikey_query("BSYNRYMUTXBXSQ-UHFFFAOYSA-N"),
        ),
        (
            "InChIKey skeleton lookup",
            compound_inchikey_skeleton_query("BSYNRYMUTXBXSQ"),
        ),
        (
            "export compound-taxon-reference",
            COMPOUND_TAXON_REFERENCE_QUERY.to_owned(),
        ),
        ("export compounds", EXPORT_COMPOUNDS_QUERY.to_owned()),
        ("export taxa", EXPORT_TAXA_QUERY.to_owned()),
        ("export references", EXPORT_REFERENCES_QUERY.to_owned()),
    ]
}

#[test]
fn every_built_query_parses() {
    for (label, query) in queries() {
        assert_parses(label, &query);
    }
}

#[test]
fn every_wdqs_fallback_rewrite_parses() {
    for (label, query) in queries() {
        let (_, rewritten) = wdqs_fallback(&query);
        assert_parses(&format!("WDQS fallback of {label}"), &rewritten);
    }
}
