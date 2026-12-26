// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

//! Searching the whole result set, streamed, with exact counts.
//!
//! The properties these pin are the three that separate this path from
//! [`lotus_search::search`]: no `LIMIT` in the query, no second `COUNT` query,
//! and a body that is never in memory all at once.

// The panic lints keep library code free of panics on external input. A test
// that fails on a bad fixture is reporting, not panicking.
#![allow(unused_crate_dependencies, clippy::expect_used)]

use lotus_model::SearchCriteria;
use lotus_search::testing::Scripted;
use lotus_search::{SearchRequest, search_columnar};

const HEADER: &str = "compound,compoundLabel,compound_inchikey,compound_mass,compound_formula,taxon,taxon_name,ref_qid,ref_node,statement_id\n";

fn payload() -> String {
    format!(
        "{HEADER}\
         Q1,first,,120.5,C2H6O,Q10,Homo,Q100,,http://www.wikidata.org/entity/statement/Q1-0D8245CF-C1C0-45AA-8994-6BEBFF6B15EE\n\
         Q2,\"second, compound\",,300,C6H12O6,Q10,Homo,Q100,\n\
         Q1,first,,120.5,C2H6O,Q10,Homo,Q100,\n\
         Q3,third,,,,\n\
         Q4,fourth,,50,,Q11,Plant,Q200,\n"
    )
}

/// A transport scripted with the results query answered by `body`.
///
/// One reply, because an empty taxon input means "every taxon" and is answered
/// without a round trip. That is what makes `call_count` below a real assertion:
/// a count query would need a second one.
fn scripted(body: &str, chunk_size: usize) -> Scripted {
    Scripted::with_chunk_size(vec![(200, body)], chunk_size)
}

#[test]
fn the_query_carries_no_limit() {
    // The old path appended `LIMIT 500` server-side, which is why its filters
    // could only ever see 500 rows: the truncation happened before anything
    // downstream could undo it.
    let http = scripted(&payload(), 0);
    let result = block_on(search_columnar(
        &http,
        &SearchRequest::new(SearchCriteria::up_to_year(2025), 2025),
    ))
    .expect("the scripted transport answers");

    assert!(
        !result.query.contains("LIMIT"),
        "a limit would hide rows the filters have to see: {}",
        result.query
    );
}

#[test]
fn the_whole_set_arrives_and_its_counts_are_exact() {
    let http = scripted(&payload(), 0);
    let result = block_on(search_columnar(
        &http,
        &SearchRequest::new(SearchCriteria::up_to_year(2025), 2025),
    ))
    .expect("the scripted transport answers");
    let stats = result.set.stats();

    assert_eq!(result.set.row_count(), 5, "every row, duplicates included");
    assert_eq!(stats.n_entries, 5);
    assert_eq!(
        stats.n_entries_unique, 4,
        "rows one and three are the same triple"
    );
    assert_eq!(stats.n_compounds, 4);
    assert_eq!(stats.n_taxa, 2);
    assert_eq!(stats.n_references, 2);
}

#[test]
fn no_count_query_is_sent() {
    // The set holds every row and counts them itself, so the second query is
    // pure cost -- and it was the query whose two deleted blocks could silently
    // make a filter count nothing.
    let http = scripted(&payload(), 0);
    block_on(search_columnar(
        &http,
        &SearchRequest::new(SearchCriteria::up_to_year(2025), 2025),
    ))
    .expect("the scripted transport answers");

    assert_eq!(
        http.call_count(),
        1,
        "the results query, and nothing else: {:?}",
        http.queries()
    );
    assert!(
        !http.queries().iter().any(|q| q.contains("COUNT")),
        "no query should ask the endpoint to count: {:?}",
        http.queries()
    );
}

#[test]
fn the_result_is_the_same_however_the_body_arrives() {
    let whole = block_on(search_columnar(
        &scripted(&payload(), 0),
        &SearchRequest::new(SearchCriteria::up_to_year(2025), 2025),
    ))
    .expect("the scripted transport answers");

    // Every chunk size from one byte up, so the reader has to carry a record, a
    // quoted field and a multi-byte character across a boundary.
    for size in 1..=payload().len() {
        let streamed = block_on(search_columnar(
            &scripted(&payload(), size),
            &SearchRequest::new(SearchCriteria::up_to_year(2025), 2025),
        ))
        .expect("the scripted transport answers");

        assert_eq!(
            streamed.set.stats(),
            whole.set.stats(),
            "chunk size {size} changed the counts"
        );
        for row in 0..whole.set.row_count() {
            assert_eq!(
                streamed.set.entry(row),
                whole.set.entry(row),
                "chunk size {size} changed row {row}"
            );
        }
    }
}

#[test]
fn a_statement_comes_back_rebuilt_from_the_compound_and_its_uuid() {
    let http = scripted(&payload(), 3);
    let result = block_on(search_columnar(
        &http,
        &SearchRequest::new(SearchCriteria::up_to_year(2025), 2025),
    ))
    .expect("the scripted transport answers");

    assert_eq!(
        result.set.statement_text(0).as_deref(),
        Some("Q1-0D8245CF-C1C0-45AA-8994-6BEBFF6B15EE"),
        "the 41-byte URI prefix and the compound prefix are both re-derived"
    );
    assert_eq!(result.set.statement_text(1), None, "no statement, no cell");
}

#[test]
fn a_row_with_no_taxon_does_not_count_as_a_taxon() {
    let http = scripted(&payload(), 0);
    let result = block_on(search_columnar(
        &http,
        &SearchRequest::new(SearchCriteria::up_to_year(2025), 2025),
    ))
    .expect("the scripted transport answers");

    assert_eq!(
        result.set.taxon_qid(3),
        None,
        "row three is the one with no taxon"
    );
    assert_eq!(
        result.set.stats().n_taxa,
        2,
        "the two real taxa, and not the absent one"
    );
}

#[test]
fn normalized_occurrence_stream_enriches_compound_and_reference_dictionaries() {
    let occurrences_csv = "\
compound,taxon,taxon_name,ref_qid
1,10,Homo,100
2,10,Homo,100
1,10,Homo,100
3,,,
4,11,Plant,200
";
    let entities_csv = "\
compound,compoundLabel,compound_inchikey,compound_smiles_iso,compound_mass,compound_formula,ref_qid,ref_title,ref_doi,ref_year
1,first,KEY1-A-B,CCO,120.5,C2H6O,,,,
2,\"second, compound\",KEY2-C-D,C(C)O,300,C6H12O6,,,,
3,third,,,,,,,,
4,fourth,,,50,,,,,
999,unreferenced_compound,EXTRA-KEY,C,12,CH4,,,,
,,,,,,100,Paper One,10.1000/one,2020
,,,,,,200,Paper Two,https://doi.org/10.1000/TWO,2022
,,,,,,888,Unreferenced Paper,10.1000/ignored,1999
";

    let http = Scripted::with_chunk_size(vec![(200, occurrences_csv), (200, entities_csv)], 19);
    let result = block_on(search_columnar(
        &http,
        &SearchRequest::new(SearchCriteria::up_to_year(2025), 2025),
    ))
    .expect("two-stream normalized pipeline succeeds");

    assert_eq!(http.call_count(), 2);
    let queries = http.queries();
    assert_eq!(
        queries.get(1).map(String::as_str),
        Some(
            format!(
                "{}|{}&timeout=30s",
                lotus_model::QLEVER_WIKIDATA,
                lotus_query::entity_dictionary_query(&[1, 2, 3, 4], &[100, 200])
            )
            .as_str()
        ),
        "combined dictionary query requests both compound and reference QIDs in one request"
    );

    let set = &result.set;
    let stats = set.stats();
    assert_eq!(stats.n_entries, 5);
    assert_eq!(stats.n_entries_unique, 4);
    assert_eq!(
        stats.n_compounds, 4,
        "extra dictionary rows not present in occurrences must not inflate n_compounds"
    );
    assert_eq!(stats.n_taxa, 2);
    assert_eq!(
        stats.n_references, 2,
        "extra dictionary rows not present in occurrences must not inflate n_references"
    );

    assert_eq!(set.compound_label(0), Some("first"));
    assert_eq!(set.inchikey(0), Some("KEY1-A-B"));
    assert_eq!(set.smiles(0), Some("CCO"));
    assert_eq!(set.mass(0), Some(120.5));
    assert_eq!(set.formula(0), Some("C2H6O"));
    assert_eq!(set.taxon_label(0), Some("Homo"));
    assert_eq!(set.reference_title(0), Some("Paper One"));
    assert_eq!(set.reference_doi(0), Some("10.1000/ONE"));
    assert_eq!(set.pub_year(0), Some(2020));

    assert_eq!(set.compound_label(1), Some("second, compound"));
    assert_eq!(set.reference_doi(4), Some("10.1000/TWO"));
    assert_eq!(set.pub_year(4), Some(2022));

    let by_ref = set.plan_filter(&lotus_model::FilterSpec {
        reference: "Paper Two".to_string(),
        ..Default::default()
    });
    assert_eq!(by_ref.surviving_rows(set), vec![4]);
}

const OCCURRENCES: &str = "compound,taxon,taxon_name,ref_qid\n1,10,Homo,100\n";
const ENTITIES: &str = "compound,compoundLabel,compound_inchikey,compound_smiles_iso,compound_mass,compound_formula,ref_qid,ref_title,ref_doi,ref_year\n1,first,KEY1-A-B,CCO,120.5,C2H6O,,,,\n,,,,,,100,Paper One,10.1000/one,2020\n";

#[test]
fn a_dictionary_query_qlever_cannot_answer_falls_back_to_wdqs() {
    // Occurrences from QLever; the dictionary query is refused twice (the
    // request and its one retry), then answered by WDQS.
    let http = Scripted::new(vec![
        (200, OCCURRENCES),
        (503, ""),
        (503, ""),
        (200, ENTITIES),
    ]);
    let result = with_timers(search_columnar(
        &http,
        &SearchRequest::new(SearchCriteria::up_to_year(2025), 2025),
    ))
    .expect("the dictionary falls back rather than failing the search");

    let endpoints = http.endpoints();
    assert_eq!(endpoints.len(), 4, "{endpoints:?}");
    assert!(
        endpoints.last().is_some_and(|e| !e.contains("qlever")),
        "the last request goes to WDQS: {endpoints:?}"
    );
    assert_eq!(result.answered_by, lotus_search::Service::Qlever);
    assert_eq!(result.set.compound_label(0), Some("first"));
    assert_eq!(result.set.reference_title(0), Some("Paper One"));
}

#[test]
fn when_qlever_is_down_wdqs_answers_the_whole_query_in_one_piece() {
    // The occurrence query is refused twice; WDQS then gets the wide query,
    // whose rows carry their own labels, so no dictionary query follows.
    let http = Scripted::new(vec![(503, ""), (503, ""), (200, &payload())]);
    let result = with_timers(search_columnar(
        &http,
        &SearchRequest::new(SearchCriteria::up_to_year(2025), 2025),
    ))
    .expect("WDQS answers");

    assert_eq!(
        http.call_count(),
        3,
        "no dictionary query after a wide answer"
    );
    assert_ne!(result.answered_by, lotus_search::Service::Qlever);
    let fallback = http.raw_bodies().last().cloned().unwrap_or_default();
    assert!(
        fallback.contains("compoundLabel") || fallback.contains("compound_inchikey"),
        "WDQS is sent the wide query, not the narrow occurrence one"
    );
    assert_eq!(result.set.stats().n_compounds, 4);
}

#[test]
fn wide_stream_truncation_falls_back_to_split_stream() {
    const NOTICE: &str = "!!!!>># An error has occurred while exporting the query result. The error message was:\nOperation timed out.\n";
    let truncated_wide = format!("{HEADER}{NOTICE}");
    let http = Scripted::with_chunk_size(
        vec![(200, &truncated_wide), (200, OCCURRENCES), (200, ENTITIES)],
        19,
    );
    // A narrow taxon query tries stream_whole first; truncation must trigger stream_split.
    let result = block_on(search_columnar(
        &http,
        &SearchRequest::new(
            SearchCriteria {
                taxon: "Q999999".into(),
                ..SearchCriteria::up_to_year(2025)
            },
            2025,
        ),
    ))
    .expect("truncated wide stream must fall back to split stream");
    assert_eq!(http.call_count(), 3, "wide, occurrences, dictionary");
    assert_eq!(result.set.compound_label(0), Some("first"));
    assert_eq!(result.set.reference_title(0), Some("Paper One"));
}

#[test]
fn truncated_final_dictionary_stream_fails_before_after_enrichment() {
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Hook(AtomicBool);
    impl lotus_search::SplitHooks for Hook {
        async fn after_enrichment(&mut self, _reader: &mut lotus_query::CsvColumnarReader) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    const NOTICE: &str = "!!!!>># An error has occurred while exporting the query result. The error message was:\nOperation timed out.\n";
    let truncated_dict = format!("{ENTITIES}{NOTICE}");
    let http = Scripted::with_chunk_size(vec![(200, OCCURRENCES), (200, &truncated_dict)], 19);
    let query = lotus_query::all_compounds_query();
    let mut hook = Hook(AtomicBool::new(false));
    let err = block_on(lotus_search::stream_columnar(
        &http,
        &query,
        &mut |_| {},
        &mut hook,
    ))
    .expect_err("truncated final dictionary stream must fail");
    assert!(err.is_truncated(), "expected Truncated, got {err:?}");
    assert!(
        !hook.0.load(Ordering::SeqCst),
        "after_enrichment must not run on a truncated final dictionary stream"
    );
}

#[test]
fn untaxonomised_compounds_over_values_limit_are_enriched_in_chunks() {
    use std::fmt::Write as _;

    let total = lotus_query::DICTIONARY_VALUES_LIMIT + 1;
    let mut occ = String::from("compound,taxon,taxon_name,ref_qid\n");
    for id in 1..total {
        let _ = writeln!(occ, "{id},100,Taxon,");
    }
    let _ = writeln!(occ, "{total},,,");

    let chunk1 = "compound,compoundLabel,compound_inchikey,compound_smiles_conn,compound_smiles_iso,compound_mass,compound_formula\n1,first,IK-1,C,,12.0,C\n";
    let chunk2 = "compound,compoundLabel,compound_inchikey,compound_smiles_conn,compound_smiles_iso,compound_mass,compound_formula\n50001,untaxed,IK-50001,CC,,24.0,C2\n";
    let http = Scripted::new(vec![(200, &occ), (200, chunk1), (200, chunk2)]);
    let query = lotus_query::all_compounds_including_untaxonomised_query();
    let result = block_on(lotus_search::stream_columnar(
        &http,
        &query,
        &mut |_| {},
        &mut (),
    ))
    .expect("chunked enrichment succeeds");

    let queries = http.queries();
    assert_eq!(queries.len(), 3, "occurrences plus two VALUES ?c chunks");
    for dict_query in queries.iter().skip(1) {
        assert!(
            dict_query.contains("VALUES ?c {") && !dict_query.contains("p:P703"),
            "chunked dictionary query must not filter out untaxonomised compounds"
        );
    }
    assert_eq!(result.set.compound_label(total - 1), Some("untaxed"));
    assert_eq!(result.set.inchikey(total - 1), Some("IK-50001"));
}

/// Drive a future that waits (the transport's one retry sleeps) on a runtime
/// with a timer.
fn with_timers<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a current-thread runtime")
        .block_on(future)
}

/// Drive a future to completion on the current thread.
///
/// The search is a single async fn with no reactor requirement beyond the
/// transport's, and the test double has no timers, so a hand-rolled block-on is
/// enough -- and it keeps the test from needing an executor this crate does not
/// already depend on for wasm.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, Waker};

    let mut context = Context::from_waker(Waker::noop());
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::hint::spin_loop(),
        }
    }
}
