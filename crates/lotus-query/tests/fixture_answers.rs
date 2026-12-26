// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

//! What the built queries *answer*, run on a dozen Wikidata items.
//!
//! The other suites pin what a query says. This one runs it with a real
//! SPARQL engine over `fixtures/wikidata-mini.ttl` and pins what it returns.
//! The fixture holds one case each for the rules a LOTUS query has to get
//! right: a descendant and a synonym are included; an unrelated taxon, a
//! deprecated statement, an unreferenced one and one cited without `P248` are
//! not; and a statement with two references is two rows.
//!
//! The WDQS fallback runs the same way. The scholarly article's metadata lives
//! in a second graph that the query reaches through `SERVICE`, the way
//! Wikidata splits it between its two query services.

#![allow(
    unused_crate_dependencies,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lotus_model::{SearchCriteria, WDQS_SCHOLARLY};
use lotus_query::{
    compounds_by_taxon_query, construct_from_select, counts_query, occurrences_query,
    wdqs_fallback, with_filters,
};
use oxigraph::io::RdfFormat;
use oxigraph::model::{NamedNode, Term};
use oxigraph::sparql::{
    QueryEvaluationError, QueryResults, QuerySolutionIter, ServiceHandler, SparqlEvaluator,
    Variable,
};
use oxigraph::store::Store;
use spargebra::algebra::GraphPattern;

const MAIN: &str = include_str!("fixtures/wikidata-mini.ttl");
const SCHOLARLY: &str = include_str!("fixtures/wikidata-mini-scholarly.ttl");
const TAXON: &str = "Q158572";
const YEAR: u16 = 2026;

fn load(graphs: &[&str]) -> Store {
    let store = Store::new().expect("an in-memory store");
    for graph in graphs {
        store
            .load_from_reader(RdfFormat::Turtle, graph.as_bytes())
            .expect("the fixture is valid Turtle");
    }
    store
}

/// What `QLever` sees: both halves of Wikidata in one graph.
fn qlever() -> Store {
    load(&[MAIN, SCHOLARLY])
}

/// Answers `SERVICE <scholarly>` from the scholarly half.
struct ScholarlyService(Store);

impl ServiceHandler for ScholarlyService {
    type Error = QueryEvaluationError;

    fn handle(
        &self,
        pattern: &GraphPattern,
        _base_iri: Option<&oxiri::Iri<String>>,
    ) -> Result<QuerySolutionIter<'static>, Self::Error> {
        let query = spargebra::Query::Select {
            dataset: None,
            pattern: pattern.clone(),
            base_iri: None,
        };
        let QueryResults::Solutions(solutions) = SparqlEvaluator::new()
            .for_query(query)
            .on_store(&self.0)
            .execute()?
        else {
            panic!("a SELECT answers with solutions");
        };
        let variables: Arc<[Variable]> = solutions.variables().into();
        let rows: Vec<_> = solutions.collect();
        Ok(QuerySolutionIter::new(variables, rows))
    }
}

type Row = BTreeMap<String, String>;

fn plain(term: &Term) -> String {
    match term {
        Term::NamedNode(node) => node.as_str().to_owned(),
        Term::Literal(literal) => literal.value().to_owned(),
        Term::BlankNode(node) => node.as_str().to_owned(),
    }
}

fn run(store: &Store, query: &str, scholarly: Option<&Store>) -> Vec<Row> {
    let mut evaluator = SparqlEvaluator::new();
    if let Some(graph) = scholarly {
        evaluator = evaluator.with_service_handler(
            NamedNode::new(WDQS_SCHOLARLY).expect("an IRI"),
            ScholarlyService(graph.clone()),
        );
    }
    let prepared = evaluator
        .parse_query(query)
        .unwrap_or_else(|err| panic!("the query parses: {err}\n{query}"));
    let QueryResults::Solutions(solutions) = prepared
        .on_store(store)
        .execute()
        .unwrap_or_else(|err| panic!("the query runs: {err}\n{query}"))
    else {
        panic!("a SELECT answers with solutions");
    };
    solutions
        .map(|solution| {
            let solution = solution.expect("a solution");
            solution
                .iter()
                .map(|(var, term)| (var.as_str().to_owned(), plain(term)))
                .collect()
        })
        .collect()
}

fn column(rows: &[Row], name: &str) -> BTreeSet<String> {
    rows.iter()
        .filter_map(|row| row.get(name).cloned())
        .collect()
}

fn set(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn a_taxon_search_finds_the_taxon_its_descendants_and_its_synonyms_and_nothing_else() {
    let rows = run(&qlever(), &compounds_by_taxon_query(TAXON), None);

    assert_eq!(column(&rows, "compound"), set(&["10001", "10002", "10003"]));
    assert_eq!(column(&rows, "taxon"), set(&["158572", "90001", "90002"]));
    assert_eq!(
        rows.len(),
        4,
        "one row per statement and reference: S1 twice, S2, S3"
    );
}

#[test]
fn every_row_carries_its_reference_and_the_reference_metadata() {
    let rows = run(&qlever(), &compounds_by_taxon_query(TAXON), None);

    let amarogentin: Vec<&Row> = rows
        .iter()
        .filter(|row| row["compound"] == "10001")
        .collect();
    let refs: BTreeSet<&str> = amarogentin
        .iter()
        .map(|row| row["ref_qid"].as_str())
        .collect();
    assert_eq!(refs, BTreeSet::from(["20001", "20002"]));
    for row in &amarogentin {
        let expected_title = if row["ref_qid"] == "20001" {
            "Bitter secoiridoids of Gentiana lutea"
        } else {
            "Flora of the Alps"
        };
        assert_eq!(row["ref_title"], expected_title);
    }
    assert_eq!(column(&rows, "ref_doi"), set(&["10.1000/GENTIANA.2001"]));
    assert_eq!(column(&rows, "compound_formula"), {
        set(&["C₂₉H₃₀O₁₃", "C₁₆H₂₀O₉", "C₁₆H₂₂O₁₀"])
    });
}

#[test]
fn the_occurrence_and_count_queries_agree_with_the_rows() {
    let store = qlever();
    let base = compounds_by_taxon_query(TAXON);

    let occurrences = run(&store, &occurrences_query(&base), None);
    assert_eq!(occurrences.len(), 4);
    assert_eq!(
        column(&occurrences, "compound"),
        set(&["10001", "10002", "10003"])
    );

    let counts = run(&store, &counts_query(&base), None);
    assert_eq!(counts.len(), 1);
    let count = &counts[0];
    assert_eq!(count["n_entries"], "4");
    assert_eq!(count["n_compounds"], "3");
    assert_eq!(count["n_taxa"], "3");
    assert_eq!(count["n_references"], "2");
}

#[test]
fn a_year_filter_keeps_only_rows_whose_reference_is_dated_in_range() {
    let criteria = SearchCriteria {
        year_min: 2000,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let filtered = with_filters(&compounds_by_taxon_query(TAXON), &criteria, YEAR);
    let rows = run(&qlever(), &filtered, None);

    assert_eq!(column(&rows, "ref_qid"), set(&["20001"]));
    assert_eq!(column(&rows, "compound"), set(&["10001", "10003"]));
}

#[test]
fn an_exact_formula_matches_wikidata_subscripts_whatever_order_it_was_typed_in() {
    for typed in ["C29H30O13", "C₂₉H₃₀O₁₃", "H30C29O13"] {
        let criteria = SearchCriteria {
            formula_enabled: true,
            formula_exact: typed.into(),
            ..SearchCriteria::up_to_year(YEAR)
        };
        let filtered = with_filters(&compounds_by_taxon_query(TAXON), &criteria, YEAR);
        let rows = run(&qlever(), &filtered, None);
        assert_eq!(
            column(&rows, "compound"),
            set(&["10001"]),
            "typed {typed:?}"
        );
    }
}

#[test]
fn an_element_range_counts_the_atoms_in_wikidata_formulas() {
    let mut criteria = SearchCriteria {
        formula_enabled: true,
        ..SearchCriteria::up_to_year(YEAR)
    };
    criteria.c_min = 16;
    criteria.c_max = 16;
    criteria.h_min = 21;
    let filtered = with_filters(&compounds_by_taxon_query(TAXON), &criteria, YEAR);
    let rows = run(&qlever(), &filtered, None);

    assert_eq!(
        column(&rows, "compound"),
        set(&["10003"]),
        "C16 and at least 21 H: swertiamarin, not gentiopicroside (H20)"
    );
}

#[test]
fn the_wdqs_fallback_answers_what_qlever_answers_across_the_split_graphs() {
    let base = compounds_by_taxon_query(TAXON);
    let expected = run(&qlever(), &base, None);

    let (_, rewritten) = wdqs_fallback(&base);
    let main = load(&[MAIN]);
    let scholarly = load(&[SCHOLARLY]);
    let fallback = run(&main, &rewritten, Some(&scholarly));

    assert_eq!(fallback.len(), expected.len());
    for name in [
        "compound",
        "taxon",
        "ref_qid",
        "ref_title",
        "ref_doi",
        "ref_year",
    ] {
        assert_eq!(
            column(&fallback, name),
            column(&expected, name),
            "{name}: a book's metadata comes from the main graph and an article's from the scholarly one"
        );
    }
}

#[test]
fn the_wdqs_fallback_of_a_year_filter_keeps_the_same_rows() {
    let criteria = SearchCriteria {
        year_min: 2000,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let filtered = with_filters(&compounds_by_taxon_query(TAXON), &criteria, YEAR);
    let expected = run(&qlever(), &filtered, None);

    let (_, rewritten) = wdqs_fallback(&filtered);
    let fallback = run(&load(&[MAIN]), &rewritten, Some(&load(&[SCHOLARLY])));

    assert_eq!(column(&fallback, "compound"), column(&expected, "compound"));
    assert_eq!(column(&fallback, "ref_qid"), set(&["20001"]));
}

/// The caps are the form's, not the data's: a lower bound alone has no upper one.
#[test]
fn a_lower_bound_alone_keeps_compounds_above_the_cap() {
    let store = qlever();
    SparqlEvaluator::new()
        .parse_update(
            "PREFIX wdt: <http://www.wikidata.org/prop/direct/>
             DELETE { ?c wdt:P2067 ?m ; wdt:P274 ?f }
             INSERT { ?c wdt:P2067 12000.5 ; wdt:P274 \"C₆₀₀H₉₀₀O₁₀₀\" }
             WHERE { ?c wdt:P274 ?f OPTIONAL { ?c wdt:P2067 ?m } }",
        )
        .expect("the update parses")
        .on_store(&store)
        .execute()
        .expect("the fixture updates");
    let base = compounds_by_taxon_query(TAXON);
    let unfiltered = run(&store, &base, None).len();
    let heavy = SearchCriteria {
        mass_min: 500.0,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let carbon_rich = SearchCriteria {
        c_min: 50,
        formula_enabled: true,
        ..SearchCriteria::up_to_year(YEAR)
    };
    for criteria in [heavy, carbon_rich] {
        assert_eq!(
            run(&store, &with_filters(&base, &criteria, YEAR), None).len(),
            unfiltered,
            "{criteria:?}"
        );
    }
}

#[test]
fn the_rdf_export_writes_the_formula_wikidata_holds() {
    let store = qlever();
    let construct = construct_from_select(&compounds_by_taxon_query(TAXON));
    let QueryResults::Graph(triples) = SparqlEvaluator::new()
        .parse_query(&construct)
        .expect("the CONSTRUCT parses")
        .on_store(&store)
        .execute()
        .expect("the CONSTRUCT runs")
    else {
        panic!("a CONSTRUCT answers with triples");
    };
    let formulas: BTreeSet<String> = triples
        .map(|triple| triple.expect("a triple"))
        .filter(|triple| triple.predicate.as_str().ends_with("/direct/P274"))
        .map(|triple| plain(&triple.object))
        .collect();
    assert_eq!(formulas, set(&["C₂₉H₃₀O₁₃", "C₁₆H₂₀O₉", "C₁₆H₂₂O₁₀"]));
}

#[test]
fn the_wdqs_fallback_finds_reference_qids_in_either_split_graph() {
    let main = load(&[MAIN]);
    let scholarly = load(&[SCHOLARLY]);
    for (qid, expected) in [
        ("Q20001", set(&["http://www.wikidata.org/entity/Q20001"])),
        ("Q20002", set(&["http://www.wikidata.org/entity/Q20002"])),
        ("Q99999", set(&[])),
    ] {
        let query = lotus_query::reference_by_qid_query(qid);
        let qlever_rows = run(&qlever(), &query, None);
        assert_eq!(column(&qlever_rows, "ref"), expected, "qlever for {qid}");

        let (_, rewritten) = wdqs_fallback(&query);
        let fallback_rows = run(&main, &rewritten, Some(&scholarly));
        assert_eq!(
            column(&fallback_rows, "ref"),
            expected,
            "wdqs_fallback for {qid}:\n{rewritten}"
        );
    }
}

#[test]
fn export_compound_and_taxon_queries_exclude_unreferenced_p703_statements() {
    let store = qlever();
    SparqlEvaluator::new()
        .parse_update(
            "PREFIX wd: <http://www.wikidata.org/entity/>
             PREFIX wdt: <http://www.wikidata.org/prop/direct/>
             PREFIX p: <http://www.wikidata.org/prop/>
             PREFIX ps: <http://www.wikidata.org/prop/statement/>
             PREFIX wds: <http://www.wikidata.org/entity/statement/>
             PREFIX wikibase: <http://wikiba.se/ontology#>
             INSERT DATA {
               wd:Q90001 wdt:P235 \"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAA-N\" ;
                         p:P703 wds:Q90001-unref .
               wds:Q90001-unref ps:P703 wd:Q90002 ;
                                wikibase:rank wikibase:NormalRank .
             }",
        )
        .expect("the update parses")
        .on_store(&store)
        .execute()
        .expect("the fixture updates");

    let expected_compounds = column(
        &run(&store, lotus_query::COMPOUND_TAXON_REFERENCE_QUERY, None),
        "compound",
    );
    let expected_taxa = column(
        &run(&store, lotus_query::COMPOUND_TAXON_REFERENCE_QUERY, None),
        "taxon",
    );

    let export_compounds = column(
        &run(&store, lotus_query::EXPORT_COMPOUNDS_QUERY, None),
        "compound",
    );
    let export_taxa = column(&run(&store, lotus_query::EXPORT_TAXA_QUERY, None), "taxon");

    assert_eq!(
        export_compounds, expected_compounds,
        "EXPORT_COMPOUNDS_QUERY must exclude compounds whose only P703 statement lacks prov:wasDerivedFrom/pr:P248"
    );
    assert_eq!(
        export_taxa, expected_taxa,
        "EXPORT_TAXA_QUERY must exclude taxa whose only P703 statement lacks prov:wasDerivedFrom/pr:P248"
    );
}

#[test]
fn element_ranges_read_flat_hill_order_and_halogens_detect_multi_token_formulas() {
    let store = qlever();
    SparqlEvaluator::new()
        .parse_update(
            "PREFIX wd: <http://www.wikidata.org/entity/>
             PREFIX wdt: <http://www.wikidata.org/prop/direct/>
             PREFIX p: <http://www.wikidata.org/prop/>
             PREFIX ps: <http://www.wikidata.org/prop/statement/>
             PREFIX prov: <http://www.w3.org/ns/prov#>
             PREFIX pr: <http://www.wikidata.org/prop/reference/>
             PREFIX wds: <http://www.wikidata.org/entity/statement/>
             PREFIX wikibase: <http://wikiba.se/ontology#>
             INSERT DATA {
               wd:Q91001 wdt:P235 \"BBBBBBBBBBBBBBBBBBBBBBBBBBBBBB-N\" ;
                         wdt:P274 \"C₂H₅OOCH·H₂O\" ;
                         p:P703 wds:Q91001-occ .
               wds:Q91001-occ ps:P703 wd:Q158572 ;
                              wikibase:rank wikibase:NormalRank ;
                              prov:wasDerivedFrom [ pr:P248 wd:Q20001 ] .
               wd:Q91002 wdt:P235 \"CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC-N\" ;
                         wdt:P274 \"Ca(OH)₂·CuCl₂\" ;
                         p:P703 wds:Q91002-occ .
               wds:Q91002-occ ps:P703 wd:Q158572 ;
                              wikibase:rank wikibase:NormalRank ;
                              prov:wasDerivedFrom [ pr:P248 wd:Q20001 ] .
             }",
        )
        .expect("the update parses")
        .on_store(&store)
        .execute()
        .expect("the fixture updates");

    let base = compounds_by_taxon_query(TAXON);

    // Flat Hill-order SPARQL regex reads the first C token (`C₂` -> 2), not the sum (3).
    let mut carbon_two = SearchCriteria {
        formula_enabled: true,
        ..SearchCriteria::up_to_year(YEAR)
    };
    carbon_two.c_min = 2;
    carbon_two.c_max = 2;
    assert_eq!(
        column(
            &run(&store, &with_filters(&base, &carbon_two, YEAR), None),
            "compound"
        ),
        set(&["91001"]),
        "first-token SPARQL regex matches C2 in C2H5OOCH·H2O"
    );

    // Halogen presence/exclusion still detects Cl inside a multi-token hydrate formula.
    let mut require_cl = SearchCriteria {
        formula_enabled: true,
        cl_state: lotus_model::ElementState::Required,
        ..SearchCriteria::up_to_year(YEAR)
    };
    assert_eq!(
        column(
            &run(&store, &with_filters(&base, &require_cl, YEAR), None),
            "compound"
        ),
        set(&["91002"]),
        "required Cl must match Ca(OH)2·CuCl2"
    );

    require_cl.cl_state = lotus_model::ElementState::Excluded;
    assert!(
        !column(
            &run(&store, &with_filters(&base, &require_cl, YEAR), None),
            "compound"
        )
        .contains("91002"),
        "excluded Cl must reject Ca(OH)2·CuCl2"
    );
}
