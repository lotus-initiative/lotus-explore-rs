// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Batch CSV parsers for counts, lookups, and capped compound rows.

use lotus_model::{CompoundEntry, DatasetStats, TaxonMatch, TaxonNameSource, normalize_qid};

use super::ParseError;
use super::stream::parse_compounds_columnar;

fn strip_utf8_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

fn open_csv_with_headers(
    bytes: &[u8],
) -> Result<(csv::Reader<&[u8]>, csv::StringRecord), ParseError> {
    let window_start = bytes.len().saturating_sub(super::TRUNCATION_TAIL_WINDOW);
    if let Some(reason) = super::truncation_notice(bytes.get(window_start..).unwrap_or(bytes)) {
        return Err(ParseError::truncated(reason, reason));
    }
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(strip_utf8_bom(bytes));
    let headers = reader.headers().map_err(ParseError::new)?.clone();
    Ok((reader, headers))
}

fn header_col(headers: &csv::StringRecord, name: &str) -> Option<usize> {
    headers.iter().position(|h| h == name)
}

fn collect_rows<T>(
    mut reader: csv::Reader<&[u8]>,
    mut parse_row: impl FnMut(&csv::StringRecord) -> Option<T>,
) -> Result<Vec<T>, ParseError> {
    let mut out = Vec::new();
    for rec in reader.records() {
        let rec = rec.map_err(ParseError::new)?;
        if let Some(item) = parse_row(&rec) {
            out.push(item);
        }
    }
    Ok(out)
}

fn collect_csv_rows<const N: usize, T>(
    bytes: &[u8],
    columns: [&str; N],
    mut parse_row: impl FnMut(&csv::StringRecord, [Option<usize>; N]) -> Option<T>,
) -> Result<Vec<T>, ParseError> {
    let (reader, headers) = open_csv_with_headers(bytes)?;
    let cols = columns.map(|name| header_col(&headers, name));
    collect_rows(reader, |rec| parse_row(rec, cols))
}

fn csv_cell(record: &csv::StringRecord, at: Option<usize>) -> &str {
    at.and_then(|i| record.get(i)).map_or("", str::trim)
}

/// Parses up to `max_rows` materialized `CompoundEntry` rows from a CSV payload.
///
/// # Errors
/// Returns `ParseError` if the payload is malformed or truncated.
pub fn parse_compounds_csv(
    bytes: &[u8],
    max_rows: usize,
) -> Result<Vec<CompoundEntry>, ParseError> {
    let (rows, _, _) = parse_compounds_csv_capped(bytes, max_rows)?;
    Ok(rows)
}

/// Parses up to `max_rows` entries alongside exact `DatasetStats` and a truncation flag.
///
/// # Errors
/// Returns `ParseError` if a non-empty payload is malformed or truncated.
pub fn parse_compounds_csv_capped(
    bytes: &[u8],
    max_rows: usize,
) -> Result<(Vec<CompoundEntry>, DatasetStats, bool), ParseError> {
    if strip_utf8_bom(bytes).iter().all(u8::is_ascii_whitespace) {
        return Ok((Vec::new(), DatasetStats::default(), false));
    }
    let set = parse_compounds_columnar(bytes)?;
    let total = set.row_count();
    let keep = total.min(max_rows);
    let mut rows = Vec::with_capacity(keep.min(2048));
    for idx in 0..keep {
        if let Some(entry) = set.entry(idx) {
            rows.push(entry);
        }
    }
    let capped = total > rows.len();
    Ok((rows, set.stats(), capped))
}

/// Parses a single-row `COUNT` CSV response into `DatasetStats`.
///
/// # Errors
/// Returns `ParseError` if the CSV has no data row, lacks `n_entries`, or has non-integer counts.
pub fn parse_counts_csv(bytes: &[u8]) -> Result<DatasetStats, ParseError> {
    let (mut reader, headers) = open_csv_with_headers(bytes)?;
    let record = match reader.records().next() {
        Some(Ok(rec)) => rec,
        Some(Err(err)) => return Err(ParseError::new(err)),
        None => return Err(ParseError::new("the count query returned no row")),
    };

    let Some(entries_col) = header_col(&headers, "n_entries") else {
        return Err(ParseError::new(
            "the count query response is missing n_entries",
        ));
    };
    let entries_raw = csv_cell(&record, Some(entries_col));
    let n_entries = entries_raw.parse::<usize>().map_err(|_| {
        ParseError::new(format!(
            "invalid count value for n_entries: {entries_raw:?}"
        ))
    })?;

    let opt_count = |name: &str| -> Result<usize, ParseError> {
        let raw = csv_cell(&record, header_col(&headers, name));
        if raw.is_empty() {
            return Ok(0);
        }
        raw.parse::<usize>()
            .map_err(|_| ParseError::new(format!("invalid count value for {name}: {raw:?}")))
    };

    let unique = opt_count("n_entries_unique")?;
    Ok(DatasetStats {
        n_entries,
        n_entries_unique: if unique == 0 { n_entries } else { unique },
        n_compounds: opt_count("n_compounds")?,
        n_taxa: opt_count("n_taxa")?,
        n_references: opt_count("n_references")?,
        n_skeletons: 0,
    })
}

/// Parses taxon lookup CSV rows, dropping entries missing a QID or name.
///
/// # Errors
/// Returns `ParseError` if the CSV cannot be read.
pub fn parse_taxon_csv(bytes: &[u8]) -> Result<Vec<TaxonMatch>, ParseError> {
    collect_csv_rows(
        bytes,
        ["taxon", "taxon_name", "matched_by"],
        |rec, [qid_col, name_col, src_col]| {
            let qid = normalize_qid(csv_cell(rec, qid_col));
            let name = csv_cell(rec, name_col);
            if qid.is_empty() || name.is_empty() {
                return None;
            }
            let source = if csv_cell(rec, src_col) == "common" {
                TaxonNameSource::Common
            } else {
                TaxonNameSource::Scientific
            };
            Some(TaxonMatch {
                qid,
                name: name.to_owned(),
                source,
            })
        },
    )
}

/// Single Wikidata reference candidate returned by a reference lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceMatch {
    /// Normalized Wikidata QID.
    pub qid: String,
}

/// Parses reference lookup CSV rows, dropping entries without a valid QID.
///
/// # Errors
/// Returns `ParseError` if the CSV cannot be read.
pub fn parse_reference_lookup_csv(bytes: &[u8]) -> Result<Vec<ReferenceMatch>, ParseError> {
    let (reader, headers) = open_csv_with_headers(bytes)?;
    let ref_col = headers.iter().position(|h| h.trim() == "ref");

    collect_rows(reader, |rec| {
        let qid = normalize_qid(csv_cell(rec, ref_col));
        (!qid.is_empty()).then_some(ReferenceMatch { qid })
    })
}

/// Single Wikidata compound candidate returned by a compound lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompoundMatch {
    /// Normalized Wikidata QID.
    pub qid: String,
    /// Optional compound label (`mul` or `en`).
    pub label: String,
    /// Optional `SMILES` (`P2017` preferred over `P233`).
    pub canonical_smiles: String,
}

/// Parses compound lookup CSV rows, dropping entries without a valid QID.
///
/// # Errors
/// Returns `ParseError` if the CSV cannot be read.
pub fn parse_compound_lookup_csv(bytes: &[u8]) -> Result<Vec<CompoundMatch>, ParseError> {
    collect_csv_rows(
        bytes,
        ["compound_qid", "compound_label", "canonical_smiles"],
        |rec, [qid_col, label_col, smiles_col]| {
            let qid = normalize_qid(csv_cell(rec, qid_col));
            (!qid.is_empty()).then(|| CompoundMatch {
                qid,
                label: csv_cell(rec, label_col).to_owned(),
                canonical_smiles: csv_cell(rec, smiles_col).to_owned(),
            })
        },
    )
}
