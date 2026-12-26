// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The search sequence, driven against a scripted transport.
//!
//! This is the pipeline the web app, the CLI and the API server all call. It
//! used to exist three times over, and two of the copies disagreed about what
//! to do with a molfile similarity search, so the tests here pin the decisions
//! rather than just the happy path.

// The panic lints exist to keep library code free of panics on external input.
// A test that fails on a bad script is reporting, not panicking.
#![allow(unused_crate_dependencies)]
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use lotus_model::SearchCriteria;
use lotus_search::testing::{Scripted, ScriptedResponse};
use lotus_search::{FetchError, Http, SearchError, SearchRequest, search};

const NOW: u16 = 2026;
const MOLFILE: &str = "\n\n\n  1  0  0  0  0  0  0  0  0  0999 V2000\n    0.0000    0.0000    0.0000 C   0  0  0  0  0  0\nM  END\n";

const TAXON_CSV: &str = "taxon,taxon_name\nhttp://www.wikidata.org/entity/Q16521,Gentiana lutea\n";

const ROWS_CSV: &str = "compound,compoundLabel,compound_inchikey,compound_smiles_conn,compound_smiles_iso,compound_mass,compound_formula,taxon,taxon_name,ref_qid,ref_title,ref_doi,ref_date,statement\nQ1,Quercetin,IK1,CCO,,180.16,C9H8O4,Q16521,Gentiana lutea,Q100,T,10.1/a,2021,\n";

const COUNTS_CSV: &str = "n_entries,n_entries_unique,n_compounds,n_taxa,n_references\n1,1,1,1,1\n";

/// What the identifier lookup answers: one compound, with the columns
/// `parse_compound_lookup_csv` reads.
const LOOKUP_CSV: &str =
    "compound_qid,compound_label,canonical_smiles,matched_by\n7,Berberine,COc1ccccc1O,inchikey\n";

/// The happy path: taxon lookup, rows, counts.
fn search_script() -> Scripted {
    Scripted::new(vec![(200, TAXON_CSV), (200, ROWS_CSV), (200, COUNTS_CSV)])
}

fn criteria(taxon: &str) -> SearchCriteria {
    SearchCriteria {
        taxon: taxon.into(),
        ..SearchCriteria::up_to_year(NOW)
    }
}

#[tokio::test]
async fn a_search_resolves_the_taxon_then_fetches_rows_then_counts() {
    let http = search_script();
    let request = SearchRequest::new(criteria("Gentiana lutea"), NOW);

    let result = search(&http, &request).await.expect("the search succeeds");

    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0].compound_qid.as_ref(), "Q1");
    assert!(!result.truncated);
    let stats = result.stats.expect("the count query answered");
    assert_eq!(stats.n_compounds, 1);

    let queries = http.queries();
    assert_eq!(queries.len(), 3, "lookup, rows, counts");
    assert!(
        queries[0].contains("wdt:P225"),
        "the first call resolves the taxon"
    );
    assert!(
        queries[1].contains("P171") && queries[1].contains("Q16521"),
        "the rows query filters on the QID the lookup returned"
    );
    assert!(
        queries[1].contains("LIMIT"),
        "and the display limit is applied"
    );
    assert!(queries[2].contains("COUNT(DISTINCT"), "the third counts");
    assert!(
        queries.iter().all(|q| q.starts_with("https://qlever.dev")),
        "all three were answered by QLever, so no fallback was needed"
    );
}

#[tokio::test]
async fn the_rows_are_still_returned_when_the_count_query_fails() {
    // The count query is the expensive one, so it is the one that gets
    // cancelled for running over. Reporting no totals would be worse than
    // reporting the ones the rows themselves support.
    let http = Scripted::new(vec![(200, TAXON_CSV), (200, ROWS_CSV)]);
    http.then_always_from(
        2,
        429,
        r#"{"exception":"Operation timed out. Last operation: Sort on ?r"}"#,
    );
    let request = SearchRequest::new(criteria("Gentiana lutea"), NOW);

    let result = search(&http, &request).await.expect("the rows are usable");

    assert_eq!(result.rows.len(), 1);
    let stats = result.stats.expect("a local count is substituted");
    assert_eq!(stats.n_entries, 1);
    assert_eq!(stats.n_compounds, 1);
}

#[tokio::test]
async fn a_query_that_ran_out_of_time_is_sent_once_and_never_retried() {
    // The load-bearing assertion for QLever's 429. It used to mean "slow down"
    // and was retried, so one search that timed out cost up to four requests of
    // the endpoint's entire budget. It means "this query is too expensive", and
    // the answer to that is a narrower query, not another identical one.
    let http = Scripted::new(vec![(200, TAXON_CSV)]);
    http.then_always_from(1, 429, r#"{"exception":"Operation timed out"}"#);
    let request = SearchRequest::new(criteria("Gentiana lutea"), NOW);

    let error = search(&http, &request)
        .await
        .expect_err("a cancelled query is not an answer");

    assert!(
        matches!(
            error,
            SearchError::Transport {
                source: FetchError::TimedOut { .. },
                ..
            }
        ),
        "a 429 is a cancellation, not a status: {error:?}"
    );
    assert_eq!(
        http.call_count(),
        2,
        "one taxon lookup and one attempt at the rows. A retry would be a second \
         full-length query to an endpoint that has already cancelled this one."
    );
}

#[tokio::test]
async fn a_qlever_request_declares_a_time_budget_and_names_the_client() {
    // Both headers/params identify the client and set QLever's public 30s ceiling.
    let http = Scripted::new(vec![(200, TAXON_CSV), (200, ROWS_CSV), (200, COUNTS_CSV)]);
    let request = SearchRequest::new(criteria("Gentiana lutea"), NOW);

    search(&http, &request).await.expect("the search succeeds");

    // Counted first, because the loops below pass on an empty list: a recorder
    // that kept nothing would make both of them true of every request.
    assert_eq!(http.raw_bodies().len(), 3, "lookup, rows, counts");
    assert_eq!(http.header_names().len(), 3, "one header list per request");
    for body in http.raw_bodies() {
        assert!(
            body.contains("timeout=30s"),
            "no time budget was declared: {body}"
        );
    }
    for names in http.header_names() {
        assert!(
            names.iter().any(|name| name == "api-user-agent"),
            "the request did not say who it was: {names:?}"
        );
    }
}

#[tokio::test]
async fn a_bare_qid_skips_the_lookup_entirely() {
    let http = Scripted::new(vec![(200, ROWS_CSV), (200, COUNTS_CSV)]);
    let request = SearchRequest::new(criteria("q16521"), NOW);

    let result = search(&http, &request).await.expect("the search succeeds");

    let taxon = result.taxon.as_ref().expect("the taxon is resolved");
    assert_eq!(taxon.qid.as_deref(), Some("Q16521"));
    assert!(taxon.notes.is_empty(), "a QID needs no lookup, so no note");
    assert_eq!(http.call_count(), 2, "no lookup round trip for a QID");
}

#[test]
fn a_lone_q_is_a_search_term_not_an_identifier() {
    // A QID has digits. Treating a bare `Q` as one would send a query the
    // endpoint cannot answer.
    assert!(!lotus_model::is_qid("Q"));
    assert!(!lotus_model::is_qid("q"));
    assert!(lotus_model::is_qid("Q1"));
    assert!(lotus_model::is_qid("q16521"));
    assert!(!lotus_model::is_qid("Q12a3"));
    assert!(!lotus_model::is_qid("Gentiana lutea"));
}

#[tokio::test]
async fn a_molfile_asked_for_as_similarity_runs_as_a_similarity_search() {
    // Raw multi-line CTABs go straight to IDSM in similarity mode with no compound lookup.
    let http = Scripted::new(vec![(200, ROWS_CSV), (200, COUNTS_CSV)]);
    let request = SearchRequest::new(
        SearchCriteria {
            structure: MOLFILE.into(),
            structure_search: lotus_model::SmilesSearchType::Similarity,
            ..criteria("")
        },
        NOW,
    );

    let result = search(&http, &request).await.expect("the search succeeds");

    assert!(
        result.query.contains("sachem:similarCompoundSearch"),
        "a molfile runs as the similarity search that was asked for: {}",
        result.query
    );
    assert!(result.query.contains("sachem:cutoff"));
    assert!(!result.query.contains("sachem:scoredSubstructureSearch"));
}

#[tokio::test]
async fn a_molfile_asked_for_as_substructure_still_runs_as_one() {
    // Raw multi-line CTABs go straight to IDSM in substructure mode with no compound lookup.
    let http = Scripted::new(vec![(200, ROWS_CSV), (200, COUNTS_CSV)]);
    let request = SearchRequest::new(
        SearchCriteria {
            structure: MOLFILE.into(),
            structure_search: lotus_model::SmilesSearchType::Substructure,
            ..criteria("")
        },
        NOW,
    );

    let result = search(&http, &request).await.expect("the search succeeds");

    assert!(
        result.query.contains("sachem:scoredSubstructureSearch"),
        "a multi-line CTAB needs the scoring substructure service: {}",
        result.query
    );
    assert!(!result.query.contains("sachem:cutoff"));
}

#[tokio::test]
async fn a_smiles_asked_for_as_similarity_keeps_its_cutoff() {
    // Raw SMILES in similarity mode go straight to IDSM with no compound lookup.
    let http = Scripted::new(vec![(200, ROWS_CSV), (200, COUNTS_CSV)]);
    let request = SearchRequest::new(
        SearchCriteria {
            structure: "c1ccccc1".into(),
            structure_search: lotus_model::SmilesSearchType::Similarity,
            structure_threshold: 0.75,
            ..criteria("")
        },
        NOW,
    );

    let result = search(&http, &request).await.expect("the search succeeds");
    assert!(result.query.contains("sachem:similarCompoundSearch"));
    assert!(result.query.contains(r#"sachem:cutoff "0.75"^^xsd:double"#));
}

#[tokio::test]
async fn an_empty_taxon_means_every_taxon() {
    let http = Scripted::new(vec![(200, ROWS_CSV), (200, COUNTS_CSV)]);
    let request = SearchRequest::new(criteria(""), NOW);

    let result = search(&http, &request).await.expect("the search succeeds");

    assert!(!result.query.contains("P171*"), "nothing narrows by taxon");
    assert_eq!(http.call_count(), 2, "and there is no lookup");
}

#[tokio::test]
async fn a_wildcard_taxon_still_reaches_every_taxon() {
    let http = Scripted::new(vec![(200, ROWS_CSV), (200, COUNTS_CSV)]);
    let request = SearchRequest::new(criteria("*"), NOW);

    let result = search(&http, &request).await.expect("the search succeeds");
    assert!(
        !result.query.contains("P171*"),
        "the wildcard is not a filter"
    );
}

#[tokio::test]
async fn invalid_filters_are_rejected_before_anything_is_sent() {
    let http = search_script();
    let request = SearchRequest::new(
        SearchCriteria {
            mass_min: 400.0,
            mass_max: 100.0,
            ..criteria("Gentiana lutea")
        },
        NOW,
    );

    let err = search(&http, &request)
        .await
        .expect_err("an inverted range is invalid");

    assert!(
        matches!(err, lotus_search::SearchError::Invalid(_)),
        "got: {err}"
    );
    assert_eq!(http.call_count(), 0, "no request was made");
}

#[tokio::test]
async fn a_rejected_query_is_not_retried_against_the_fallback_endpoint() {
    // A 4xx is the query's fault. WDQS would reject it too, and asking twice
    // only doubles the load.
    let http = Scripted::new(vec![(400, "Variable ?s was not declared")]);
    let request = SearchRequest::new(criteria("Q16521"), NOW);

    let err = search(&http, &request)
        .await
        .expect_err("the query is rejected");

    assert!(err.to_string().contains("was not declared"), "got: {err}");
    assert_eq!(http.call_count(), 1, "no fallback was attempted");
    assert!(
        http.queries().iter().all(|q| q.contains("qlever")),
        "and no other endpoint was asked"
    );
}

#[tokio::test]
async fn a_gone_endpoint_is_retried_and_then_falls_back_to_wikidata() {
    // A 502 is worth one retry at the same endpoint, because it is often a
    // blip in front of the service rather than the service itself. Only after
    // that does the query go to WDQS.
    let http = Scripted::new(vec![
        (502, "<title>502 Bad Gateway</title>"),
        (502, "<title>502 Bad Gateway</title>"),
        (200, ROWS_CSV),
        (200, COUNTS_CSV),
    ]);
    let request = SearchRequest::new(criteria("Q16521"), NOW);

    let result = search(&http, &request).await.expect("the fallback answers");

    assert_eq!(result.rows.len(), 1);
    // The rows query retries QLever once and then falls back. The count query is
    // a separate request that starts over at QLever, so the sequence is not a
    // single clean walk to the fallback.
    assert_eq!(
        http.endpoints(),
        vec![
            "https://qlever.dev/api/wikidata",
            "https://qlever.dev/api/wikidata",
            "https://query-next.wikidata.org/sparql",
            "https://qlever.dev/api/wikidata",
        ],
        "the rows query retried then fell back; the count query is independent"
    );
}

/// A client that fails every request to `failing` and delegates the rest.
#[derive(Clone)]
struct Failing {
    inner: Scripted,
    failing_endpoint: &'static str,
}

impl Http for Failing {
    type Response = ScriptedResponse;

    async fn post(
        &self,
        endpoint: &str,
        accept: &str,
        body: String,
    ) -> Result<Self::Response, lotus_search::FetchError> {
        if endpoint == self.failing_endpoint {
            self.inner.record(endpoint, &body);
            return Err(lotus_search::FetchError::Network(
                "connection refused".into(),
            ));
        }
        self.inner.post(endpoint, accept, body).await
    }

    async fn get(
        &self,
        url: &str,
        accept: &str,
    ) -> Result<Self::Response, lotus_search::FetchError> {
        self.inner.get(url, accept).await
    }
}

#[tokio::test]
async fn a_dropped_connection_falls_back_to_wikidata() {
    // A network failure says nothing about the query, so it is worth retrying
    // and worth falling back on. A 4xx is neither, and the test above shows it
    // is not.
    let script = Scripted::new(vec![(200, ROWS_CSV), (200, COUNTS_CSV)]);
    let http = Failing {
        inner: script.clone(),
        failing_endpoint: "https://qlever.dev/api/wikidata",
    };
    let request = SearchRequest::new(criteria("Q16521"), NOW);

    let result = search(&http, &request).await.expect("WDQS answers");

    assert_eq!(result.rows.len(), 1);
    // Each query independently tries QLever twice before giving up on it, so
    // the sequence is per-query: QLever, QLever, WDQS.
    assert_eq!(
        script.endpoints(),
        vec![
            "https://qlever.dev/api/wikidata",
            "https://qlever.dev/api/wikidata",
            "https://query-next.wikidata.org/sparql",
            "https://qlever.dev/api/wikidata",
            "https://qlever.dev/api/wikidata",
            "https://query-next.wikidata.org/sparql",
        ]
    );
}

/// Two rows, so a search limited to one can see that the endpoint had more.
const TWO_ROWS_CSV: &str = "compound,compoundLabel,compound_inchikey,compound_smiles_conn,compound_smiles_iso,compound_mass,compound_formula,taxon,taxon_name,ref_qid,ref_title,ref_doi,ref_date,statement\nQ1,Quercetin,IK1,CCO,,180.16,C9H8O4,Q16521,Gentiana lutea,Q100,T,10.1/a,2021,\nQ2,Rutin,IK2,CCC,,610.5,C27H30O16,Q16521,Gentiana lutea,Q100,T,10.1/a,2021,\n";

const RATE_LIMITED: &str = r#"{"exception":"Operation timed out"}"#;

/// `truncated` says the limit hid rows. The rows query asks for one more than
/// the limit, so the parser can see the extra row; asking for exactly the limit
/// meant the endpoint never sent more and `truncated` was never true.
#[tokio::test]
async fn a_result_larger_than_the_limit_is_reported_as_truncated() {
    let http = Scripted::new(vec![
        (200, TAXON_CSV),
        (200, TWO_ROWS_CSV),
        (200, COUNTS_CSV),
    ]);
    let request = SearchRequest::new(criteria("Gentiana lutea"), NOW).with_limit(1);

    let result = search(&http, &request).await.expect("the search succeeds");

    assert_eq!(result.rows.len(), 1, "the limit still caps the rows");
    assert!(result.truncated, "the endpoint had a second row");
    assert!(
        http.queries()[1].contains("LIMIT 2"),
        "a real endpoint honours the limit, so it must be asked for the extra row"
    );
}

/// When the count query fails, the rows are all that is known. If they are the
/// whole result their counts are the whole result's; if the limit cut them,
/// their counts describe one page, and `stats` promises counts for everything.
#[tokio::test]
async fn a_failed_count_on_a_truncated_page_reports_no_totals() {
    let http = Scripted::new(vec![
        (200, TAXON_CSV),
        (200, TWO_ROWS_CSV),
        (429, RATE_LIMITED),
    ]);
    let request = SearchRequest::new(criteria("Gentiana lutea"), NOW).with_limit(1);

    let result = search(&http, &request)
        .await
        .expect("the rows still arrive");

    assert!(result.truncated);
    assert!(
        result.stats.is_none(),
        "one page's counts are not the result's: {:?}",
        result.stats
    );
}

#[tokio::test]
async fn a_failed_count_on_a_complete_page_keeps_the_rows_counts() {
    let http = Scripted::new(vec![(200, TAXON_CSV), (200, ROWS_CSV), (429, RATE_LIMITED)]);
    let request = SearchRequest::new(criteria("Gentiana lutea"), NOW).with_limit(5);

    let result = search(&http, &request).await.expect("the search succeeds");

    assert!(!result.truncated);
    let stats = result
        .stats
        .expect("every row is here, so its counts are the totals");
    assert_eq!(stats.n_entries, 1);
}

#[tokio::test]
async fn the_returned_query_is_the_one_that_was_sent() {
    // A caller downloads "the query", and shows it as provenance. If it is not
    // the query that produced the rows, both are wrong.
    let http = search_script();
    let request = SearchRequest::new(criteria("Gentiana lutea"), NOW).with_limit(25);

    let result = search(&http, &request).await.expect("the search succeeds");

    let sent = http.queries();
    let rows_query = sent[1].split_once('|').map_or("", |(_, q)| q);
    assert!(
        rows_query.contains("LIMIT 26"),
        "the limit reached the endpoint, plus the one row that shows there are more"
    );
    assert!(
        result.query.contains("SELECT"),
        "the returned query is a base query, and the rows query is that plus a limit"
    );
    assert!(
        !result.query.contains("LIMIT"),
        "so the download is not capped"
    );
}

/// A wildcard and an empty box both mean "no taxon", and neither is looked up.
///
/// The wildcard resolves to no QID because it names no Wikidata entity, which is exactly why
/// `build_base_query` reads the distinction back out of `criteria.taxon` rather than off the
/// QID. Both must therefore arrive as `None`, and neither may cost a round trip -- a `*` sent
/// as a name would find nothing and report that no taxon matched.
///
/// The transport is given no replies, so any request at all fails the test.
#[tokio::test]
async fn a_wildcard_and_an_empty_box_both_resolve_to_no_taxon() {
    let http = Scripted::new(Vec::new());

    for input in ["*", "  *  ", "", "   "] {
        let resolved = lotus_search::resolve_taxon(&http, input)
            .await
            .unwrap_or_else(|e| panic!("{input:?} must resolve without a lookup: {e}"));
        assert!(
            resolved.qid.is_none(),
            "{input:?} names no entity, so it resolves to no QID"
        );
        assert_eq!(
            http.call_count(),
            0,
            "{input:?} must not reach the endpoint at all"
        );
    }
}

/// An `InChIKey` in the structure box is looked up by `InChIKey`.
///
/// An `InChIKey` is three hyphen-separated blocks -- 14, 10 and 1 -- so this is the test
/// that the version block counts. `lotus-search` used to carry its own `looks_like_inchikey`
/// reading the blocks as `(Some, Some, None)`, exactly two of them, answering `false` for
/// every real `InChIKey`. That made this arm of `resolve_structure` unreachable and an
/// `InChIKey` fell through to the structure service, searched as if it were a SMILES.
///
/// The assertion is on the *query*, not the outcome: a wrong classifier with a right answer
/// is indistinguishable from the result, since the structure service would also have found
/// the compound eventually. Only the query records which question went out.
#[tokio::test]
async fn an_inchikey_in_the_structure_box_is_looked_up_by_inchikey() {
    const INCHIKEY: &str = "DBOVHQOUSDWAPQ-WTONXPSSSA-N";

    let http = Scripted::new(vec![(200, LOOKUP_CSV)]);

    let resolved = lotus_search::resolve_structure(&http, INCHIKEY)
        .await
        .expect("an InChIKey resolves");

    assert_eq!(
        resolved.compounds,
        vec!["Q7".to_string()],
        "the compound the key identifies is the result"
    );
    assert_eq!(
        resolved.smiles, "COc1ccccc1O",
        "and its structure is what is searched, not the key"
    );

    let queries = http.queries();
    assert_eq!(
        queries.len(),
        1,
        "one lookup answers both the compound and its structure"
    );
    for query in &queries {
        assert!(
            query.contains("wdt:P235"),
            "the identifier route queries the InChIKey property, but sent: {query}"
        );
        assert!(
            query.contains(&format!("VALUES ?name {{ \"{INCHIKEY}\" }}")),
            "the key itself is the value being matched, but sent: {query}"
        );
    }
}

/// The first block of an `InChIKey` names a 2D structure: every stereoisomer of it.
#[tokio::test]
async fn an_inchikey_first_block_finds_every_stereoisomer() {
    const STEREOISOMERS: &str = "compound_qid,compound_label,canonical_smiles,matched_by\n\
         7,L-form,CC(N)C(=O)O,inchikey_skeleton\n\
         8,D-form,CC(N)C(=O)O,inchikey_skeleton\n";
    let http = Scripted::new(vec![(200, STEREOISOMERS)]);

    let resolved = lotus_search::resolve_structure(&http, "QNAYBMKLOCPYGJ")
        .await
        .expect("a first block resolves");

    assert_eq!(resolved.compounds, vec!["Q7".to_string(), "Q8".to_string()]);
    let queries = http.queries();
    assert_eq!(queries.len(), 1);
    assert!(
        queries[0].contains(r#"STRSTARTS(STR(?name), "QNAYBMKLOCPYGJ-")"#),
        "the block is matched as a prefix ending at its hyphen, but sent: {}",
        queries[0]
    );
}

#[tokio::test]
async fn a_similarity_search_on_a_resolved_compound_sends_its_smiles_to_sachem() {
    let http = Scripted::new(vec![(200, LOOKUP_CSV), (200, ROWS_CSV), (200, COUNTS_CSV)]);
    let request = SearchRequest::new(
        SearchCriteria {
            structure: "Berberine".into(),
            structure_search: lotus_model::SmilesSearchType::Similarity,
            ..criteria("")
        },
        NOW,
    );

    let result = search(&http, &request).await.expect("the search succeeds");

    assert!(
        result.query.contains(r#"sachem:query "COc1ccccc1O""#),
        "Sachem must receive the resolved compound's SMILES rather than its name:\n{}",
        result.query
    );
    assert!(
        !result.query.contains("Berberine"),
        "the compound name must not be handed to Sachem:\n{}",
        result.query
    );
}

/// The two-block string that is *not* an `InChIKey` is not treated as one.
///
/// This is the other half of the same mistake and it is the reason the old
/// predicate could not just have been loosened: it accepted
/// `DBOVHQOUSDWAPQ-WTONXPSSSA`, which is an `InChIKey` missing its version block,
/// and would have sent it down the identifier route.
#[tokio::test]
async fn a_two_block_string_is_not_an_inchikey() {
    let http = Scripted::new(vec![(200, LOOKUP_CSV), (200, LOOKUP_CSV)]);

    assert!(
        !lotus_model::looks_like_inchikey("DBOVHQOUSDWAPQ-WTONXPSSSA"),
        "14 and 10 without the version block is not an InChIKey"
    );

    // And with nothing to reply, a structure search is attempted instead, which
    // is the behaviour the dead arm was hiding: the string reaches the structure
    // service rather than the identifier lookup.
    let outcome = lotus_search::resolve_structure(&http, "DBOVHQOUSDWAPQ-WTONXPSSSA").await;
    assert!(
        outcome.is_ok(),
        "expected structure resolution to succeed via structure lookup, got {outcome:?}"
    );
    assert!(
        http.queries()
            .iter()
            .any(|q| q.contains("idsm") || q.contains("sachem")),
        "a string with no version block must take the structure service route: {:?}",
        http.queries()
    );
}

// `execute_streaming` has its own copy of the retry decision that `execute` has, and the
// three tests above all reach `execute` through `search`, which reads the whole body.
// Nothing reached the streaming copy, so its decision was unverified: a transport could
// have been sent a rejected query twice, a failing one not at all, or a query that
// should have fallen back to WDQS not falling back, with the suite green throughout.
//
// `search_columnar` is the caller that matters -- `execute_streaming_with_fallback` is
// how every large result set is fetched -- so this is where a mistake is expensive
// rather than theoretical.
//
// Three statuses, because the code draws three: `500` is retryable, `502` is retryable
// *and* endpoint-unavailable, `400` is neither.

/// Read a `StreamAnswer` to the end, so a test can assert the body survived.
async fn drain(mut answer: lotus_search::StreamAnswer) -> String {
    let mut body = String::new();
    while let Some(chunk) = answer.chunks.next_chunk().await.expect("a scripted chunk") {
        body.push_str(&String::from_utf8_lossy(&chunk));
    }
    body
}

/// A failing endpoint is tried again on the streaming path, exactly as on the
/// buffered one.
///
/// `500` is retryable, so `retry_once` performs a second attempt and stops before
/// a third. The count is what makes this a test of the retry helper rather than
/// of the transport.
#[tokio::test]
async fn a_failing_endpoint_is_retried_once_on_the_streaming_path() {
    let http = Scripted::new(vec![(500, "boom"), (500, "boom again")]);

    let outcome = lotus_search::execute_streaming(
        &http,
        lotus_search::Endpoint::new(lotus_search::Service::Qlever),
        "SELECT * WHERE { ?s ?p ?o }",
        lotus_search::ResponseFormat::Csv,
    )
    .await;

    assert!(
        outcome.is_err(),
        "two failures and no third attempt is an error"
    );
    assert_eq!(
        http.call_count(),
        2,
        "a retryable failure is worth exactly one more attempt"
    );
}

/// A rejected query is not retried, even on the streaming path.
///
/// A `400` is the endpoint saying it will not answer this query. Asking again
/// costs a round trip and returns the same answer, and the error the caller sees
/// is the one it would have seen immediately.
#[tokio::test]
async fn a_rejected_query_is_sent_once_and_not_retried_when_streaming() {
    let http = Scripted::new(vec![(400, "malformed query")]);

    let outcome = lotus_search::execute_streaming(
        &http,
        lotus_search::Endpoint::new(lotus_search::Service::Qlever),
        "SELECT * WHERE {",
        lotus_search::ResponseFormat::Csv,
    )
    .await;

    match outcome {
        Ok(_) => panic!("a rejected query must not produce a result"),
        Err(error) => assert_eq!(
            error.status(),
            Some(400),
            "the caller's error is the rejection itself"
        ),
    }
    assert_eq!(
        http.call_count(),
        1,
        "a query the endpoint refused must not be sent again"
    );
}

/// A retry invokes `Http::pause` with the 400ms backoff before the second attempt.
#[tokio::test]
async fn a_retry_waits_before_it_happens() {
    let http = Scripted::new(vec![(500, "boom"), (200, LOOKUP_CSV)]).with_pause();

    let answer = lotus_search::execute_streaming(
        &http,
        lotus_search::Endpoint::new(lotus_search::Service::Qlever),
        "SELECT * WHERE { ?s ?p ?o }",
        lotus_search::ResponseFormat::Csv,
    )
    .await;

    assert!(answer.is_ok(), "the second attempt succeeds");
    assert_eq!(
        http.pauses(),
        vec![std::time::Duration::from_millis(400)],
        "a retry must pause for the 400ms backoff before the second attempt"
    );
}

/// An unreachable `QLever` falls back to `WDQS` on the streaming path.
///
/// `502` is both retryable and endpoint-unavailable, so it exercises the retry
/// and the fallback together: two attempts at `QLever`, then the rewritten query
/// at the second service. The assertion that the third query went to a different
/// host is what makes this a test of the fallback rather than of the retry.
#[tokio::test]
async fn an_unreachable_qlever_falls_back_to_wikidata_when_streaming() {
    let http = Scripted::new(vec![
        (502, "bad gateway"),
        (502, "bad gateway"),
        (200, LOOKUP_CSV),
    ]);

    let answer = lotus_search::execute_streaming_with_fallback(
        &http,
        "SELECT * WHERE { ?s wdt:P31 wd:Q16521 }",
        lotus_search::ResponseFormat::Csv,
    )
    .await;

    assert!(answer.is_ok(), "the fallback endpoint answers");
    assert_eq!(
        drain(answer.expect("checked")).await.trim(),
        LOOKUP_CSV.trim(),
        "the body that arrives is the one the fallback service sent"
    );

    let endpoints = http.endpoints();
    assert!(
        endpoints.len() >= 3,
        "two attempts at QLever and then the fallback, got {endpoints:?}"
    );
    assert!(
        endpoints[..2].iter().all(|url| url.contains("qlever")),
        "the first two attempts are QLever's, got {endpoints:?}"
    );
    assert!(
        endpoints[2].contains("wikidata"),
        "the third is the fallback service, got {endpoints:?}"
    );
}

/// A rejected query is not run a second time against `WDQS`.
///
/// This is the fallback guard, and it is a different decision from the retry one:
/// the query was refused as malformed, so `WDQS` would refuse it too, having
/// spent a round trip and the caller's time to arrive at the same answer.
#[tokio::test]
async fn a_rejected_query_is_not_re_run_against_the_fallback_when_streaming() {
    let http = Scripted::new(vec![(400, "malformed query")]);

    let outcome = lotus_search::execute_streaming_with_fallback(
        &http,
        "SELECT * WHERE {",
        lotus_search::ResponseFormat::Csv,
    )
    .await;

    assert!(outcome.is_err(), "the rejection stands");
    assert_eq!(
        http.call_count(),
        1,
        "a refused query must not be sent to a second service, which would refuse it too"
    );
}

/// A successful streaming answer arrives in the pieces it was sent in.
///
/// The whole reason `StreamAnswer` exists is that the payload is never assembled,
/// so a test that only checked the joined text would pass for a reader that
/// buffered everything -- which is the thing that runs out of memory.
#[tokio::test]
async fn a_streamed_body_is_read_in_pieces_and_joins_to_the_same_text() {
    let body = "compound,compoundLabel\nQ1,Quercetin\n";
    let http = Scripted::with_chunk_size(vec![(200, body)], 8);

    let answer = lotus_search::execute_streaming(
        &http,
        lotus_search::Endpoint::new(lotus_search::Service::Qlever),
        "SELECT * WHERE { ?s ?p ?o }",
        lotus_search::ResponseFormat::Csv,
    )
    .await;

    let mut answer = match answer {
        Ok(answer) => answer,
        Err(error) => panic!("the scripted response streams: {error:?}"),
    };

    // Count the chunks on the way past, so "it was read in pieces" is asserted
    // rather than inferred from the joined text matching.
    let mut pieces = 0;
    let mut joined = String::new();
    while let Some(chunk) = answer.chunks.next_chunk().await.expect("a scripted chunk") {
        pieces += 1;
        joined.push_str(&String::from_utf8_lossy(&chunk));
    }

    assert!(
        pieces > 1,
        "an 8-byte chunk size over {body:?} must take several reads, took {pieces}"
    );
    assert_eq!(
        joined, body,
        "the pieces reassemble to the body that was sent"
    );
}

/// A `StreamAnswer` describes where it came from and not what it is carrying.
///
/// The doc comment on that `Debug` impl says the body is not read, because
/// reading it to describe it would defeat the point of having streamed it. That
/// is a property of the *implementation*, and the only way to hold it is to look
/// at the output: the endpoint appears, and nothing from the body does.
///
/// A `Debug` that returned `Ok(())` prints nothing at all, which is not a
/// formatting preference -- it is the difference between a log line naming the
/// service and a log line with a hole in it.
#[tokio::test]
async fn a_stream_answer_names_its_endpoint_and_not_its_body() {
    let http = Scripted::with_chunk_size(vec![(200, LOOKUP_CSV)], 8);

    let answer = lotus_search::execute_streaming(
        &http,
        lotus_search::Endpoint::new(lotus_search::Service::Qlever),
        "SELECT * WHERE { ?s ?p ?o }",
        lotus_search::ResponseFormat::Csv,
    )
    .await;

    let answer = match answer {
        Ok(answer) => answer,
        Err(error) => panic!("the scripted response streams: {error:?}"),
    };
    let rendered = format!("{answer:?}");

    assert!(
        rendered.contains("qlever"),
        "the service that answered is the useful half of the line, got {rendered:?}"
    );
    assert!(
        !rendered.contains("Berberine"),
        "the body must not be read to describe the answer, got {rendered:?}"
    );
}

#[tokio::test]
async fn an_unmatched_compound_name_or_inchikey_is_rejected_in_resolve_inputs() {
    let empty_lookup = "compound_qid,compound_label,canonical_smiles,matched_by\n";

    let http_name = Scripted::new(vec![(200, empty_lookup), (200, empty_lookup)]);
    let err_name = lotus_search::resolve_inputs(
        &http_name,
        &SearchCriteria {
            structure: "amarogentina".into(),
            ..criteria("")
        },
    )
    .await
    .expect_err("an unmatched compound name must fail before Sachem");
    assert!(
        err_name
            .to_string()
            .contains("no compound in Wikidata for 'amarogentina'"),
        "got: {err_name}"
    );

    let http_key = Scripted::new(vec![(200, empty_lookup)]);
    let err_key = lotus_search::resolve_inputs(
        &http_key,
        &SearchCriteria {
            structure: "DBOVHQOUSDWAPQ-WTONXPSSSA-N".into(),
            ..criteria("")
        },
    )
    .await
    .expect_err("an unmatched InChIKey must fail before Sachem");
    assert!(
        err_key
            .to_string()
            .contains("no compound in Wikidata for 'DBOVHQOUSDWAPQ-WTONXPSSSA-N'"),
        "got: {err_key}"
    );
}

#[tokio::test]
async fn a_qid_in_the_structure_box_fetches_its_smiles_only_for_non_exact_searches() {
    let http_exact = Scripted::new(Vec::new());
    let exact = lotus_search::resolve_inputs(
        &http_exact,
        &SearchCriteria {
            structure: "q23118".into(),
            structure_search: lotus_model::SmilesSearchType::Exact,
            ..criteria("")
        },
    )
    .await
    .expect("exact QID needs no network call");
    assert_eq!(http_exact.call_count(), 0);
    assert_eq!(exact.compounds, vec!["Q23118".to_string()]);
    assert_eq!(exact.smiles, None);

    let http_sim = Scripted::new(vec![(200, LOOKUP_CSV)]);
    let sim = lotus_search::resolve_inputs(
        &http_sim,
        &SearchCriteria {
            structure: "q23118".into(),
            structure_search: lotus_model::SmilesSearchType::Similarity,
            ..criteria("")
        },
    )
    .await
    .expect("similarity QID resolves its canonical SMILES");
    assert_eq!(http_sim.call_count(), 1);
    assert_eq!(sim.smiles.as_deref(), Some("COc1ccccc1O"));

    let empty_lookup = "compound_qid,compound_label,canonical_smiles,matched_by\n";
    let http_missing = Scripted::new(vec![(200, empty_lookup)]);
    let err = lotus_search::resolve_inputs(
        &http_missing,
        &SearchCriteria {
            structure: "Q999999999".into(),
            structure_search: lotus_model::SmilesSearchType::Substructure,
            ..criteria("")
        },
    )
    .await
    .expect_err("a QID with no structure in Wikidata cannot run a substructure search");
    assert!(
        err.to_string()
            .contains("no compound structure in Wikidata for 'Q999999999'"),
        "got: {err}"
    );
}

#[tokio::test]
async fn inputs_require_lookup_matches_resolve_inputs_network_calls() {
    use lotus_model::SmilesSearchType;

    const REF_CSV: &str = "ref\nhttp://www.wikidata.org/entity/Q108766178\n";

    let structures = [
        "",
        "   ",
        "q23118",
        "  Q23118  ",
        "DBOVHQOUSDWAPQ-WTONXPSSSA-N",
        "Berberine",
        "c1ccccc1",
        MOLFILE,
    ];
    let modes = [
        SmilesSearchType::Exact,
        SmilesSearchType::Substructure,
        SmilesSearchType::Similarity,
    ];
    let references = ["", "Q108766178", "10.7554/eLife.70780"];

    for structure in structures {
        for mode in modes {
            for reference in references {
                let crit = SearchCriteria {
                    structure: structure.into(),
                    structure_search: mode,
                    reference: reference.into(),
                    ..criteria("")
                };
                let predicted = lotus_search::inputs_require_lookup(&crit);
                let struct_trimmed = lotus_model::normalize_structure(structure);
                let s_trimmed = struct_trimmed.trim();
                let needs_struct = !s_trimmed.is_empty()
                    && if mode == SmilesSearchType::Exact {
                        !lotus_model::is_qid(s_trimmed)
                    } else {
                        lotus_model::is_qid(s_trimmed)
                            || lotus_model::looks_like_inchikey(s_trimmed)
                            || lotus_model::could_be_a_compound_name(s_trimmed)
                    };
                let needs_ref =
                    !reference.trim().is_empty() && !lotus_model::is_qid(reference.trim());

                let mut replies = Vec::new();
                if needs_struct {
                    replies.push((200, LOOKUP_CSV));
                }
                if needs_ref {
                    replies.push((200, REF_CSV));
                }
                let http = Scripted::new(replies);
                lotus_search::resolve_inputs(&http, &crit)
                    .await
                    .unwrap_or_else(|e| {
                        panic!(
                            "resolve_inputs failed for structure={structure:?} mode={mode:?} reference={reference:?}: {e}"
                        )
                    });
                assert_eq!(
                    http.call_count() > 0,
                    predicted,
                    "inputs_require_lookup disagreed with resolve_inputs for structure={structure:?} mode={mode:?} reference={reference:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn non_exact_raw_smiles_and_molfile_skip_remote_sachem_lookup() {
    for mode in [
        lotus_model::SmilesSearchType::Substructure,
        lotus_model::SmilesSearchType::Similarity,
    ] {
        for structure in ["c1ccccc1", MOLFILE] {
            let crit = SearchCriteria {
                structure: structure.into(),
                structure_search: mode,
                ..criteria("")
            };
            assert!(!lotus_search::inputs_require_lookup(&crit));
            let http = Scripted::new(Vec::new());
            let resolved = lotus_search::resolve_inputs(&http, &crit)
                .await
                .expect("raw non-exact structure needs zero lookup calls");
            assert_eq!(http.call_count(), 0);
            assert_eq!(resolved.compounds, Vec::<String>::new());
            assert_eq!(resolved.smiles, None);
        }
    }
}

#[tokio::test]
async fn structureless_identifiers_and_names_fail_before_sachem_in_non_exact_modes() {
    let no_smiles = "compound_qid,compound_label,canonical_smiles,matched_by\n18216,aspirin,,hit\n";
    for input in ["BCNOPSFIHKUVWY", "DBOVHQOUSDWAPQ-WTONXPSSSA-N", "Aspirin"] {
        let http = Scripted::new(vec![(200, no_smiles)]);
        let err = lotus_search::resolve_inputs(
            &http,
            &SearchCriteria {
                structure: input.into(),
                structure_search: lotus_model::SmilesSearchType::Similarity,
                ..criteria("")
            },
        )
        .await
        .expect_err("identifier or name lacking SMILES must not be passed to Sachem");
        assert!(
            err.to_string()
                .contains(&format!("no compound structure in Wikidata for '{input}'")),
            "input={input} got: {err}"
        );
    }
}

#[tokio::test]
async fn resolve_reference_picks_lowest_numeric_qid_independently_of_row_order() {
    let csv =
        "ref\nhttp://www.wikidata.org/entity/Q900000\nhttp://www.wikidata.org/entity/Q20001\n";
    let http = Scripted::new(vec![(200, csv)]);
    let resolved = lotus_search::resolve_reference(&http, "10.1000/dup")
        .await
        .expect("duplicate DOI resolves deterministically");
    assert_eq!(resolved, vec!["Q20001", "Q900000"]);
}

#[tokio::test]
async fn resolve_structure_picks_lowest_numeric_qid_independently_of_row_order() {
    let csv = "compound_qid,compound_label,canonical_smiles,matched_by\n\
900000,Beta,CCO,label\n\
20001,Alpha,CC,label\n";
    let http = Scripted::new(vec![(200, csv)]);
    let resolved = lotus_search::resolve_structure(&http, "carnosol")
        .await
        .expect("compound lookup resolves deterministically");
    assert_eq!(resolved.compounds, vec!["Q20001", "Q900000"]);
    assert_eq!(resolved.smiles, "CC");
}
