// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! CSV header mapping and columnar builder ingestion sink.

use lotus_model::{
    ColumnarBuilder, RawRow, WIKIDATA_REFERENCE_BASE, WIKIDATA_REFERENCE_BASE_HTTPS, non_empty,
};

use super::ParseError;

#[derive(Debug, Clone, Copy)]
pub(super) struct HeaderMap {
    compound: Option<usize>,
    pub(super) label: Option<usize>,
    inchikey: Option<usize>,
    smiles_iso: Option<usize>,
    smiles_conn: Option<usize>,
    mass: Option<usize>,
    formula: Option<usize>,
    taxon: Option<usize>,
    taxon_name: Option<usize>,
    reference: Option<usize>,
    ref_title: Option<usize>,
    ref_doi: Option<usize>,
    ref_year: Option<usize>,
    ref_node: Option<usize>,
    statement: Option<usize>,
}

impl HeaderMap {
    fn from_headers(names: &[String]) -> Self {
        let col = |target: &str| names.iter().position(|h| h == target);
        Self {
            compound: col("compound"),
            label: col("compoundLabel"),
            inchikey: col("compound_inchikey"),
            smiles_iso: col("compound_smiles_iso"),
            smiles_conn: col("compound_smiles_conn"),
            mass: col("compound_mass"),
            formula: col("compound_formula"),
            taxon: col("taxon"),
            taxon_name: col("taxon_name"),
            reference: col("ref_qid"),
            ref_title: col("ref_title"),
            ref_doi: col("ref_doi"),
            ref_year: col("ref_year"),
            ref_node: col("ref_node"),
            statement: col("statement_id"),
        }
    }

    const fn has_known_identity(&self) -> bool {
        self.compound.is_some()
            || self.taxon.is_some()
            || self.reference.is_some()
            || self.statement.is_some()
            || self.ref_node.is_some()
    }
}

#[derive(Debug, Default)]
pub(super) struct ColumnarSink {
    pub(super) builder: ColumnarBuilder,
    pub(super) extra: ColumnarBuilder,
    pub(super) cols: Option<HeaderMap>,
    pub(super) header: Option<Vec<String>>,
    pub(super) enrich_only: bool,
}

impl ColumnarSink {
    pub(super) fn ingest(&mut self, record: &[Vec<u8>]) -> Result<(), ParseError> {
        if let Some(cols) = self.cols {
            if record.len() <= 16 {
                let mut stack = [""; 16];
                for (dst, field) in stack.iter_mut().zip(record) {
                    let text = std::str::from_utf8(field)
                        .map_err(|_| ParseError::new("invalid UTF-8 in CSV payload"))?;
                    *dst = text.trim();
                }
                self.fold_row(build_raw_row(
                    stack.get(..record.len()).unwrap_or(&stack),
                    cols,
                ));
            } else {
                let mut fields = Vec::with_capacity(record.len());
                for field in record {
                    let text = std::str::from_utf8(field)
                        .map_err(|_| ParseError::new("invalid UTF-8 in CSV payload"))?;
                    fields.push(text.trim());
                }
                self.fold_row(build_raw_row(&fields, cols));
            }
            return Ok(());
        }
        let mut names = Vec::with_capacity(record.len());
        for field in record {
            let text = std::str::from_utf8(field)
                .map_err(|_| ParseError::new("invalid UTF-8 in CSV header"))?;
            names.push(text.trim_start_matches('\u{feff}').trim().to_owned());
        }
        self.cols = Some(HeaderMap::from_headers(&names));
        self.header = Some(names);
        Ok(())
    }

    fn fold_row(&mut self, row: RawRow<'_>) {
        if self.enrich_only {
            if !self.builder.enrich(row) {
                self.extra.intern_dictionary_row(row);
            }
        } else {
            self.builder.push(row);
        }
    }

    pub(super) fn verify_header(&self) -> Result<(), ParseError> {
        let Some(names) = self.header.as_ref() else {
            return Err(ParseError::new("the response had no header row"));
        };
        if self.cols.is_none_or(|c| !c.has_known_identity()) {
            return Err(ParseError::new(format!(
                "the response header names none of the expected columns; it had {names:?}"
            )));
        }
        Ok(())
    }
}

fn raw_field<'a>(fields: &[&'a str], idx: Option<usize>) -> &'a str {
    idx.and_then(|i| fields.get(i)).copied().unwrap_or("")
}

const fn opt_non_empty(value: &str) -> Option<&str> {
    if value.is_empty() { None } else { Some(value) }
}

fn strip_ref_node_base(value: &str) -> &str {
    non_empty(value).map_or("", |trimmed| {
        trimmed
            .strip_prefix(WIKIDATA_REFERENCE_BASE)
            .or_else(|| trimmed.strip_prefix(WIKIDATA_REFERENCE_BASE_HTTPS))
            .unwrap_or(trimmed)
    })
}

fn parse_pub_year(value: &str) -> Option<i16> {
    let token = if let Some(after_minus) = value.strip_prefix('-') {
        let len = after_minus.find(['-', 'T']).unwrap_or(after_minus.len());
        value.get(..len.saturating_add(1))?
    } else {
        let body = value.strip_prefix('+').unwrap_or(value);
        body.split(['-', 'T']).next()?
    };
    token.parse().ok()
}

fn build_raw_row<'a>(fields: &[&'a str], cols: HeaderMap) -> RawRow<'a> {
    let iso = raw_field(fields, cols.smiles_iso);
    let conn = raw_field(fields, cols.smiles_conn);
    let smiles = if iso.is_empty() { conn } else { iso };
    RawRow {
        compound_qid: raw_field(fields, cols.compound),
        name: raw_field(fields, cols.label),
        inchikey: opt_non_empty(raw_field(fields, cols.inchikey)),
        smiles: opt_non_empty(smiles),
        smiles_isomeric: !iso.is_empty(),
        mass: opt_non_empty(raw_field(fields, cols.mass))
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|m| m.is_finite()),
        formula: opt_non_empty(raw_field(fields, cols.formula)),
        taxon_qid: raw_field(fields, cols.taxon),
        taxon_name: raw_field(fields, cols.taxon_name),
        reference_qid: raw_field(fields, cols.reference),
        reference_node: strip_ref_node_base(raw_field(fields, cols.ref_node)),
        ref_title: opt_non_empty(raw_field(fields, cols.ref_title)),
        ref_doi: opt_non_empty(raw_field(fields, cols.ref_doi)),
        pub_year: opt_non_empty(raw_field(fields, cols.ref_year)).and_then(parse_pub_year),
        statement: opt_non_empty(raw_field(fields, cols.statement)),
    }
}
