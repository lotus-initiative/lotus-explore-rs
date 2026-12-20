// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

//! The live contract: what the public endpoints answer today.
//!
//! Every test here is `#[ignore]`d, so `cargo test` never touches the
//! network. The weekly `live-contract` workflow runs them with `--ignored`,
//! one at a time and spaced out. A failure there means the world moved: a
//! query shape `QLever` no longer answers, a fallback `WDQS` no longer accepts,
//! or error wording the transport no longer recognises. It never blocks a
//! merge.
//!
//! Each query is narrowed to one genus and capped, so the whole run costs the
//! endpoints a few seconds.

#![allow(unused_crate_dependencies, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use lotus_model::{SearchCriteria, SmilesSearchType};
use lotus_query::{
    all_compounds_query, compound_inchikey_query, compound_inchikey_skeleton_query,
    compounds_by_taxon_query, counts_query, limit_query, occurrences_query, reference_by_doi_query,
    structure_search_query, wdqs_fallback, with_filters,
};
use lotus_search::reqwest_client::ReqwestClient;
use lotus_search::{Endpoint, FetchError, ResponseFormat, Service, execute};

/// Gentiana lutea: a few hundred rows, answered in well under a second.
const TAXON: &str = "Q158572";
/// Aspirin.
const INCHIKEY: &str = "BSYNRYMUTXBXSQ-UHFFFAOYSA-N";
const SKELETON: &str = "BSYNRYMUTXBXSQ";
const ROWS: usize = 20;
const YEAR: u16 = 2026;

const SPACING: Duration = Duration::from_secs(3);

async fn csv(service: Service, query: &str) -> String {
    tokio::time::sleep(SPACING).await;
    let http = ReqwestClient::new().expect("an HTTP client");
    let answer = execute(&http, Endpoint::new(service), query, ResponseFormat::Csv)
        .await
        .unwrap_or_else(|err| panic!("{} refused the query: {err}\n{query}", service.name()));
    answer.text().expect("CSV is UTF-8")
}

fn data_rows(csv: &str) -> usize {
    csv.lines().skip(1).filter(|line| !line.is_empty()).count()
}

fn header(csv: &str) -> &str {
    csv.lines().next().unwrap_or_default()
}

#[tokio::test]
#[ignore = "live network: run by the weekly live-contract workflow"]
async fn qlever_answers_a_taxon_search_with_every_column() {
    let body = csv(
        Service::Qlever,
        &limit_query(&compounds_by_taxon_query(TAXON), ROWS),
    )
    .await;
    assert!(data_rows(&body) > 0, "no rows for {TAXON}:\n{body}");
    for column in ["compound", "taxon", "ref_qid", "statement_id", "ref_year"] {
        assert!(
            header(&body).contains(column),
            "missing {column}: {}",
            header(&body)
        );
    }
}

#[tokio::test]
#[ignore = "live network: run by the weekly live-contract workflow"]
async fn qlever_answers_the_occurrence_and_count_rewrites() {
    let base = compounds_by_taxon_query(TAXON);
    let occurrences = csv(
        Service::Qlever,
        &limit_query(&occurrences_query(&base), ROWS),
    )
    .await;
    assert!(data_rows(&occurrences) > 0, "{occurrences}");

    let counts = csv(Service::Qlever, &counts_query(&base)).await;
    assert_eq!(data_rows(&counts), 1, "{counts}");
    assert!(header(&counts).contains("n_compounds"), "{counts}");
}

#[tokio::test]
#[ignore = "live network: run by the weekly live-contract workflow"]
async fn qlever_answers_the_whole_graph_shape_when_capped() {
    let body = csv(Service::Qlever, &limit_query(&all_compounds_query(), ROWS)).await;
    assert_eq!(data_rows(&body), ROWS, "{body}");
}

#[tokio::test]
#[ignore = "live network: run by the weekly live-contract workflow"]
async fn qlever_reaches_the_structure_service() {
    let query = structure_search_query(
        "CC(=O)Oc1ccccc1C(=O)O",
        SmilesSearchType::Similarity,
        0.9,
        None,
    );
    let body = csv(Service::Qlever, &limit_query(&query, ROWS)).await;
    assert!(
        data_rows(&body) > 0,
        "IDSM found nothing like aspirin:\n{body}"
    );
}

#[tokio::test]
#[ignore = "live network: run by the weekly live-contract workflow"]
async fn identifier_lookups_find_aspirin() {
    let exact = csv(Service::Qlever, &compound_inchikey_query(INCHIKEY)).await;
    assert!(exact.contains("18216"), "aspirin is Q18216:\n{exact}");

    let skeleton = csv(Service::Qlever, &compound_inchikey_skeleton_query(SKELETON)).await;
    assert!(skeleton.contains("18216"), "{skeleton}");
}

#[tokio::test]
#[ignore = "live network: run by the weekly live-contract workflow"]
async fn wdqs_answers_the_fallback_of_a_year_filtered_taxon_search() {
    let criteria = SearchCriteria {
        year_min: 1990,
        ..SearchCriteria::up_to_year(YEAR)
    };
    let filtered = with_filters(&compounds_by_taxon_query(TAXON), &criteria, YEAR);
    let (_, rewritten) = wdqs_fallback(&limit_query(&filtered, ROWS));
    let body = csv(Service::Wdqs, &rewritten).await;
    assert!(data_rows(&body) > 0, "{body}");
}

#[tokio::test]
#[ignore = "live network: run by the weekly live-contract workflow"]
async fn the_scholarly_graph_answers_a_doi_lookup() {
    let query = reference_by_doi_query("10.1021/JF60160A010");
    let (_, rewritten) = wdqs_fallback(&query);
    let body = csv(Service::Scholarly, &rewritten).await;
    assert!(data_rows(&body) > 0, "{body}");
}

#[tokio::test]
#[ignore = "live network: run by the weekly live-contract workflow"]
async fn a_malformed_query_is_an_http_error_not_a_timeout() {
    tokio::time::sleep(SPACING).await;
    let http = ReqwestClient::new().expect("an HTTP client");
    let err = execute(
        &http,
        Endpoint::new(Service::Qlever),
        "SELECT ?x WHERE { ?x",
        ResponseFormat::Csv,
    )
    .await
    .expect_err("a malformed query is refused");
    assert!(
        matches!(err, FetchError::Http { status: 400, .. }),
        "QLever's wording for a parse error is no longer classified as one: {err:?}"
    );
}
