// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Per-QID indexing of the four LOTUS export tables.

use rustc_hash::FxHashMap;

use super::{ExportError, set_least};

/// One non-deprecated occurrence triplet from
/// [`COMPOUND_TAXON_REFERENCE_QUERY`](lotus_query::COMPOUND_TAXON_REFERENCE_QUERY),
/// with QIDs already stripped of their entity IRI prefixes.
pub(super) struct TripletRow {
    pub(super) compound_qid: String,
    pub(super) compound_inchikey: String,
    pub(super) taxon_qid: String,
    pub(super) reference_qid: String,
}

/// All of one compound's structure properties, keyed by compound QID.
#[derive(Clone, Default)]
pub(super) struct CompoundProps {
    pub(super) smiles_can: Option<String>,
    pub(super) smiles_iso: Option<String>,
    pub(super) cid: Option<String>,
}

/// All of one taxon's properties, keyed by taxon QID.
#[derive(Clone, Default)]
pub(super) struct TaxonProps {
    pub(super) name: Option<String>,
    pub(super) ncbi: Option<String>,
    pub(super) ott: Option<String>,
    pub(super) gbif: Option<String>,
    pub(super) parent: Option<String>,
    pub(super) rank: Option<String>,
    pub(super) rank_label: Option<String>,
}

/// All of one reference's properties, keyed by reference QID.
#[derive(Clone, Default)]
pub(super) struct ReferenceProps {
    pub(super) doi: Option<String>,
    pub(super) pmid: Option<String>,
    pub(super) pmcid: Option<String>,
    pub(super) title: Option<String>,
    pub(super) date: Option<String>,
    pub(super) journal: Option<String>,
    pub(super) journal_label: Option<String>,
}

fn col_index(headers: &csv::StringRecord, name: &str) -> Option<usize> {
    headers.iter().position(|h| h == name)
}

/// Read an indexed column from `record`, returning `""` when the column is absent.
fn cell(record: &csv::StringRecord, at: Option<usize>) -> &str {
    at.and_then(|i| record.get(i)).unwrap_or("")
}

fn set_col(slot: &mut Option<String>, record: &csv::StringRecord, at: Option<usize>) {
    set_least(slot, cell(record, at));
}

/// [`set_col`] for an item and its label: the label kept is the kept item's own.
fn set_labelled(
    (item, label): (&mut Option<String>, &mut Option<String>),
    record: &csv::StringRecord,
    (item_at, label_at): (Option<usize>, Option<usize>),
) {
    let value = cell(record, item_at);
    if value.is_empty()
        || item
            .as_deref()
            .is_some_and(|current| current.cmp(value).is_le())
    {
        return;
    }
    *item = Some(value.to_string());
    *label = None;
    set_col(label, record, label_at);
}

fn require_col(
    headers: &csv::StringRecord,
    table: &'static str,
    column: &'static str,
) -> Result<usize, ExportError> {
    col_index(headers, column).ok_or(ExportError::MissingColumn { table, column })
}

/// Index a CSV payload by QID reusing a single `csv::StringRecord` and avoiding
/// per-row `HashMap`s or duplicate key allocations.
fn index_csv_records<V: Default, C>(
    bytes: &[u8],
    table: &'static str,
    key_col: &'static str,
    resolve_cols: impl FnOnce(&csv::StringRecord) -> C,
    mut populate: impl FnMut(&mut V, &C, &csv::StringRecord),
) -> Result<FxHashMap<String, V>, ExportError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(bytes);
    let headers = reader.headers()?.clone();
    let key_idx = require_col(&headers, table, key_col)?;
    let cols = resolve_cols(&headers);
    let mut index = FxHashMap::default();
    let mut record = csv::StringRecord::new();
    while reader.read_record(&mut record)? {
        let key_str = lotus_query::extract_qid(cell(&record, Some(key_idx)));
        if key_str.is_empty() {
            continue;
        }
        if let Some(entry) = index.get_mut(key_str) {
            populate(entry, &cols, &record);
        } else {
            let mut entry = V::default();
            populate(&mut entry, &cols, &record);
            index.insert(key_str.to_owned(), entry);
        }
    }
    Ok(index)
}

/// Parse the occurrence triplets table directly into [`TripletRow`] records.
pub(super) fn read_triplets(bytes: &[u8]) -> Result<Vec<TripletRow>, ExportError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(bytes);
    let headers = reader.headers()?.clone();
    let compound_col = require_col(&headers, "compound_taxon_reference", "compound")?;
    let inchikey_col = require_col(&headers, "compound_taxon_reference", "compound_inchikey")?;
    let taxon_col = require_col(&headers, "compound_taxon_reference", "taxon")?;
    let reference_col = require_col(&headers, "compound_taxon_reference", "reference")?;
    let mut rows = Vec::new();
    let mut record = csv::StringRecord::new();
    while reader.read_record(&mut record)? {
        rows.push(TripletRow {
            compound_qid: lotus_query::extract_qid(cell(&record, Some(compound_col))).to_string(),
            compound_inchikey: cell(&record, Some(inchikey_col)).to_string(),
            taxon_qid: lotus_query::extract_qid(cell(&record, Some(taxon_col))).to_string(),
            reference_qid: lotus_query::extract_qid(cell(&record, Some(reference_col))).to_string(),
        });
    }
    Ok(rows)
}

/// Build `compound QID → CompoundProps` from the consolidated compounds CSV.
pub(super) fn build_compound_index(
    bytes: &[u8],
) -> Result<FxHashMap<String, CompoundProps>, ExportError> {
    index_csv_records(
        bytes,
        "compounds",
        "compound",
        |headers| {
            (
                col_index(headers, "compound_smiles_can"),
                col_index(headers, "compound_smiles_iso"),
                col_index(headers, "compound_cid"),
            )
        },
        |entry: &mut CompoundProps, &(can, iso, cid), record| {
            set_col(&mut entry.smiles_can, record, can);
            set_col(&mut entry.smiles_iso, record, iso);
            set_col(&mut entry.cid, record, cid);
        },
    )
}

/// Build `taxon QID → TaxonProps` from the consolidated taxa CSV.
pub(super) fn build_taxon_index(
    bytes: &[u8],
) -> Result<FxHashMap<String, TaxonProps>, ExportError> {
    index_csv_records(
        bytes,
        "taxa",
        "taxon",
        |headers| {
            (
                col_index(headers, "taxon_name"),
                col_index(headers, "taxon_ncbi"),
                col_index(headers, "taxon_ott"),
                col_index(headers, "taxon_gbif"),
                col_index(headers, "taxon_parent"),
                col_index(headers, "taxon_rank"),
                col_index(headers, "taxon_rank_label"),
            )
        },
        |entry: &mut TaxonProps, &(name, ncbi, ott, gbif, parent, rank, rank_label), record| {
            set_col(&mut entry.name, record, name);
            set_col(&mut entry.ncbi, record, ncbi);
            set_col(&mut entry.ott, record, ott);
            set_col(&mut entry.gbif, record, gbif);
            set_col(&mut entry.parent, record, parent);
            set_labelled(
                (&mut entry.rank, &mut entry.rank_label),
                record,
                (rank, rank_label),
            );
        },
    )
}

/// Build `reference QID → ReferenceProps` from the consolidated references CSV.
pub(super) fn build_reference_index(
    bytes: &[u8],
) -> Result<FxHashMap<String, ReferenceProps>, ExportError> {
    index_csv_records(
        bytes,
        "references",
        "reference",
        |headers| {
            (
                col_index(headers, "doi"),
                col_index(headers, "pmid"),
                col_index(headers, "pmcid"),
                col_index(headers, "title"),
                col_index(headers, "date"),
                col_index(headers, "journal"),
                col_index(headers, "journal_label"),
            )
        },
        |entry: &mut ReferenceProps, &(doi, pmid, pmcid, title, date, journal, j_label), record| {
            set_col(&mut entry.doi, record, doi);
            set_col(&mut entry.pmid, record, pmid);
            set_col(&mut entry.pmcid, record, pmcid);
            set_col(&mut entry.title, record, title);
            set_col(&mut entry.date, record, date);
            set_labelled(
                (&mut entry.journal, &mut entry.journal_label),
                record,
                (journal, j_label),
            );
        },
    )
}
