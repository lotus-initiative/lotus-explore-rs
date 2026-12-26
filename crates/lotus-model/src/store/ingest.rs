// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Streaming row ingestion and dictionary enrichment for columnar sets.

use super::bits::Bitmask;
use super::interns::{QidDictionary, intern_raw_qid, lookup_raw_slot};
use super::statements::{StatementId, parse_statement_cell};
use super::table::ColumnarResultSet;
use super::{NO_MASS, NO_VALUE, slot_to_id, trim_opt};

/// Borrowed wire row ingested by `ColumnarBuilder`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RawRow<'a> {
    /// Compound Wikidata QID or entity URI (required).
    pub compound_qid: &'a str,
    /// Compound label, empty when absent.
    pub name: &'a str,
    /// Optional `InChIKey`.
    pub inchikey: Option<&'a str>,
    /// Optional `SMILES`.
    pub smiles: Option<&'a str>,
    /// Whether `smiles` was read from `P2017` and not from `P233`.
    pub smiles_isomeric: bool,
    /// Optional molecular mass in daltons.
    pub mass: Option<f64>,
    /// Optional molecular formula.
    pub formula: Option<&'a str>,
    /// Taxon Wikidata QID or URI, empty when absent.
    pub taxon_qid: &'a str,
    /// Taxon scientific name, empty when absent.
    pub taxon_name: &'a str,
    /// Reference Wikidata QID or URI, empty when absent.
    pub reference_qid: &'a str,
    /// Reference node hash (`prov:wasDerivedFrom`), empty when absent.
    pub reference_node: &'a str,
    /// Optional reference title.
    pub ref_title: Option<&'a str>,
    /// Optional reference DOI.
    pub ref_doi: Option<&'a str>,
    /// Optional publication year.
    pub pub_year: Option<i16>,
    /// Optional statement ID or URI.
    pub statement: Option<&'a str>,
}

/// Streaming builder assembling a `ColumnarResultSet`.
#[derive(Debug, Default)]
pub struct ColumnarBuilder {
    pub(super) set: ColumnarResultSet,
    pub(super) seeded_compounds: Bitmask,
    pub(super) seeded_references: Bitmask,
}

impl ColumnarBuilder {
    /// Creates an empty builder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of occurrence rows pushed so far.
    #[must_use]
    pub const fn row_count(&self) -> usize {
        self.set.compound_ids.len()
    }

    /// True if both compound and reference dictionaries are empty.
    #[must_use]
    pub const fn is_empty_dictionaries(&self) -> bool {
        self.set.compounds.is_empty() && self.set.references.is_empty()
    }

    /// Unseeded distinct compound numeric QIDs in first-seen order.
    pub fn compound_qids(&self) -> impl Iterator<Item = u32> + '_ {
        unseeded_qids(&self.set.compounds, &self.seeded_compounds)
    }

    /// Unseeded distinct reference numeric QIDs in first-seen order.
    pub fn reference_qids(&self) -> impl Iterator<Item = u32> + '_ {
        unseeded_qids(&self.set.references, &self.seeded_references)
    }

    /// Interns and appends one occurrence row; rows without a valid compound QID are skipped.
    pub fn push(&mut self, row: RawRow<'_>) {
        let Some(compound_id) = intern_raw_qid(&mut self.set.compounds, row.compound_qid) else {
            return;
        };
        self.extend_compound_columns();
        let compound_num = self.set.compounds.get(compound_id).unwrap_or_default();
        self.fill_compound(compound_id as usize, row);

        let taxon_id = intern_raw_qid(&mut self.set.taxa, row.taxon_qid).map_or(NO_VALUE, |id| {
            self.set
                .taxon_names
                .set_least(id as usize, crate::non_empty(row.taxon_name));
            id
        });
        let reference_id =
            intern_raw_qid(&mut self.set.references, row.reference_qid).map_or(NO_VALUE, |id| {
                self.extend_reference_columns();
                self.fill_reference(id as usize, row);
                id
            });

        let statement = row.statement.map_or(StatementId::Absent, |cell| {
            parse_statement_cell(cell, compound_num, &mut self.set.statement_fallbacks)
        });

        let row_idx = self.set.compound_ids.len();
        self.set.compound_ids.push(compound_id);
        self.set.taxon_ids.push(taxon_id);
        self.set.reference_ids.push(reference_id);
        if let Some(node) = crate::non_empty(row.reference_node) {
            self.set.reference_node_hashes.set(row_idx, Some(node));
        }
        if statement != StatementId::Absent {
            self.set.statements.resize(row_idx, StatementId::Absent);
            self.set.statements.push(statement);
        }
    }

    /// Fills metadata for already-interned entities without adding rows; returns `true` if any
    /// matched.
    pub fn enrich(&mut self, row: RawRow<'_>) -> bool {
        let compound_slot = lookup_raw_slot(&self.set.compounds, row.compound_qid);
        if let Some(slot) = compound_slot {
            self.fill_compound(slot, row);
        }
        let taxon_slot = lookup_raw_slot(&self.set.taxa, row.taxon_qid);
        if let Some(slot) = taxon_slot {
            self.set
                .taxon_names
                .set_least(slot, crate::non_empty(row.taxon_name));
        }
        let reference_slot = lookup_raw_slot(&self.set.references, row.reference_qid);
        if let Some(slot) = reference_slot {
            self.fill_reference(slot, row);
        }
        compound_slot.is_some() || taxon_slot.is_some() || reference_slot.is_some()
    }

    /// Interns compound and reference dictionary entries without appending an occurrence row.
    pub fn intern_dictionary_row(&mut self, row: RawRow<'_>) {
        if let Some(id) = intern_raw_qid(&mut self.set.compounds, row.compound_qid) {
            self.extend_compound_columns();
            self.fill_compound(id as usize, row);
        }
        if let Some(id) = intern_raw_qid(&mut self.set.references, row.reference_qid) {
            self.extend_reference_columns();
            self.fill_reference(id as usize, row);
        }
    }

    /// Every property is folded order-independently — the least string (with
    /// isomeric `P2017` SMILES outranking canonical `P233`), the smallest mass,
    /// the earliest year — so the same rows in another order give the same set.
    /// See [`SparseStrings::set_least`](super::columns::SparseStrings::set_least).
    pub(super) fn fill_compound(&mut self, slot: usize, row: RawRow<'_>) {
        self.set
            .compound_names
            .set_least(slot, crate::non_empty(row.name));
        self.set
            .compound_inchikeys
            .set_least(slot, trim_opt(row.inchikey));
        if let Some(incoming) = trim_opt(row.smiles) {
            let cur_iso = self
                .set
                .compound_smiles_isomeric
                .get(slot)
                .copied()
                .unwrap_or(false);
            if self.set.compound_smiles.get(slot).is_none() || (!cur_iso && row.smiles_isomeric) {
                self.set.compound_smiles.replace(slot, incoming);
                if let Some(cell) = self.set.compound_smiles_isomeric.get_mut(slot) {
                    *cell = row.smiles_isomeric;
                }
            } else if cur_iso == row.smiles_isomeric {
                self.set.compound_smiles.set_least(slot, Some(incoming));
            }
        }
        if let Some(mass) = row.mass.filter(|m| m.is_finite())
            && let Some(cell) = self.set.compound_masses.get_mut(slot)
        {
            // `min` keeps the number when the cell is still NaN (empty).
            *cell = cell.min(mass);
        }
        if let Some(formula) = trim_opt(row.formula) {
            if formula.is_ascii() {
                self.set.compound_formulas.set_least(slot, Some(formula));
            } else {
                let normalized = crate::normalize_formula_subscripts(formula);
                self.set
                    .compound_formulas
                    .set_least(slot, Some(&normalized));
            }
        }
    }

    pub(super) fn fill_reference(&mut self, slot: usize, row: RawRow<'_>) {
        self.set
            .reference_titles
            .set_least(slot, trim_opt(row.ref_title));
        if let Some(raw_doi) = trim_opt(row.ref_doi) {
            let canonical = crate::strip_doi_prefix(raw_doi).trim();
            if canonical.bytes().any(|b| b.is_ascii_lowercase()) {
                let upper = canonical.to_ascii_uppercase();
                self.set.reference_dois.set_least(slot, Some(&upper));
            } else {
                self.set.reference_dois.set_least(slot, Some(canonical));
            }
        }
        if let Some(year) = row.pub_year
            && let Some(cell) = self.set.reference_years.get_mut(slot)
        {
            *cell = Some(cell.map_or(year, |current| current.min(year)));
        }
    }

    fn extend_compound_columns(&mut self) {
        let start = self.set.compound_masses.len();
        for slot in start..self.set.compounds.len() {
            self.set.compound_names.set(slot, None);
            self.set.compound_inchikeys.set(slot, None);
            self.set.compound_smiles.set(slot, None);
            self.set.compound_smiles_isomeric.push(false);
            self.set.compound_formulas.set(slot, None);
            self.set.compound_masses.push(NO_MASS);
        }
    }

    fn extend_reference_columns(&mut self) {
        let start = self.set.reference_years.len();
        for slot in start..self.set.references.len() {
            self.set.reference_titles.set(slot, None);
            self.set.reference_dois.set(slot, None);
            self.set.reference_years.push(None);
        }
    }

    /// Returns `true` if any ingested occurrence row lacks a taxon QID.
    #[must_use]
    pub fn has_untaxonomised_compounds(&self) -> bool {
        self.set.taxon_ids.contains(&NO_VALUE)
    }
}

fn unseeded_qids<'a>(
    dict: &'a QidDictionary,
    seeded: &'a Bitmask,
) -> impl Iterator<Item = u32> + 'a {
    dict.numeric_ids()
        .enumerate()
        .filter(|&(slot, _)| !seeded.contains(slot_to_id(slot)))
        .map(|(_, qid)| qid)
}
