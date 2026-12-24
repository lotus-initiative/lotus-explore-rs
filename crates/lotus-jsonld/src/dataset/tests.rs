// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for the dataset documents, in their own file.

#![allow(clippy::expect_used, clippy::indexing_slicing)]

use super::*;
use crate::Profile;
use crate::profile::check;
use lotus_model::CompoundEntry;
use std::sync::Arc;

fn rows() -> Vec<CompoundEntry> {
    vec![CompoundEntry {
        compound_qid: Arc::from("Q1"),
        name: Arc::from("Quercetin"),
        ..CompoundEntry::default()
    }]
}

fn set<'a>(_rows: &'a [CompoundEntry], query: &'a str) -> ResultSet<'a> {
    ResultSet {
        query,
        taxon: "Gentiana lutea",
        query_hash: "abc",
        result_hash: "def",
        total_entries: 1234,
        generated: "2026-01-01T00:00:00Z",
    }
}

#[test]
fn a_result_set_conforms_on_the_dataset_profile() {
    let rows = rows();
    let node = result_set_jsonld(&set(&rows, "SELECT ?s WHERE {}"));
    let issues = check(&node, Profile::Dataset);
    assert!(
        issues.is_empty(),
        "expected zero violations and zero warnings: {issues:?}"
    );
    assert_eq!(
        node["distribution"][0]["encodingFormat"],
        json!(["text/csv", edam::FORMAT_CSV])
    );
}

#[test]
fn the_lotus_source_conforms_on_the_dataset_profile() {
    let node = dataset_jsonld();
    // LOTUS is a living graph with neither a version nor a publication date, and
    // the software's are not its own.
    let missing: Vec<_> = check(&node, Profile::Dataset)
        .into_iter()
        .map(|issue| (issue.severity, issue.property))
        .collect();
    assert_eq!(
        missing,
        [
            (crate::Severity::Warning, "datePublished".to_string()),
            (crate::Severity::Warning, "version".to_string()),
        ]
    );
    assert_eq!(
        node["@context"],
        json!(["https://schema.org/", {"dct": "http://purl.org/dc/terms/"}])
    );
    assert_eq!(
        node["distribution"][0]["encodingFormat"],
        json!(["application/sparql-query", edam::FORMAT_SPARQL])
    );
    assert_eq!(
        node["distribution"][0]["contentUrl"],
        json!("https://query-next.wikidata.org/sparql")
    );
}

#[test]
fn a_distribution_declares_format_without_nonexistent_download_urls() {
    let rows = rows();
    let node = result_set_jsonld(&set(&rows, "SELECT ?s WHERE {}"));
    for download in node["distribution"].as_array().expect("an array") {
        let obj = download.as_object().expect("DataDownload object");
        assert_eq!(download["@type"], json!("DataDownload"));
        assert!(download["encodingFormat"].is_array());
        assert_eq!(
            obj.len(),
            2,
            "static GitHub Pages host has only @type and encodingFormat, with no live download endpoint: {download}"
        );
    }
}

#[test]
fn the_url_is_stable_for_the_same_query_hash() {
    let rows = rows();
    let first = result_set_jsonld(&set(&rows, "SELECT ?s WHERE {}"));
    let second = result_set_jsonld(&set(&rows, "a different query"));
    assert_eq!(first["@id"], second["@id"], "the hash, not the query text");
}

#[test]
fn a_taxon_name_becomes_a_url_slug() {
    let rows = rows();
    let node = result_set_jsonld(&set(&rows, "SELECT ?s WHERE {}"));
    assert_eq!(
        node["@id"],
        json!("https://lotus-initiative.github.io/lotus-explore-rs/#dataset/gentiana-lutea/abc")
    );
}

#[test]
fn an_empty_taxon_reads_as_all_organisms() {
    let rows = rows();
    let mut s = set(&rows, "SELECT ?s WHERE {}");
    s.taxon = "";
    let node = result_set_jsonld(&s);
    assert!(
        node["name"]
            .as_str()
            .expect("a name")
            .contains("all organisms")
    );
    assert_eq!(
        node["@id"],
        json!("https://lotus-initiative.github.io/lotus-explore-rs/#dataset/all-taxa/abc")
    );
}

#[test]
fn the_reported_total_is_used_rather_than_the_rows_returned() {
    // The rows are a page; the total describes the set.
    let rows = rows();
    let node = result_set_jsonld(&set(&rows, "SELECT ?s WHERE {}"));
    assert!(
        node["description"]
            .as_str()
            .expect("a description")
            .contains("1234"),
        "got: {}",
        node["description"]
    );
}

#[test]
fn the_citation_is_the_lotus_paper() {
    let node = dataset_jsonld();
    assert_eq!(
        node["citation"]["identifier"],
        json!("https://doi.org/10.7554/eLife.70780")
    );
}

#[test]
fn an_absent_taxon_is_shown_as_all_organisms() {
    // Two spellings of "no taxon": an empty cell and the `*` the SPARQL uses
    // for a wildcard. Both mean the same thing to a reader, so both are
    // written the same way.
    for wildcard in ["", "*"] {
        assert_eq!(display_taxon(wildcard), "all organisms", "{wildcard:?}");
    }
    assert_eq!(
        display_taxon("Q16521"),
        "Q16521",
        "a real taxon is shown as itself"
    );
}

#[test]
fn empty_or_punctuation_only_taxon_falls_back_to_query_slug() {
    let rows = rows();
    let rs = ResultSet {
        taxon: "!!!",
        ..set(&rows, "SELECT ?s WHERE {}")
    };
    let node = result_set_jsonld(&rs);
    assert_eq!(
        node["@id"],
        json!("https://lotus-initiative.github.io/lotus-explore-rs/#dataset/query/abc"),
        "punctuation-only taxon label must fall back to query slug"
    );
}

#[test]
fn dataset_and_result_set_include_edam_topics_in_about() {
    let expected = json!([
        { "@type": "DefinedTerm", "@id": edam::TOPIC_SMALL_MOLECULES, "name": "Small molecules" },
        { "@type": "DefinedTerm", "@id": edam::TOPIC_CHEMINFORMATICS, "name": "Cheminformatics" },
        { "@type": "DefinedTerm", "@id": edam::TOPIC_METABOLOMICS, "name": "Metabolomics" },
        { "@type": "DefinedTerm", "@id": edam::TOPIC_TAXONOMY, "name": "Taxonomy" },
    ]);
    assert_eq!(dataset_jsonld()["about"], expected);
    let rows = rows();
    assert_eq!(
        result_set_jsonld(&set(&rows, "SELECT ?s WHERE {}"))["about"],
        expected
    );
}

#[test]
fn dataset_identifier_uses_uri_wildcard_slug_distinct_ids_and_query_metadata() {
    let ds = dataset_jsonld();
    assert_eq!(
        ds["identifier"][0]["value"],
        json!(wikidata_uri(LOTUS_WIKIDATA_QID)),
        "wikidata valueType=uri identifier must emit the entity URI, not bare QID"
    );
    let catalog = ds["includedInDataCatalog"].clone();
    assert_ne!(
        ds["@id"], catalog["@id"],
        "Dataset and DataCatalog need distinct @id fragments"
    );
    assert_ne!(
        ds["@id"],
        crate::software_jsonld(&SOFTWARE)["@id"],
        "Dataset and SoftwareApplication need distinct @id fragments"
    );
    let catalog_issues = check(&crate::data_catalog_jsonld(), Profile::DataCatalog);
    assert!(
        !catalog_issues
            .iter()
            .any(|i| i.severity == crate::Severity::Violation),
        "data_catalog_jsonld must satisfy DataCatalog required properties: {catalog_issues:?}"
    );

    let rows = rows();
    let wildcard_rs = result_set_jsonld(&ResultSet {
        taxon: "*",
        ..set(&rows, "SELECT ?s WHERE {}")
    });
    assert_eq!(
        wildcard_rs["@id"],
        json!("https://lotus-initiative.github.io/lotus-explore-rs/#dataset/all-taxa/abc"),
        "wildcard '*' taxon must map to all-taxa slug"
    );
    assert_eq!(
        wildcard_rs["additionalProperty"][0]["propertyID"],
        json!("sparqlQuery")
    );
    assert_eq!(
        wildcard_rs["additionalProperty"][0]["value"],
        json!("SELECT ?s WHERE {}")
    );
    assert_eq!(
        wildcard_rs["additionalProperty"][0]["encodingFormat"],
        json!(edam::FORMAT_SPARQL)
    );
    let blank_q = result_set_jsonld(&set(&rows, "   "));
    assert!(
        blank_q.get("additionalProperty").is_none(),
        "blank query must omit additionalProperty"
    );
}
