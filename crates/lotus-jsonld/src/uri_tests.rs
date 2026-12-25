// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `lib`, in their own file.

#![allow(clippy::indexing_slicing)]

use super::*;
#[test]
fn each_uri_carries_its_own_identifier() {
    assert_eq!(wikidata_uri("Q1"), "http://www.wikidata.org/entity/Q1");
    assert_eq!(
        pubchem_uri("LFQSCWFLJHTTHZ-UHFFFAOYSA-N"),
        "https://pubchem.ncbi.nlm.nih.gov/compound/LFQSCWFLJHTTHZ-UHFFFAOYSA-N"
    );
    assert_eq!(
        doi_uri("10.1000/xyz").as_deref(),
        Some("https://doi.org/10.1000/xyz")
    );
    assert_eq!(
        doi_uri("https://doi.org/10.1000/xyz").as_deref(),
        Some("https://doi.org/10.1000/xyz"),
        "DOI resolver prefix should be stripped instead of doubled"
    );
    assert_eq!(
        doi_uri("http://dx.doi.org/10.1000/xyz").as_deref(),
        Some("https://doi.org/10.1000/xyz"),
        "legacy dx.doi.org prefix should be stripped"
    );
    assert_eq!(
        doi_uri(" doi:10.1000/xyz ").as_deref(),
        Some("https://doi.org/10.1000/xyz"),
        "doi: prefix and whitespace should be stripped"
    );
    assert_eq!(
        doi_uri("10.1002/(SICI)1097-0290(19991005)65:1<83::AID-BIT10>3.0.CO;2-J").as_deref(),
        Some("https://doi.org/10.1002/(SICI)1097-0290(19991005)65:1%3C83::AID-BIT10%3E3.0.CO;2-J"),
        "RFC 3987 disallowed characters in SICI DOIs must be percent-encoded"
    );
    assert_eq!(doi_uri(""), None);
    assert_eq!(doi_uri("doi:"), None);
    assert_eq!(doi_uri("https://doi.org/"), None);
}

#[test]
fn a_property_value_is_shaped_the_way_a_consumer_expects() {
    let value = property_value(
        "wikidata",
        "http://www.wikidata.org/entity/Q1",
        "uri",
        "http://wikiba.se/ontology#WikidataItem",
    );
    assert_eq!(value["@type"], "PropertyValue");
    assert_eq!(value["propertyID"], "wikidata");
    assert_eq!(value["valueType"], "uri");
    assert_eq!(value["value"], "http://www.wikidata.org/entity/Q1");
    assert_eq!(
        value["identifier"], "http://wikiba.se/ontology#WikidataItem",
        "the scheme travels as the identifier, which is where a consumer reads it"
    );
}

#[test]
fn compound_jsonld_sets_id_for_row() {
    let entry = lotus_model::CompoundEntry {
        compound_qid: std::sync::Arc::from("Q1"),
        ..lotus_model::CompoundEntry::default()
    };
    let entity = compound_jsonld(&entry);
    assert_eq!(entity["@id"], "http://www.wikidata.org/entity/Q1");
}
