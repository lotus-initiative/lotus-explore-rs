// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for pure SPARQL inspection helpers.

use lotus_model::SearchCriteria;
use lotus_query::{
    all_compounds_including_untaxonomised_query, all_compounds_query, compounds_by_taxon_query,
    contains_taxon_qid, is_unnarrowed_query, needs_split_occurrences, with_filters,
};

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
