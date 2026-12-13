// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for pure SPARQL inspection and limit-stripping helpers.

use lotus_model::SearchCriteria;
use lotus_query::{
    all_compounds_including_untaxonomised_query, all_compounds_query, compounds_by_taxon_query,
    with_filters,
};
use lotus_query::{
    contains_taxon_qid, is_unnarrowed_query, needs_split_occurrences, strip_limit_clause,
};

#[test]
fn strip_limit_removes_trailing_limit() {
    let q = "SELECT ?s WHERE { ?s ?p ?o } LIMIT 500";
    assert_eq!(
        strip_limit_clause(q),
        "SELECT ?s WHERE { ?s ?p ?o }",
        "trailing LIMIT 500 must be stripped"
    );
}

#[test]
fn strip_limit_preserves_query_without_limit() {
    let q = "SELECT ?s WHERE { ?s ?p ?o }";
    assert_eq!(
        strip_limit_clause(q),
        "SELECT ?s WHERE { ?s ?p ?o }",
        "query without LIMIT must be returned unchanged"
    );
}

#[test]
fn strip_limit_preserves_inner_limit() {
    let q = "SELECT ?s WHERE { { SELECT ?s WHERE { ?s ?p ?o } LIMIT 10 } LIMIT 500";
    assert_eq!(
        strip_limit_clause(q),
        "SELECT ?s WHERE { { SELECT ?s WHERE { ?s ?p ?o } LIMIT 10 }",
        "only the outermost trailing LIMIT must be stripped"
    );
}

#[test]
fn strip_limit_handles_case_insensitive_and_newline() {
    assert_eq!(
        strip_limit_clause("SELECT ?s WHERE { ?s ?p ?o } limit 500"),
        "SELECT ?s WHERE { ?s ?p ?o }",
        "lowercase limit must be stripped"
    );
    assert_eq!(
        strip_limit_clause("SELECT ?s WHERE { ?s ?p ?o }\nLIMIT 500  "),
        "SELECT ?s WHERE { ?s ?p ?o }",
        "newline-preceded LIMIT with trailing whitespace must be stripped"
    );
}

#[test]
fn strip_limit_handles_boundary_and_non_trailing_cases() {
    assert_eq!(
        strip_limit_clause("LIMIT 10"),
        "",
        "LIMIT at index 0 must be recognized and stripped"
    );
    assert_eq!(
        strip_limit_clause("SELECT ?limit 10"),
        "SELECT ?limit 10",
        "LIMIT preceded by non-whitespace identifier char must not be stripped"
    );
    assert_eq!(
        strip_limit_clause("SELECT ?s WHERE {} LIMIT abc"),
        "SELECT ?s WHERE {} LIMIT abc",
        "non-numeric LIMIT argument must not be stripped"
    );
    assert_eq!(
        strip_limit_clause("SELECT ?s WHERE {} LIMIT 10 OFFSET 5"),
        "SELECT ?s WHERE {} LIMIT 10 OFFSET 5",
        "LIMIT followed by trailing OFFSET token must not be stripped"
    );
}

#[test]
fn contains_taxon_qid_checks_token_boundaries() {
    assert!(
        contains_taxon_qid("wd:Q756", "Q756"),
        "QID at end of query must match"
    );
    assert!(
        contains_taxon_qid("VALUES ?t { wd:Q7560 wd:Q756 }", "Q756"),
        "exact QID after a prefix collision must still match"
    );
    assert!(
        contains_taxon_qid("?t wdt:P171* wd:Q756.", "Q756"),
        "QID followed by punctuation must match"
    );
    assert!(
        !contains_taxon_qid("?t wdt:P171* wd:Q7560 .", "Q756"),
        "Q7560 must not match Q756"
    );
    assert!(
        !contains_taxon_qid("mywd:Q756", "Q756"),
        "prefixed namespace must not match wd:Q756"
    );
    assert!(
        !contains_taxon_qid("wd:Q756_foo", "Q756"),
        "identifier suffix must not match wd:Q756"
    );
    assert!(
        !contains_taxon_qid("wd:Q756", ""),
        "empty QID must never match"
    );
}

#[test]
fn is_unnarrowed_query_detects_each_narrowing_clause() {
    assert!(
        is_unnarrowed_query("SELECT * WHERE { ?c p:P703 ?s . }"),
        "plain occurrence query must be unnarrowed"
    );
    for (label, clause) in [
        (
            "idsm",
            "SERVICE idsm:wikidata { ?c idsm:substructure \"C\" }",
        ),
        ("compound_values", "VALUES ?c { wd:Q1 }"),
        ("reference_values", "VALUES ?r { wd:Q2 }"),
        ("formula", "FILTER(BOUND(?compound_formula))"),
        ("mass", "FILTER(?compound_mass >= 100)"),
        ("ref_date", "FILTER(BOUND(?ref_date))"),
    ] {
        let q = format!("SELECT * WHERE {{ {clause} }}");
        assert!(
            !is_unnarrowed_query(&q),
            "narrowing clause '{label}' must mark query as narrowed"
        );
    }
}

#[test]
fn needs_split_occurrences_only_for_unconstrained_and_broad_clades() {
    assert!(
        needs_split_occurrences(&all_compounds_query()),
        "wildcard * query must use split occurrences"
    );
    assert!(
        needs_split_occurrences(&all_compounds_including_untaxonomised_query()),
        "empty-taxon whole-graph query must use split occurrences"
    );
    assert!(
        needs_split_occurrences(&compounds_by_taxon_query("Q756")),
        "Plantae (Q756) must use split occurrences"
    );
    assert!(
        needs_split_occurrences(&compounds_by_taxon_query("Q21754")),
        "Gentianales (Q21754) must use split occurrences"
    );
    assert!(
        !needs_split_occurrences(&compounds_by_taxon_query("Q7560")),
        "Q7560 must not prefix-match Q756"
    );
    assert!(
        !needs_split_occurrences(&compounds_by_taxon_query("Q158572")),
        "species/genus/order searches like Gentiana lutea (Q158572) run in a single POST"
    );

    let mut filtered = SearchCriteria::up_to_year(2025);
    filtered.taxon = "Q756".to_string();
    filtered.mass_min = 100.0;
    filtered.mass_max = 250.0;
    let with_mass = with_filters(&compounds_by_taxon_query("Q756"), &filtered, 2025);
    assert!(
        !needs_split_occurrences(&with_mass),
        "narrowed Plantae search with mass filter runs in a single POST"
    );
}

#[test]
fn strip_limit_preserves_non_whitespace_glued_digits_after_limit() {
    let glued_alpha = "SELECT ?x WHERE { ?x ?p ?o } LIMITx10";
    assert_eq!(
        strip_limit_clause(glued_alpha),
        glued_alpha,
        "LIMITx10 must remain untouched"
    );
    let glued_digits = "SELECT ?x WHERE { ?x ?p ?o } LIMIT10";
    assert_eq!(
        strip_limit_clause(glued_digits),
        glued_digits,
        "LIMIT10 without whitespace must not be treated as a LIMIT clause"
    );
}
