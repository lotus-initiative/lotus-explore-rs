// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Fetch the twelve Wikidata SPARQL tables required to build the `PubChem` trees.

use lotus_query::{
    COMPOUND_CXSMILES_QUERY, COMPOUND_INCHIKEY_TAXON_QUERY, COMPOUND_LABEL_QUERY,
    COMPOUND_PARENT_QUERY, COMPOUND_SMARTS_QUERY, COMPOUND_SMILES_CAN_ALL_QUERY,
    COMPOUND_SMILES_ISO_ALL_QUERY, REFERENCE_DOI_COMPOUND_TAXON_QUERY,
    REFERENCE_PMID_COMPOUND_TAXON_QUERY, TAXON_NAME_QUERY, TAXON_NCBI_QUERY, TAXON_PARENT_QUERY,
    extract_qid,
};
use lotus_search::{Endpoint, Http};

use crate::pipeline::{ExportError, fetch_csv_bytes};

/// Typed row for `compound_taxon`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct CompoundTaxonRow {
    pub(super) compound: String,
    pub(super) inchikey: String,
    pub(super) taxon: String,
}

/// Typed row for two-column property and hierarchy tables (`key` is a QID).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct KeyValueRow {
    pub(super) key: String,
    pub(super) value: String,
}

/// Typed row for `compound_label`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct CompoundLabelRow {
    pub(super) compound: String,
    pub(super) label: String,
    pub(super) lang: String,
}

/// Typed row for `reference_doi` and `reference_pmid`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ReferenceRow {
    pub(super) compound: String,
    pub(super) taxon: String,
    pub(super) reference: String,
    pub(super) value: String,
}

/// All 12 tables fetched from Wikidata, in Python's `LOTUSData` order.
#[derive(Debug, Clone, Default)]
pub(super) struct PubChemData {
    pub(super) compound_taxon: Vec<CompoundTaxonRow>,
    pub(super) taxon_ncbi: Vec<KeyValueRow>,
    pub(super) taxon_name: Vec<KeyValueRow>,
    pub(super) taxon_parent: Vec<KeyValueRow>,
    pub(super) compound_smiles_can: Vec<KeyValueRow>,
    pub(super) compound_smiles_iso: Vec<KeyValueRow>,
    pub(super) compound_smarts: Vec<KeyValueRow>,
    pub(super) compound_cxsmiles: Vec<KeyValueRow>,
    pub(super) compound_label: Vec<CompoundLabelRow>,
    pub(super) compound_parent: Vec<KeyValueRow>,
    pub(super) reference_doi: Vec<ReferenceRow>,
    pub(super) reference_pmid: Vec<ReferenceRow>,
}

/// The number of sequential HTTP fetches [`run_pubchem_tree`](super::run_pubchem_tree) performs
/// (12 SPARQL tables plus the `NPClassifier` cache CSV).
pub const PUBCHEM_TREE_QUERY_COUNT: u64 = 13;

fn parse_typed_csv<T>(
    bytes: &[u8],
    map_row: impl Fn(&csv::StringRecord, &csv::StringRecord) -> Option<T>,
) -> Result<Vec<T>, csv::Error> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(bytes);
    let headers = reader.headers()?.clone();
    let mut record = csv::StringRecord::new();
    let mut rows = Vec::new();
    while reader.read_record(&mut record)? {
        if let Some(row) = map_row(&headers, &record) {
            rows.push(row);
        }
    }
    Ok(rows)
}

fn col_index(headers: &csv::StringRecord, name: &str) -> Option<usize> {
    headers.iter().position(|h| h == name)
}

fn field(record: &csv::StringRecord, idx: Option<usize>) -> &str {
    idx.and_then(|i| record.get(i)).unwrap_or("")
}

fn qid_field(record: &csv::StringRecord, idx: Option<usize>) -> String {
    extract_qid(field(record, idx)).to_string()
}

fn parse_kv_csv(
    bytes: &[u8],
    key_col: &str,
    value_col: &str,
    value_is_qid: bool,
) -> Result<Vec<KeyValueRow>, csv::Error> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(bytes);
    let headers = reader.headers()?.clone();
    let key_idx = col_index(&headers, key_col);
    let val_idx = col_index(&headers, value_col);
    let mut record = csv::StringRecord::new();
    let mut rows = Vec::new();
    while reader.read_record(&mut record)? {
        let key = qid_field(&record, key_idx);
        let value = if value_is_qid {
            qid_field(&record, val_idx)
        } else {
            field(&record, val_idx).to_owned()
        };
        rows.push(KeyValueRow { key, value });
    }
    Ok(rows)
}

fn parse_reference_csv(bytes: &[u8], value_col: &str) -> Result<Vec<ReferenceRow>, csv::Error> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(bytes);
    let headers = reader.headers()?.clone();
    let c_idx = col_index(&headers, "compound");
    let t_idx = col_index(&headers, "taxon");
    let r_idx = col_index(&headers, "reference");
    let v_idx = col_index(&headers, value_col);
    let mut record = csv::StringRecord::new();
    let mut rows = Vec::new();
    while reader.read_record(&mut record)? {
        rows.push(ReferenceRow {
            compound: qid_field(&record, c_idx),
            taxon: qid_field(&record, t_idx),
            reference: qid_field(&record, r_idx),
            value: field(&record, v_idx).to_owned(),
        });
    }
    Ok(rows)
}

fn parse_compound_taxon_csv(bytes: &[u8]) -> Result<Vec<CompoundTaxonRow>, csv::Error> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(bytes);
    let headers = reader.headers()?.clone();
    let c_idx = col_index(&headers, "compound");
    let i_idx = col_index(&headers, "compound_inchikey");
    let t_idx = col_index(&headers, "taxon");
    let mut record = csv::StringRecord::new();
    let mut rows = Vec::new();
    while reader.read_record(&mut record)? {
        rows.push(CompoundTaxonRow {
            compound: qid_field(&record, c_idx),
            inchikey: field(&record, i_idx).to_owned(),
            taxon: qid_field(&record, t_idx),
        });
    }
    Ok(rows)
}

fn parse_compound_label_csv(bytes: &[u8]) -> Result<Vec<CompoundLabelRow>, csv::Error> {
    parse_typed_csv(bytes, |headers, record| {
        Some(CompoundLabelRow {
            compound: qid_field(record, col_index(headers, "compound")),
            label: field(record, col_index(headers, "compound_label")).to_owned(),
            lang: field(record, col_index(headers, "lang")).to_owned(),
        })
    })
}

async fn fetch_bytes<H: Http>(
    http: &H,
    endpoint: &Endpoint,
    query: &'static str,
    name: &'static str,
    on_progress: &mut impl FnMut(&'static str),
) -> Result<Vec<u8>, ExportError> {
    on_progress(name);
    fetch_csv_bytes(http, endpoint, query).await
}

/// Fetch all 12 Wikidata tables through the injected transport directly into typed structs.
pub(super) async fn fetch_all_pubchem_data<H: Http>(
    http: &H,
    endpoint: &Endpoint,
    on_progress: &mut impl FnMut(&'static str),
) -> Result<PubChemData, ExportError> {
    macro_rules! kv {
        ($q:ident, $name:literal, $k:literal, $v:literal, $is_qid:expr) => {
            parse_kv_csv(
                &fetch_bytes(http, endpoint, $q, $name, on_progress).await?,
                $k,
                $v,
                $is_qid,
            )?
        };
    }

    Ok(PubChemData {
        compound_taxon: parse_compound_taxon_csv(
            &fetch_bytes(
                http,
                endpoint,
                COMPOUND_INCHIKEY_TAXON_QUERY,
                "compound_taxon",
                on_progress,
            )
            .await?,
        )?,
        taxon_ncbi: kv!(TAXON_NCBI_QUERY, "taxon_ncbi", "taxon", "taxon_ncbi", false),
        taxon_name: kv!(TAXON_NAME_QUERY, "taxon_name", "taxon", "taxon_name", false),
        taxon_parent: kv!(
            TAXON_PARENT_QUERY,
            "taxon_parent",
            "taxon",
            "taxon_parent",
            true
        ),
        compound_smiles_can: kv!(
            COMPOUND_SMILES_CAN_ALL_QUERY,
            "compound_smiles_can",
            "compound",
            "compound_smiles_can",
            false
        ),
        compound_smiles_iso: kv!(
            COMPOUND_SMILES_ISO_ALL_QUERY,
            "compound_smiles_iso",
            "compound",
            "compound_smiles_iso",
            false
        ),
        compound_smarts: kv!(
            COMPOUND_SMARTS_QUERY,
            "compound_smarts",
            "compound",
            "compound_smarts",
            false
        ),
        compound_cxsmiles: kv!(
            COMPOUND_CXSMILES_QUERY,
            "compound_cxsmiles",
            "compound",
            "compound_cxsmiles",
            false
        ),
        compound_label: parse_compound_label_csv(
            &fetch_bytes(
                http,
                endpoint,
                COMPOUND_LABEL_QUERY,
                "compound_label",
                on_progress,
            )
            .await?,
        )?,
        compound_parent: kv!(
            COMPOUND_PARENT_QUERY,
            "compound_parent",
            "compound",
            "compound_parent",
            true
        ),
        reference_doi: parse_reference_csv(
            &fetch_bytes(
                http,
                endpoint,
                REFERENCE_DOI_COMPOUND_TAXON_QUERY,
                "reference_doi",
                on_progress,
            )
            .await?,
            "doi",
        )?,
        reference_pmid: parse_reference_csv(
            &fetch_bytes(
                http,
                endpoint,
                REFERENCE_PMID_COMPOUND_TAXON_QUERY,
                "reference_pmid",
                on_progress,
            )
            .await?,
            "pmid",
        )?,
    })
}
