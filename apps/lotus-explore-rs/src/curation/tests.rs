// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `curation`, in their own file.

#![allow(clippy::expect_used)]
#![allow(clippy::indexing_slicing)]

use crate::curation::share_links::{
    CURATION_ROWS_PARAM, build_curation_share_url, curation_rows_from_query_params,
};
use crate::features::curation::services::inputs::example_rows;
use crate::i18n::Locale;
use lotus_curation::CurationInputRow;
use std::collections::BTreeMap;

#[test]
fn the_example_rows_are_well_formed() {
    let rows = example_rows();
    assert_eq!(rows.len(), 3);
    for r in &rows {
        assert!(!r.name.trim().is_empty(), "example name: {:?}", r.name);
        assert!(!r.smiles.trim().is_empty(), "example smiles: {:?}", r.name);
        assert!(r.taxon.is_some(), "example taxon: {:?}", r.name);
        assert!(r.doi.is_some(), "example doi: {:?}", r.name);
    }
}

#[test]
fn curation_share_params_roundtrip_rows() {
    let rows = vec![
        CurationInputRow {
            name: "Compound A".to_string(),
            smiles: "CCO".to_string(),
            taxon: Some("Gentiana lutea".to_string()),
            doi: Some("10.1000/ABC".to_string()),
            status: None,
        },
        CurationInputRow {
            name: "Compound B".to_string(),
            smiles: "C1=CC=CC=C1".to_string(),
            taxon: None,
            doi: None,
            status: None,
        },
    ];
    let mut params = BTreeMap::new();
    params.insert(
        CURATION_ROWS_PARAM.to_string(),
        serde_json::to_string(&rows).expect("rows json"),
    );
    assert_eq!(curation_rows_from_query_params(&params), rows);
}

#[test]
fn curation_share_url_contains_route_and_autorun() {
    let rows = vec![CurationInputRow {
        name: "Compound A".to_string(),
        smiles: "CCO".to_string(),
        taxon: None,
        doi: None,
        status: None,
    }];
    let url = build_curation_share_url(&rows, Locale::Fr, true).expect("share url");
    assert!(url.starts_with("/curation?"));
    assert!(!url.contains("view="));
    assert!(url.contains("lang=fr"));

    assert!(url.contains("curation_run=true"));
    assert!(url.contains("curation_rows="));
}
