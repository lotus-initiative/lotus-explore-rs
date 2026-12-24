// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//!
//! Filter injection and the count query.
//!
//! The fragments land in the outermost `WHERE` block, a filter that binds a
//! variable has to make that variable required, and the count query drops the
//! `OPTIONAL`s the display query keeps.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a test that fails on a bad fixture is reporting, not panicking"
)]
use lotus_model::ChargedMass;
use lotus_model::ElementState;
use lotus_model::SearchCriteria;
use lotus_model::element_max;
use lotus_query::{
    Nomenclature, compounds_by_taxon_query, compounds_by_taxon_query_with, counts_query,
    limit_query, taxon_lookup_query, with_filters,
};

use super::common::{NOW, base_body, carbon_ranged_filter, criteria};

#[test]
fn the_taxon_filter_sits_in_the_innermost_subquery() {
    for query in [
        compounds_by_taxon_query("Q16521"),
        compounds_by_taxon_query_with("Q16521", &Nomenclature::ALL_OFF),
    ] {
        let ancestry = query.find("P171*").expect("the ancestry filter is present");

        // It has to come after the innermost `SELECT` — the one that projects
        // only what the occurrence asserts — or the endpoint enriches every
        // row and only then discards most of them. Which is the load-bearing
        // question whether the QID is a seed, a filter target, or both.
        let innermost_select = query[..ancestry]
            .rfind("SELECT")
            .expect("the innermost subquery opens before the filter");
        let between = &query[innermost_select..ancestry];
        assert!(
            !between.contains("?ref_title") && !between.contains("?compoundLabelMul"),
            "the display OPTIONAL(s) are not in the innermost projection"
        );
    }
}

/// The `SELECT` plus the two subqueries the query has always nested. A taxon
/// query with synonyms adds exactly one more, for the expansion — and that is
/// the only thing that adds a level.
#[test]
fn the_taxon_qid_is_escaped() {
    for query in [
        compounds_by_taxon_query(r#"Q1" . OPTIONAL { ?s ?p ?o }"#),
        compounds_by_taxon_query_with(r#"Q1" . OPTIONAL { ?s ?p ?o }"#, &Nomenclature::ALL_ON),
    ] {
        // A crafted QID must be rejected at the QID gate rather than spliced into `wd:`.
        assert!(
            !query.contains("OPTIONAL { ?s ?p ?o }"),
            "injection payload must never reach query text:\n{query}"
        );
        assert!(
            query.contains("wd:Q0"),
            "invalid QID must collapse to nonexistent sentinel wd:Q0:\n{query}"
        );
    }
}

#[test]
fn the_count_query_drops_the_display_only_optionals() {
    let base = compounds_by_taxon_query("Q16521");
    let counts = counts_query(&base);

    assert!(counts.starts_with("PREFIX"), "the prefixes are kept");
    // The label lookup is two `FILTER(LANG(…))` passes per compound, run only to
    // derive a count. It is the single most expensive thing in the query.
    for dropped in [
        "?compoundLabelMul",
        "FILTER(LANG(",
        "OPTIONAL { ?r wdt:P1476",
        "OPTIONAL { ?c wdt:P2067",
    ] {
        assert!(
            !counts.contains(dropped),
            "{dropped} should have been stripped"
        );
    }
    // The core triples the counts actually depend on survive.
    assert!(counts.contains("wdt:P235"));
    assert!(counts.contains("COUNT(DISTINCT ?compound)"));
    assert!(counts.contains("COUNT(DISTINCT ?taxon)"));
    assert!(counts.contains("COUNT(DISTINCT ?ref_qid)"));
    assert!(counts.contains("COUNT(DISTINCT CONCAT("));
    // A separator that cannot occur inside a QID or a taxon name.
    assert!(counts.contains(r#"STR(?compound), "\u001F""#));
}

#[test]
fn the_filter_fragments_land_in_the_outermost_where_block() {
    let base = compounds_by_taxon_query("Q16521");
    let filtered = with_filters(
        &base,
        &SearchCriteria {
            mass_min: 100.0,
            mass_max: 400.0,
            year_min: 1990,
            year_max: 2010,
            ..criteria()
        },
        NOW,
    );

    let body = base_body(&base);
    let injected = filtered
        .strip_prefix(body)
        .expect("the base query is a prefix of the filtered one");

    assert!(
        injected.contains("?c wdt:P2067 ?compound_mass ."),
        "mass becomes required"
    );
    // The filter constrains `?ref_date`, which the middle subquery already
    // projects, and adds **no** triple of its own.
    //
    // It used to add a required `?r wdt:P577 ?_year_date` at the outermost level. `?r` is
    // bound by the occurrence block, optional in the taxon-free shapes, so a required triple
    // on an unbound `?r` goes fresh and asks for every dated reference in Wikidata: 30s and
    // zero rows, the timeout reading as "nothing matched". Even with a sentinel in front, a
    // narrower year range returned nothing while a wider one returned hundreds -- which a
    // correct engine cannot do for two queries differing in one digit.
    assert!(
        !injected.contains("_year_date"),
        "the year filter must not bind its own date variable: {injected}"
    );
    assert!(
        !injected.contains("wdt:P577"),
        "the year filter must not add a P577 triple: {injected}"
    );
    assert!(
        injected.contains("FILTER(?compound_mass >= 100.000000 && ?compound_mass <= 400.000000)")
    );
    assert!(injected.contains(
        "FILTER(BOUND(?ref_date) && YEAR(?ref_date) >= 1990 && YEAR(?ref_date) <= 2010)"
    ));
    assert!(
        injected.trim_end().ends_with('}'),
        "and the block is closed again"
    );
}

#[test]
fn the_formula_filter_normalises_subscripts_before_comparing() {
    let base = compounds_by_taxon_query("Q16521");
    let filtered = with_filters(
        &base,
        &SearchCriteria {
            formula_enabled: true,
            // Subscripts in, ASCII compared: the input must be normalised too.
            formula_exact: "C₁₇H₁₂O₇".into(),
            f_state: ElementState::Required,
            c_min: 5,
            c_max: 20,
            ..criteria()
        },
        NOW,
    );

    assert!(filtered.contains("FILTER(BOUND(?compound_formula))"));
    assert!(filtered.contains("BIND(STR(?compound_formula) AS ?_formula_raw)"));
    assert!(
        filtered.contains("?_formula_tokens"),
        "the formula is tokenised"
    );
    assert!(filtered.contains("FILTER(?_count_c >= 5 && ?_count_c <= 20)"));
    assert!(
        filtered.contains("FILTER(?_count_f > 0)"),
        "a required halogen"
    );
    assert!(filtered.contains(r#"FILTER(?_formula_norm = "C17H12O7")"#));
    // The subscripts that remain are the ones the normalisation chain is written
    // from; what must not survive is a subscript inside the compared value.
    let compared = filtered
        .lines()
        .find(|l| l.contains("?_formula_norm = "))
        .expect("the exact-formula filter is present");
    assert!(
        !compared.contains('₁'),
        "the compared value is ASCII: {compared}"
    );
}

#[test]
fn every_bind_precedes_every_filter() {
    let base = compounds_by_taxon_query("Q16521");
    let filtered = with_filters(
        &base,
        &SearchCriteria {
            formula_enabled: true,
            c_min: 5,
            cl_state: ElementState::Excluded,
            ..criteria()
        },
        NOW,
    );

    let last_bind = filtered.rfind("BIND(IF(REGEX").expect("a count is bound");
    let first_filter = filtered[last_bind..]
        .find("FILTER(")
        .map(|i| last_bind + i)
        .expect("a filter follows");
    assert!(
        last_bind < first_filter,
        "a BIND is interleaved with the FILTERs"
    );
}

#[test]
fn no_filter_leaves_the_query_untouched() {
    let base = compounds_by_taxon_query("Q16521");
    assert_eq!(with_filters(&base, &criteria(), NOW), base);
}

#[test]
fn a_limit_is_appended_to_the_whole_query() {
    let limited = limit_query(&compounds_by_taxon_query("Q16521"), 250);
    assert!(limited.ends_with("\nLIMIT 250"));
    assert!(limited.starts_with("PREFIX"));
}

#[test]
fn a_taxon_lookup_escapes_its_literal() {
    let query = taxon_lookup_query(r#"Gentiana "lutea" \ x"#);
    assert!(query.contains(r#"VALUES ?taxon_name { "Gentiana \"lutea\" \\ x" }"#));
}

#[test]
fn an_element_pinned_to_its_full_range_gets_no_filter() {
    // `min > 0` is false, `max < default_max` is false, so nothing is emitted.
    // This is the case every boundary mutant in the guard breaks: `>` to `==`,
    // `>` to `>=`, `<` to `==` and `<` to `<=` each make this emit a filter
    // against a criterion that constrains nothing.
    assert_eq!(
        carbon_ranged_filter(0, element_max::C),
        None,
        "a full-range carbon criterion is not a constraint, so it gets no filter"
    );
}

#[test]
fn a_max_above_the_natural_maximum_gets_no_filter() {
    // `max < default_max` is false when the max is *larger* than the element's
    // natural maximum, and that is correct: nothing has 600 carbons in this
    // domain, so the bound is vacuous. `max > default_max` would emit a filter
    // here, and `c_max` is user input, so the bound is not always well-formed.
    assert_eq!(
        carbon_ranged_filter(0, element_max::C + 88),
        None,
        "a max beyond the natural maximum is vacuous, not a constraint"
    );
}

#[test]
fn either_bound_alone_is_enough_to_emit_the_filter() {
    // The guard is `min > 0 || max < default_max`, and each half is reachable on
    // its own: a lower bound with the default max, and an upper bound with no
    // lower. `||` mutated to `&&` drops the filter in both of these, which is a
    // silently wrong query rather than a failing one -- it returns the
    // unfiltered result set.
    assert_eq!(
        carbon_ranged_filter(5, element_max::C).as_deref(),
        Some("FILTER(?_count_c >= 5)"),
        "a lower bound alone constrains carbon"
    );
    assert_eq!(
        carbon_ranged_filter(0, 3).as_deref(),
        Some("FILTER(?_count_c >= 0 && ?_count_c <= 3)"),
        "an upper bound alone constrains carbon"
    );
}
/// Every variable a `FILTER` or `BIND` in the counts query names.
///
/// Every such variable has to be bound before it is used. The ones
/// `counts_query` can unbind are the filter machinery's, so this scans only
/// those two forms and takes every `?name` inside them -- the formula filter
/// alone names seven.
fn referenced_variables(query: &str) -> Vec<String> {
    let mut vars = Vec::new();
    for line in query.lines() {
        let t = line.trim_start();
        if !(t.starts_with("FILTER(") || t.starts_with("BIND(")) {
            continue;
        }
        for part in t.split('?').skip(1) {
            let name: String = part
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            // A `?` with no usable name after it is a regex quantifier or
            // metacharacter, not a variable.
            if !name.is_empty() && !vars.contains(&name) {
                vars.push(name);
            }
        }
    }
    vars
}

/// Whether `?var` is bound by something in `query`.
fn bound_in(query: &str, var: &str) -> bool {
    // A `BIND(… AS ?var)` defines the variable it names.
    if query.contains(&format!("AS ?{var}")) {
        return true;
    }
    // Otherwise it has to come out of a triple pattern, which this crate always
    // writes with the variable last: `?c wdt:P274 ?compound_formula_raw .`
    query
        .lines()
        .any(|line| line.trim_end().ends_with(&format!("?{var} .")))
}

/// The variables each filter reads still have their bindings in the counts query.
///
/// `counts_query` deletes two blocks of query text and keeps the filters. A filter
/// reading a variable bound only inside a deleted block survives as a `FILTER`
/// over an unbound variable, matches nothing, and makes every count on the page
/// read zero -- with no error anywhere, because a `FILTER` that rejects every row
/// is a successful query returning no rows.
///
/// That is not hypothetical: the formula filter once read `?compound_formula`
/// only from the display-property block stripped by `counts_query`, so every
/// stats card read zero with a formula filter active. This asserts the pairing
/// for every filter this crate can build.
#[test]
fn every_filter_something_counts_query_keeps_still_has_its_binding() {
    let filters: [(&str, SearchCriteria); 4] = [
        (
            "mass",
            SearchCriteria {
                mass_min: 100.0,
                mass_max: 400.0,
                ..criteria()
            },
        ),
        (
            "year",
            SearchCriteria {
                year_min: 1990,
                ..criteria()
            },
        ),
        (
            "formula halogen",
            SearchCriteria {
                formula_enabled: true,
                cl_state: ElementState::Required,
                ..criteria()
            },
        ),
        (
            "formula element range",
            SearchCriteria {
                formula_enabled: true,
                n_min: 2,
                n_max: 5,
                ..criteria()
            },
        ),
    ];

    for (name, criteria) in filters {
        let counts = counts_query(&with_filters(
            &compounds_by_taxon_query("Q16521"),
            &criteria,
            NOW,
        ));

        assert!(
            counts.contains("FILTER("),
            "{name}: the counts query dropped every filter"
        );

        let vars = referenced_variables(&counts);
        assert!(!vars.is_empty(), "{name}: no filter variables were found");

        for var in &vars {
            assert!(
                bound_in(&counts, var),
                "{name}: the counts query uses ?{var} but nothing binds it, so \
                 every row is filtered out and every count reads zero"
            );
        }
    }
}

/// Where the rebinding lands matters, not just that it exists. The counts query
/// wraps the filtered base in a subquery, and the year `FILTER` sits inside it:
/// a binding appended after the subquery's closing brace is outside the
/// filter's scope, and SPARQL does not allow a triple beside a sub-select in
/// the same group at all.
#[test]
fn the_counts_query_binds_the_reference_date_inside_the_year_filters_group() {
    let criteria = SearchCriteria {
        year_min: 1990,
        ..criteria()
    };
    let counts = counts_query(&with_filters(
        &compounds_by_taxon_query("Q16521"),
        &criteria,
        NOW,
    ));

    let filter_at = counts
        .find("FILTER(BOUND(?ref_date)")
        .expect("the year filter survives");
    let bind_at = counts
        .find("BIND(COALESCE(?r, wd:Q0) AS ?_year_ref)\n?_year_ref wdt:P577 ?ref_date .")
        .expect("the reference date is rebound via sentinel");
    assert!(
        bind_at < filter_at,
        "the binding comes after the filter, outside its group:\n{counts}"
    );
}

#[test]
fn a_reference_constraint_binds_the_referenced_item() {
    // `?r` is the reference item, the same variable the year filter already binds,
    // so the constraint is a `VALUES` on it rather than a filter over a projected
    // value: a row with no reference has to fail the join, not compare against an
    // unbound variable and be kept.
    let criteria = SearchCriteria {
        reference: "Q34460861".to_string(),
        ..criteria()
    };
    let base = compounds_by_taxon_query("Q158572");
    let filtered = with_filters(&base, &criteria, NOW);
    assert!(
        filtered.contains("VALUES ?r { wd:Q34460861 }"),
        "{filtered}"
    );
}

#[test]
fn no_reference_constraint_writes_nothing() {
    let criteria = SearchCriteria::up_to_year(2026);
    let base = compounds_by_taxon_query("Q158572");
    let filtered = with_filters(&base, &criteria, NOW);
    assert!(!filtered.contains("VALUES ?r "), "{filtered}");
}

#[test]
fn a_reference_constraint_composes_with_the_year_filter() {
    // Both bind `?r` and both must survive: the year one adds `?r wdt:P577`, and
    // the two are separate things the reader asked for.
    let criteria = SearchCriteria {
        reference: "Q34460861".to_string(),
        year_min: 2020,
        year_max: 2021,
        ..criteria()
    };
    let base = compounds_by_taxon_query("Q158572");
    let filtered = with_filters(&base, &criteria, NOW);
    assert!(
        filtered.contains("VALUES ?r { wd:Q34460861 }"),
        "{filtered}"
    );
    // The reference constraint and the year filter compose without either adding
    // a triple: the filter constrains ?ref_date, which the middle subquery already
    // projects, and the reference constrains ?r through VALUES.
    assert!(
        filtered.contains("FILTER(BOUND(?ref_date) && YEAR(?ref_date)"),
        "{filtered}"
    );
    // `P577` still appears in the base query, inside the metadata OPTIONAL, so the
    // check is for the bare form the filter used to add -- not for the predicate.
    assert!(!filtered.contains("?r wdt:P577"), "{filtered}");
}

/// `([A-Z])` splits every capital, so `C6H5COOH` tokenises to `|C6|H5|C|O|O|H`.
/// A greedy `\|C([0-9]*)` then matches the *trailing bare* `|C`, captures the
/// empty string, and the count collapses to 1 -- benzoic acid read as one carbon.
/// Measured against real Wikidata formulas, this miscounted `C₂H₅OOCH`.
///
/// The count must come from a token that actually carries digits. Pinned here
/// because the greedy form is shorter and looks like a simplification.
#[test]
fn the_element_count_prefers_a_token_that_carries_digits() {
    let base = compounds_by_taxon_query("Q16521");
    let filtered = with_filters(
        &base,
        &SearchCriteria {
            formula_enabled: true,
            c_min: 5,
            c_max: 20,
            ..criteria()
        },
        NOW,
    );

    assert!(
        filtered.contains(r#"REGEX(?_formula_tokens, "\\|C([0-9]+)(\\||$|[^a-z0-9])")"#),
        "a digit-bearing token is what the count is read from: {filtered}"
    );
    assert!(
        filtered
            .contains(r#"REPLACE(?_formula_tokens, "^.*?\\|C([0-9]+)(\\||$|[^a-z0-9]).*", "$1")"#),
        "and it is anchored and lazy, so it stops at the first such token \
         rather than running on to the last |C of any kind: {filtered}"
    );
}

#[test]
fn reference_filter_guards_optional_occurrences_and_requires_p703_on_structure() {
    let mut crit = criteria();
    crit.reference = "Q112143478".to_string();
    crit.structure = "CCO".to_string();
    crit.structure_search = lotus_model::SmilesSearchType::Substructure;

    let base = lotus_query::base_query_for_criteria(&crit, "CCO", None);
    assert!(
        base.contains("?c p:P703 ?statement_id .") && !base.contains("OPTIONAL {\n    ?c p:P703"),
        "structure query with a reference filter must require P703 occurrences:\n{base}"
    );

    let optional_base = lotus_query::exact_compounds_query(&["Q18216".to_string()], None);
    let filtered = with_filters(&optional_base, &crit, NOW);
    assert!(
        filtered.contains("VALUES ?r { wd:Q112143478 }")
            && filtered.contains("FILTER(BOUND(?statement_id))"),
        "reference filter must guard against unbound optional occurrences:\n{filtered}"
    );
}

/// A taxon named on the exact-structure route has to constrain the result.
///
/// It used to sit inside an `OPTIONAL`, where it decided only which occurrences
/// were *shown*. `VALUES ?c` above it was unconditional, so
/// `--structure Q23118 --structure-search exact --taxon Gentiana` returned Q23118
/// with an empty taxon cell -- and would have returned a compound reported only in
/// some other taxon, still listing that other taxon. A taxon asked for and not
/// applied is worse than a taxon not given, because the answer looks filtered.
#[test]
fn a_taxon_on_the_exact_route_is_not_optional() {
    use lotus_query::exact_compound_query;

    // `OPTIONAL` on its own is no signal: the metadata and compound-property
    // layers are optional in every shape. What marks the optional *occurrence*
    // block is the seeded subquery it is wrapped in, which exists so the planner
    // is handed a left side of a known size.
    let none = exact_compound_query("Q23118", None);
    assert!(
        none.contains("OPTIONAL {\n            { SELECT * WHERE"),
        "a taxon-less exact search keeps the optional occurrence block: a compound \
         with no occurrence is what a name search is looking for\n{none}"
    );

    let some = exact_compound_query("Q23118", Some(("Q21754", &Nomenclature::ALL_ON)));
    assert!(
        !some.contains("OPTIONAL {\n            { SELECT * WHERE"),
        "a taxon was given, so the occurrence block cannot be optional\n{some}"
    );
    // And it is the taxon that constrains it, not merely the presence of one.
    assert!(
        some.contains("Q21754"),
        "the taxon must reach the query\n{some}"
    );
    assert!(
        some.contains("VALUES ?c { wd:Q23118 }"),
        "the compound seed must survive alongside the taxon\n{some}"
    );
}

/// The reference field is spliced into a `wd:` IRI, not into a string literal.
///
/// `escape_sparql_string` escapes the metacharacters of `"…"` and none of the
/// metacharacters of an IRI local name, so routing a reference through it left
/// `{ } . # ;` as live syntax: a caller could close the `VALUES`, append
/// triples, and comment out the remainder of the query. A query the reader
/// did not ask for, executed against somebody else's public endpoint.
///
/// Whether an unusable reference is *refused* is the caller's decision -- the
/// API turns it into a 400, the browser into a form error. What this test
/// pins is the part the caller cannot fix afterwards: no reference can become
/// query syntax.
#[test]
fn a_reference_cannot_become_query_syntax() {
    let taxon_query = compounds_by_taxon_query("Q16521");
    let base = base_body(&taxon_query);
    // `base_body` strips the outer brace, so `with_filters` output is short one
    // `}` by construction. Balance is therefore a *difference* against the same
    // query built with no reference at all, not an absolute count.
    let unbalanced_by_design = |query: &str| {
        query.matches('{').count().cast_signed() - query.matches('}').count().cast_signed()
    };
    let baseline = unbalanced_by_design(&with_filters(base, &criteria(), NOW));

    for payload in [
        "Q1 } } . ?s ?p <http://evil.example/x> . #",
        "Q1\n}\n.\n?s ?p ?o",
        "Q1 } UNION { ?s ?p ?o } #",
        "Q1 . ?s ?p ?o . #",
    ] {
        let criteria = SearchCriteria {
            reference: payload.to_string(),
            ..criteria()
        };
        let query = with_filters(base, &criteria, NOW);

        // Every payload tries to close the outer `WHERE` and open a triple of
        // its own. An unbalanced query is a leak in whichever direction the
        // payload pushed, and an endpoint that cannot parse it is a 502 the
        // caller has no way to explain.
        assert_eq!(
            unbalanced_by_design(&query),
            baseline,
            "the reference changed the query's brace balance, so it escaped its \
             VALUES block\n{payload}\n{query}"
        );
        assert!(
            !query.contains("<http://evil.example/x>"),
            "an injected IRI reached the query\n{payload}\n{query}"
        );
        assert_eq!(
            query.matches("UNION").count(),
            base.matches("UNION").count(),
            "a reference may not widen the query with a set operation\n{payload}\n{query}"
        );
        // `#` would comment out whatever follows it, silently truncating the
        // query rather than breaking it.
        assert!(
            !query
                .split_whitespace()
                .any(|t| t == "#" || t.starts_with("#}")),
            "a reference opened a comment\n{payload}\n{query}"
        );
    }
}

/// The positive case still works: a QID reaches the query as a QID.
#[test]
fn a_qid_reference_still_becomes_a_values_block() {
    for qid in ["Q23118", " q23118 ", "Q23118"] {
        let criteria = SearchCriteria {
            reference: qid.to_string(),
            ..criteria()
        };
        let query = with_filters(
            base_body(&compounds_by_taxon_query("Q16521")),
            &criteria,
            NOW,
        );
        assert!(
            query.contains("VALUES ?r { wd:Q23118 }"),
            "{qid:?} is a QID and must reach the query\n{query}"
        );
    }
}

#[test]
fn lookup_qids_and_closure_roots_reject_sparql_injection() {
    let payload = r#"Q1" } . OPTIONAL { ?s ?p ?o } #"#;

    let ref_q = lotus_query::reference_by_qid_query(payload);
    assert!(
        ref_q.contains("VALUES ?ref { wd:Q0 }") && !ref_q.contains("OPTIONAL"),
        "reference_by_qid_query must collapse invalid QID to wd:Q0:\n{ref_q}"
    );

    let comp_q = lotus_query::compound_by_qid_query(payload);
    assert!(
        comp_q.contains("VALUES ?compound { wd:Q0 }") && !comp_q.contains("OPTIONAL { ?s"),
        "compound_by_qid_query must collapse invalid QID to wd:Q0:\n{comp_q}"
    );

    let seeded = lotus_query::exact_compounds_query(&[payload.to_string()], None);
    assert!(
        seeded.contains("VALUES ?c { wd:Q0 }") && !seeded.contains("OPTIONAL { ?s"),
        "seeded compound QIDs must collapse invalid QIDs to wd:Q0:\n{seeded}"
    );
}

#[test]
fn non_finite_mass_bounds_do_not_inject_invalid_sparql_numbers() {
    for (min, max) in [
        (f64::NAN, 500.0),
        (100.0, f64::INFINITY),
        (f64::NEG_INFINITY, 300.0),
    ] {
        let mut crit = criteria();
        crit.mass_min = min;
        crit.mass_max = max;
        let query = with_filters(&compounds_by_taxon_query("Q16521"), &crit, NOW);
        assert!(
            !query.contains("NaN")
                && !query.contains("inf")
                && !query.contains("FILTER(?compound_mass"),
            "non-finite mass bounds ({min}, {max}) must not emit mass filter: {query}"
        );
    }
}

#[test]
fn mass_and_year_filters_emit_separate_lines_and_formula_strips_all_whitespace() {
    let mut crit = criteria();
    crit.mass_min = 100.0;
    crit.mass_max = 500.0;
    crit.year_min = 2000;
    crit.year_max = 2020;
    crit.formula_enabled = true;
    crit.c_min = 1;
    crit.c_max = 30;
    let query = with_filters(&compounds_by_taxon_query("Q16521"), &crit, NOW);
    assert!(
        query.contains("500.000000)\nFILTER(BOUND(?ref_date)"),
        "mass and year filters must be separated by a newline:\n{query}"
    );
    assert!(
        query.contains(r#"BIND(REPLACE(?_formula_raw, "\\s+", "") AS ?_formula_nospace)"#),
        "formula whitespace normalization must strip \\s+:\n{query}"
    );
}

#[test]
fn an_mz_holds_charged_compounds_to_their_own_mass() {
    let base = "SELECT ?c WHERE { ?c wdt:P235 ?k }";
    let mut crit = SearchCriteria::up_to_year(NOW);
    crit.mass_min = 100.0;
    crit.mass_max = 200.0;
    assert!(!with_filters(base, &crit, NOW).contains("?_charged_formula"));

    crit.charged_mass = ChargedMass::Excluded;
    let excluded = with_filters(base, &crit, NOW);
    assert!(
        excluded.contains(
            "FILTER(?compound_mass >= 100.000000 && ?compound_mass <= 200.000000 && !BOUND(?_charged_formula))"
        ),
        "{excluded}"
    );

    crit.charged_mass = ChargedMass::Cation {
        min: 99.0,
        max: 199.0,
    };
    let cation = with_filters(base, &crit, NOW);
    assert!(
        cation.contains("FILTER(?compound_mass >= 99.000000 && ?compound_mass <= 199.000000 && BOUND(?_charged_formula)"),
        "{cation}"
    );
    assert!(
        cation.contains("|| ?compound_mass >= 100.000000 && ?compound_mass <= 200.000000 && !BOUND(?_charged_formula))"),
        "{cation}"
    );
}
