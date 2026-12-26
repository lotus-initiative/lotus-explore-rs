// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The three rewrites a caller can hand a string that is not a query.
//!
//! `counts_query`, `limit_query` and `construct_from_select` all take a base query
//! and reshape it. Each has a branch for a base that does not have the shape it
//! expects — no `SELECT`, no `WHERE`, no closing brace, or `usize::MAX` meaning
//! "no limit" — and none of those branches had a test. They are the branches a
//! caller reaches by passing something unexpected, so they are the ones where a
//! silent pass-through returns a query the endpoint answers with something
//! other than what was asked for.

// The panic lints exist to keep library code free of panics on external input.
// A test that fails on a bad argument is reporting, not panicking.
#![allow(unused_crate_dependencies)]
#![allow(clippy::indexing_slicing)]

#[cfg(not(miri))]
use lotus_query::DICTIONARY_VALUES_LIMIT;
use lotus_query::{
    FallbackService, compound_dictionary_query, compounds_by_taxon_query, construct_from_select,
    counts_query, dictionary_queries, entity_dictionary_query, escape_sparql_string, limit_query,
    occurrences_query, reference_by_doi_query, reference_dictionary_query, wdqs_fallback,
    with_filters,
};

/// A minimal well-formed base query: prefixes, a `SELECT`, a `WHERE`, one brace.
const BASE: &str = "PREFIX wdt: <http://www.wikidata.org/prop/direct/>\n\
                    SELECT ?compound WHERE {\n  ?compound wdt:P31 ?type .\n}\n";

#[test]
fn a_base_without_a_select_is_returned_untouched() {
    // Both rewriters look for `SELECT` to split on. Without one there is nothing
    // to split, so the caller gets back what it passed -- not a query with the
    // prefixes spliced into the wrong place.
    for base in ["", "ASK { ?a ?b ?c }", "# a comment\n"] {
        assert_eq!(counts_query(base), base, "counts_query mangled {base:?}");
        assert_eq!(
            construct_from_select(base),
            base,
            "construct_from_select mangled {base:?}"
        );
    }
}

#[test]
fn a_select_without_a_where_is_not_rewritten_into_a_construct() {
    // `construct_from_select` needs the trailing `WHERE` block to splice the
    // provenance graph into. A `SELECT` with no `WHERE` has no block, and the
    // output has to be the input rather than a CONSTRUCT with an empty graph.
    let base = "SELECT ?compound WHERE";
    assert_eq!(construct_from_select(base), base);
}

#[test]
fn a_where_block_with_no_closing_brace_is_not_rewritten() {
    // Both rewriters strip the final `}` before splicing and re-emit it. With no
    // final brace to strip there is nothing to rebalance, so passing the input
    // through is the only answer that does not invent a brace.
    let base = "SELECT ?compound WHERE {\n  ?compound ?p ?o\n";
    assert_eq!(construct_from_select(base), base);
}

#[test]
fn a_limit_of_usize_max_means_no_limit_and_emits_no_number() {
    // `usize::MAX` is how a caller says "no limit". Emitting
    // `LIMIT 18446744073709551615` instead asks the endpoint for a bound it
    // cannot honour, and it shows up in the query `--explain` prints.
    let unlimited = limit_query(BASE, usize::MAX);
    assert_eq!(
        unlimited,
        BASE.trim_end(),
        "the base must come back unchanged"
    );
    assert!(
        !unlimited.contains("LIMIT"),
        "an explicit no-limit must not emit one: {unlimited:?}"
    );

    // And the other side of the rule, so the two cannot be swapped: a real limit
    // is emitted, and trailing whitespace does not survive in front of it.
    assert_eq!(
        limit_query(BASE, 25),
        format!("{}\nLIMIT 25", BASE.trim_end())
    );
}

#[test]
fn every_character_that_would_end_a_string_literal_is_escaped() {
    // A user-supplied taxon name goes into a SPARQL string literal. A bare
    // newline, carriage return or tab is a literal terminator to some parsers and
    // a syntax error to the rest, and a quote ends the literal outright -- which
    // is how a value typed into the taxon box becomes part of the query rather
    // than an argument to it.
    let cases = [
        ("plain", "Gentiana", "Gentiana"),
        ("backslash", r"a\b", r"a\\b"),
        ("double quote", "a\"b", r#"a\"b"#),
        ("single quote", "a'b", "a'b"),
        ("newline", "a\nb", r"a\nb"),
        ("carriage return", "a\rb", r"a\rb"),
        ("tab", "a\tb", r"a\tb"),
        ("all three together", "\"\\\n\r\t", r#"\"\\\n\r\t"#),
    ];
    for (what, input, expected) in cases {
        assert_eq!(
            escape_sparql_string(input),
            expected,
            "{what} is not escaped the way a SPARQL literal needs"
        );
    }
}

#[test]
fn an_injected_clause_cannot_leave_the_literal() {
    // The property that matters, stated as one assertion rather than five
    // escapes: whatever goes in, what comes out contains exactly one pair of
    // unescaped delimiters, so there is nothing for a value to close.
    for input in [
        "Gentiana\" . ?x wdt:P31 ?evil . FILTER(",
        "Gentiana\n}\nLIMIT 1",
        "Gentiana\\\" } DROP",
    ] {
        let escaped = escape_sparql_string(input);
        // Every quote that survives is a preceded one. That is the whole
        // property: a value cannot contribute a delimiter of its own, so the
        // only quote closing the literal is the one the template opened.
        let unescaped = escaped
            .char_indices()
            .filter(|(i, c)| *c == '"' && !escaped[..*i].ends_with('\\'))
            .count();
        assert_eq!(
            unescaped, 0,
            "{unescaped} quotes survive unescaped, so the value can close the literal: \
             {escaped:?}"
        );
        assert!(
            !escaped.contains('\n') && !escaped.contains('\r'),
            "a raw line break survives into the query: {escaped:?}"
        );
    }
}

#[test]
fn wdqs_fallback_routes_doi_lookups_to_scholarly_and_rewrites_main_reference_metadata() {
    let doi_query = reference_by_doi_query("10.1000/xyz");
    let (service, rewritten_doi) = wdqs_fallback(&doi_query);
    assert_eq!(service, FallbackService::Scholarly);
    assert_eq!(rewritten_doi, doi_query);

    let taxon_query = compounds_by_taxon_query("Q16521");
    let (service, rewritten_main) = wdqs_fallback(&taxon_query);
    assert_eq!(service, FallbackService::Main);
    assert!(
        rewritten_main.contains("SERVICE <https://query-scholarly-next.wikidata.org/sparql>"),
        "{rewritten_main}"
    );
    assert!(
        rewritten_main.contains("BIND(COALESCE(?r, wd:Q0) AS ?_ref_source)"),
        "fallback must keep coalesce guard before scholarly SERVICE: {rewritten_main}"
    );
    for (property, var) in [
        ("P1476", "ref_title"),
        ("P356", "ref_doi"),
        ("P577", "ref_date"),
    ] {
        assert!(
            rewritten_main.contains(&format!("?_ref_source wdt:{property} ?_{var}_main ."))
                && rewritten_main.contains(&format!("?_ref_source wdt:{property} ?_{var}_sch ."))
                && rewritten_main.contains(&format!(
                    "BIND(COALESCE(?_{var}_main, ?_{var}_sch) AS ?{var})"
                )),
            "{var} is read from the main graph and the scholarly one, and merged: {rewritten_main}"
        );
    }

    // A reference dictionary may hold books and databases as well as articles,
    // so it goes to the main endpoint and federates, rather than to the
    // scholarly endpoint alone.
    let ref_dict_small = reference_dictionary_query(&[1, 2]);
    let (svc, rewritten) = wdqs_fallback(&ref_dict_small);
    assert_eq!(svc, FallbackService::Main);
    assert!(
        rewritten.contains("BIND(COALESCE(?_ref_title_main, ?_ref_title_sch) AS ?ref_title)"),
        "{rewritten}"
    );

    let combined = entity_dictionary_query(&[1], &[2]);
    let (svc, rewritten) = wdqs_fallback(&combined);
    assert_eq!(svc, FallbackService::Main);
    assert!(
        rewritten.contains("SERVICE <https://query-scholarly-next.wikidata.org/sparql>"),
        "entity dictionary query must federate reference OPTIONAL blocks: {rewritten}"
    );
}

#[test]
fn occurrences_and_dictionary_queries_respect_projection_and_values_bounds() {
    assert_eq!(occurrences_query(BASE), BASE);

    let mut criteria = lotus_model::SearchCriteria::up_to_year(2025);
    criteria.year_min = 2015;
    criteria.year_max = 2020;
    let filtered = with_filters(&compounds_by_taxon_query("Q756"), &criteria, 2025);
    let occ = occurrences_query(&filtered);
    assert!(!occ.contains("?compoundLabel"));
    assert!(!occ.contains("?ref_title"));
    assert!(occ.contains("BIND(COALESCE(?r, wd:Q0) AS ?_year_ref)\n?_year_ref wdt:P577 ?ref_date .\nFILTER(BOUND(?ref_date)"));

    assert_eq!(dictionary_queries(&[], &[]), Vec::<String>::new());
    assert_eq!(
        dictionary_queries(&[1], &[]),
        vec![compound_dictionary_query(&[1])]
    );
    assert_eq!(
        dictionary_queries(&[], &[100]),
        vec![reference_dictionary_query(&[100])]
    );
    let combined = entity_dictionary_query(&[1], &[100]);
    assert!(
        combined.contains("VALUES ?c { wd:Q1 }") && combined.contains("VALUES ?r { wd:Q100 }"),
        "{combined}"
    );
    assert_eq!(dictionary_queries(&[1], &[100]), vec![combined]);

    #[cfg(not(miri))]
    {
        let at_limit: Vec<u32> =
            (1..=u32::try_from(DICTIONARY_VALUES_LIMIT).unwrap_or(0)).collect();
        let over_limit: Vec<u32> =
            (1..=u32::try_from(DICTIONARY_VALUES_LIMIT + 1).unwrap_or(0)).collect();

        assert!(compound_dictionary_query(&at_limit).contains("VALUES ?c {"));
        let compounds_over = compound_dictionary_query(&over_limit);
        assert!(!compounds_over.contains("VALUES"));
        assert!(
            compounds_over.contains("SELECT DISTINCT ?c ?compound_inchikey\n"),
            "{compounds_over}"
        );
        assert!(
            compounds_over.contains("OPTIONAL { ?c wdt:P233 ?compound_smiles_conn . }"),
            "P233 must remain OPTIONAL above the VALUES limit so P2017-only compounds are enriched:\n{compounds_over}"
        );

        assert!(reference_dictionary_query(&at_limit).contains("VALUES ?r {"));
        let references_over = reference_dictionary_query(&over_limit);
        assert!(!references_over.contains("VALUES"));
        assert!(references_over.contains("SELECT ?_s"), "{references_over}");
        assert!(
            !references_over.contains("p:P703/prov:wasDerivedFrom/pr:P248"),
            "{references_over}"
        );

        let half_a = vec![1u32; DICTIONARY_VALUES_LIMIT - 1];
        assert_eq!(dictionary_queries(&half_a, &[2]).len(), 1);
        assert_eq!(dictionary_queries(&half_a, &[2, 3]).len(), 2);

        let chunked = lotus_query::dictionary_queries_for_scope(&over_limit, &[], true);
        assert_eq!(chunked.len(), 2, "must chunk >50k untaxonomised compounds");
        assert!(chunked[0].contains("VALUES ?c {") && !chunked[0].contains("p:P703"));
        assert!(chunked[0].contains("wd:Q1 ") && chunked[0].contains("wd:Q50000 "));
        assert!(chunked[1].contains("VALUES ?c {") && !chunked[1].contains("p:P703"));
        assert!(chunked[1].contains("wd:Q50001 "));

        let scoped = lotus_query::dictionary_queries_for_scope(&over_limit, &[], false);
        assert_eq!(scoped.len(), 1);
        assert!(scoped[0].contains("p:P703"));
    }
}

#[test]
fn construct_from_select_preserves_trailing_limit_clause() {
    let base = compounds_by_taxon_query("Q16521");
    let limited = lotus_query::limit_query(&base, 25);
    let constructed = construct_from_select(&limited);

    assert!(
        constructed.starts_with("PREFIX") && constructed.contains("CONSTRUCT {"),
        "construct_from_select must still build a CONSTRUCT query when LIMIT is present:\n{constructed}"
    );
    assert!(
        constructed.trim_end().ends_with("}\nLIMIT 25"),
        "LIMIT 25 must remain outside and after the closing WHERE brace:\n{constructed}"
    );
}

#[test]
fn wdqs_fallback_federates_year_rebind_in_counts_and_occurrences_queries() {
    let base = compounds_by_taxon_query("Q16521");
    let filtered = with_filters(&base, &lotus_model::SearchCriteria::up_to_year(2020), 2026);
    for derived in [counts_query(&filtered), occurrences_query(&filtered)] {
        let (_service, rewritten) = wdqs_fallback(&derived);
        // Optional on both graphs and merged, so a book's date survives; the
        // year FILTER that follows still drops a reference with none.
        for needle in [
            "OPTIONAL { ?_year_ref wdt:P577 ?_ref_date_main . }".to_owned(),
            // Optional itself: a bare SERVICE is an inner join on WDQS.
            format!("OPTIONAL {{ SERVICE <{}> {{", lotus_model::WDQS_SCHOLARLY),
            "OPTIONAL { ?_year_ref wdt:P577 ?_ref_date_sch . }".to_owned(),
            "BIND(COALESCE(?_ref_date_main, ?_ref_date_sch) AS ?ref_date)".to_owned(),
        ] {
            assert!(
                rewritten.contains(&needle),
                "year rebind must read both graphs: missing {needle}\n{rewritten}"
            );
        }
        assert!(
            !rewritten.contains("?_year_ref wdt:P577 ?ref_date ."),
            "the scholarly-only inner join is gone:\n{rewritten}"
        );
    }
}
