// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Structural rules every generated query must satisfy, checked over *all* of them.
//!
//! The other contract modules assert what a given query should contain; this asserts properties
//! of every query the crate can generate, because the defect that shipped was not specific to
//! one builder.
//!
//! ## Why this exists
//!
//! `FILTER(BOUND(?ref))` was added inside three `OPTIONAL`s to stop an unbound `?r`
//! becoming a fresh variable. It blanked every reference title, DOI and date in the product
//! and nothing caught it: the query still ran and returned the same *number* of rows, the
//! affected columns are optional so an empty cell is indistinguishable from a reference with
//! genuinely no metadata, and the commit introducing it was fixing a real 54,116,026-row
//! scan and verified its change by row count.
//!
//! The cause is a scoping rule that is easy to state and easy to forget: **a `FILTER` inside
//! an `OPTIONAL` is evaluated against that `OPTIONAL`'s own solutions, before the join with
//! the left side.** A variable bound only outside is unbound inside, `BOUND` of it is false,
//! and the `OPTIONAL` rejects everything. Measured: 87 rows carried a title before the guard,
//! 0 after.
//!
//! None of that is visible in a row count, so it is checked here instead: lexical properties
//! of the query text, the only place the rule is observable without an endpoint.

use super::common::group_at;
use lotus_model::SmilesSearchType;
use lotus_query::{
    Nomenclature, all_compounds_including_untaxonomised_query, all_compounds_query,
    compounds_by_taxon_query, exact_compound_query, structure_search_query,
};

/// Every query shape the crate can build, with a label for the failure message.
///
/// The matrix deliberately spans the axes that change the query's structure:
/// taxon present or absent (which decides whether the occurrence block is
/// required or optional), taxon concrete or wildcard, structure present or
/// absent, and the reference layer on or off. A rule checked against one shape
/// is a rule that only holds for that shape.
fn every_shape() -> Vec<(String, String)> {
    let nomen = Nomenclature::default();
    vec![
        ("taxon, concrete".into(), compounds_by_taxon_query("Q21754")),
        ("taxon, wildcard".into(), all_compounds_query()),
        (
            "no taxon, untaxonomised".into(),
            all_compounds_including_untaxonomised_query(),
        ),
        (
            "taxon + structure".into(),
            structure_search_query(
                "c1ccccc1",
                SmilesSearchType::Similarity,
                0.4,
                Some("Q21754"),
            ),
        ),
        (
            "wildcard taxon + structure".into(),
            structure_search_query("c1ccccc1", SmilesSearchType::Similarity, 0.4, Some("*")),
        ),
        (
            "structure only".into(),
            structure_search_query("c1ccccc1", SmilesSearchType::Substructure, 0.4, None),
        ),
        (
            "exact compound + taxon".into(),
            exact_compound_query("Q153", Some(("Q21754", &nomen))),
        ),
        ("exact compound".into(), exact_compound_query("Q153", None)),
    ]
}

/// Every `OPTIONAL { ... }` group in the query.
fn optionals(query: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = query;
    while let Some(at) = rest.find("OPTIONAL") {
        let after = &rest[at..];
        if let Some(brace) = after.find('{')
            && let Some(group) = group_at(after, brace)
        {
            found.push(group);
        }
        rest = &rest[at + "OPTIONAL".len()..];
    }
    found
}

/// Variables a `FILTER(BOUND(?x))` inside `group` refers to.
fn bound_tests(group: &str) -> Vec<String> {
    let mut vars = Vec::new();
    let mut rest = group;
    while let Some(at) = rest.find("BOUND(") {
        let tail = &rest[at + "BOUND(".len()..];
        if let Some(close) = tail.find(')') {
            let name = tail[..close].trim();
            if name.starts_with('?') {
                vars.push(name.to_string());
            }
        }
        rest = &rest[at + "BOUND(".len()..];
    }
    vars
}

/// True when `var` is bound by a triple pattern *within* `group`.
///
/// A `?subject predicate ?object` pattern. Deliberately conservative: a variable
/// only counts as bound if it appears in subject or object position of a pattern
/// inside the group, which is the only case where the value exists when the
/// `FILTER` is evaluated.
fn bound_within(group: &str, var: &str) -> bool {
    for line in group.lines() {
        let line = line.trim();
        // Skip the FILTER itself and anything that is not a triple pattern.
        if line.is_empty() || line.starts_with("FILTER") || line.starts_with('}') {
            continue;
        }
        // Strip a trailing `.` and split on whitespace. Enough for the shapes
        // this crate emits, and a false negative only makes the rule stricter.
        let pattern = line.trim_end_matches(['.', '}', ' ']);
        let mut parts = pattern.split_whitespace();
        let (Some(subject), Some(_predicate)) = (parts.next(), parts.next()) else {
            continue;
        };
        if subject == var {
            return true;
        }
        if parts.any(|object| object == var) {
            return true;
        }
    }
    false
}

/// A `BOUND` inside an `OPTIONAL` must be about a variable that group can see.
///
/// This is the rule that was broken. Asserted over every shape so the next
/// builder to reach for `FILTER(BOUND(...))` inside an `OPTIONAL` finds out here.
#[test]
fn no_optional_guards_on_a_variable_it_cannot_see() {
    for (label, query) in every_shape() {
        for group in optionals(&query) {
            for var in bound_tests(group) {
                assert!(
                    bound_within(group, &var),
                    "{label}: OPTIONAL {{ ... FILTER(BOUND({var})) }} tests a variable \
                     the OPTIONAL cannot bind. A FILTER inside an OPTIONAL is evaluated \
                     against that OPTIONAL's own solutions, before the join, so {var} is \
                     unbound there and the guard rejects every row -- silently emptying \
                     the column rather than erroring. Bind it in the enclosing scope and \
                     pass it through (as ?_ref_source does), or move the guard out."
                );
            }
        }
    }
}

/// The reference metadata must reach the endpoint through the sentinel.
///
/// Without `?_ref_source` an unbound `?r` becomes a fresh variable and the
/// `OPTIONAL` enumerates every reference in Wikidata. That was measured at
/// 54,116,026 rows for one compound with no occurrences.
#[test]
fn reference_metadata_goes_through_the_sentinel() {
    for (label, query) in every_shape() {
        if !query.contains("wdt:P1476") {
            continue;
        }
        assert!(
            query.contains("BIND(COALESCE(?r, wd:Q0) AS ?_ref_source)"),
            "{label}: reference metadata without the sentinel"
        );
        for predicate in ["P1476", "P356", "P577"] {
            assert!(
                !query.contains(&format!("OPTIONAL {{ ?r wdt:{predicate}")),
                "{label}: {predicate} still reads ?r directly, so an unbound ?r is fresh"
            );
        }
    }
}

/// The count query must not pay for what it does not report.
///
/// `counts_query` strips the metadata block by string match on the constant. If a
/// future edit moves a pattern outside that constant, the count query keeps it and
/// a `COUNT` pays for a scan it cannot afford -- the exact failure the sentinel
/// exists to prevent.
#[test]
fn the_count_query_carries_no_reference_or_compound_metadata() {
    for (label, query) in every_shape() {
        let counts = lotus_query::counts_query(&query);
        let occurrences = lotus_query::occurrences_query(&query);
        for needle in ["P1476", "P356", "_ref_source", "P233", "P2017", "P2067"] {
            assert!(
                !counts.contains(needle),
                "{label}: counts_query kept `{needle}`; the strip is a string match, so \
                 anything guarding or fetching that column has to live inside the constant"
            );
            assert!(
                !occurrences.contains(needle),
                "{label}: occurrences_query kept `{needle}`; occurrence streaming must not \
                 join display-only metadata"
            );
        }

        // `P577` may reappear only as the year filter's binding, never as a fetch.
        assert_eq!(
            counts.contains("wdt:P577"),
            counts.contains("FILTER(BOUND(?ref_date)"),
            "{label}: P577 must be present exactly when a year filter needs ?ref_date \
             bound. Without the rebinding the filter references an unbound variable, \
             every solution is filtered out, and every count reads zero."
        );
    }
}

/// `?ref_node` must be projected, and must not be shown.
///
/// Dropped once on the grounds that nothing read it, wrong on both counts. It is the
/// reference *node* -- `prov:wasDerivedFrom` -- not the publication `?ref_qid` names via
/// `pr:P248`; the `CONSTRUCT` template emits `?statement_id prov:wasDerivedFrom ?ref_node`, so the
/// provenance graph needs it. And it belongs in the parsed row even though no reader-facing
/// column shows it.
///
/// Dropping it is easy to do by accident and invisible when it happens: the query still runs,
/// the row count is unchanged, and the loss surfaces only in a Turtle export or in anything
/// rebuilding the provenance graph. Hence both halves are pinned -- projected for the
/// machine, absent from the human-facing columns.
#[test]
fn the_reference_node_is_projected_but_not_shown() {
    for (label, _query) in every_shape() {
        assert!(
            lotus_query::SELECT_COLUMNS.contains(&"ref_node"),
            "{label}: SELECT_COLUMNS dropped `ref_node`; it is the reference node, \
             not the publication, and the CONSTRUCT template needs it"
        );
    }

    let select = compounds_by_taxon_query("Q21754");
    // It must NOT go through the STRAFTER/xsd:integer treatment. A reference
    // node is `http://www.wikidata.org/reference/<64 hex>`, not a `Q<digits>`,
    // so that cast is a type error on *every* row -- which QLever reports as an
    // unbound cell rather than a failed query, so the column would look present
    // and be empty everywhere. Silent, and total.
    assert!(
        !select.contains("xsd:integer(STRAFTER(STR(?ref_node)"),
        "`?ref_node` is a reference-node URI, not a QID; casting it empties the column \
         on every row without failing the query"
    );
    // Reference-node and statement URIs are projected directly without STRAFTER
    // so QLever does not allocate millions of dynamic LocalVocab strings; only
    // QID columns use `xsd:integer(STRAFTER(STR(?x), "Q"))`, which produces inline
    // 64-bit `Datatype::Int` values inside QLever's `ValueId`.
    assert!(
        !select.contains("STRAFTER(STR(?ref_node)"),
        "reference-node URIs must not force server-side LocalVocab string allocations: {select}"
    );
    assert!(
        !select.contains("STRAFTER(STR(?statement_id)"),
        "statement URIs must not force server-side LocalVocab string allocations: {select}"
    );
    assert!(
        !select.contains("SUBSTR("),
        "projection must not force server-side SUBSTR string allocations: {select}"
    );
    assert!(
        lotus_query::SELECT_COLUMNS.contains(&"ref_node"),
        "the reference node column must be present in SELECT_COLUMNS"
    );
}

/// Every shape must say what makes `?compound` a chemical entity.
///
/// `P703` is not specific to metabolites: Wikidata uses it for genes and proteins
/// too. A taxon search with no compound test returned `Q21629845` — a
/// protein-coding gene for an oxidoreductase subunit — beside the metabolites,
/// with nothing in the row to say which it was. The `P235` `InChIKey` is the
/// discriminator: that gene has neither `P235` nor `P233`, a metabolite has both.
#[test]
fn every_shape_requires_the_compound_to_be_a_chemical_entity() {
    for (label, query) in every_shape() {
        assert!(
            query.contains("wdt:P235 ?compound_inchikey"),
            "{label}: no InChIKey requirement, so genes with a `found in taxon` \\
             statement are returned as compounds"
        );
        // It has to be required, not merely present somewhere: inside an OPTIONAL
        // it excludes nothing, which is the mistake the first attempt made.
        let mut required_only = query.clone();
        for group in optionals(&query) {
            required_only = required_only.replacen(group, "", 1);
        }
        assert!(
            required_only.contains("wdt:P235 ?compound_inchikey"),
            "{label}: the InChIKey requirement is only inside an OPTIONAL, so it does \\
             not filter anything"
        );
    }
}
