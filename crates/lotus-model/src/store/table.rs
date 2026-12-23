// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Columnar occurrence table definition, construction, and diagnostics.

use crate::{CompoundEntry, DatasetStats};

use super::NO_VALUE;
use super::columns::SparseStrings;
use super::ingest::{ColumnarBuilder, RawRow};
use super::interns::QidDictionary;
use super::statements::StatementId;

/// Interned columnar representation of a LOTUS occurrence result set.
///
/// # Equality contract
/// [`PartialEq`] compares only the monotonic build `generation` (O(1) identity
/// check for UI memoization), not row contents. Two independently constructed
/// sets with identical rows compare unequal.
#[derive(Debug, Clone, Default)]
pub struct ColumnarResultSet {
    pub(super) compound_ids: Vec<u32>,
    pub(super) taxon_ids: Vec<u32>,
    pub(super) reference_ids: Vec<u32>,
    pub(super) statements: Vec<StatementId>,
    pub(super) compounds: QidDictionary,
    pub(super) compound_names: SparseStrings,
    pub(super) compound_inchikeys: SparseStrings,
    pub(super) compound_smiles: SparseStrings,
    pub(super) compound_smiles_isomeric: Vec<bool>,
    pub(super) compound_masses: Vec<f64>,
    pub(super) compound_formulas: SparseStrings,
    pub(super) taxa: QidDictionary,
    pub(super) taxon_names: SparseStrings,
    pub(super) references: QidDictionary,
    pub(super) reference_titles: SparseStrings,
    pub(super) reference_dois: SparseStrings,
    pub(super) reference_years: Vec<Option<i16>>,
    pub(super) statement_fallbacks: SparseStrings,
    pub(super) reference_node_hashes: SparseStrings,
    pub(super) stats: DatasetStats,
    pub(super) generation: u64,
}

impl PartialEq for ColumnarResultSet {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
    }
}

impl ColumnarResultSet {
    pub(super) fn freeze_sparse_columns(&mut self) {
        self.compound_names.freeze();
        self.compound_inchikeys.freeze();
        self.compound_smiles.freeze();
        self.compound_formulas.freeze();
        self.taxon_names.freeze();
        self.reference_titles.freeze();
        self.reference_dois.freeze();
        self.statement_fallbacks.freeze();
        self.reference_node_hashes.freeze();
    }

    pub(super) fn slot_index(id: Option<&u32>) -> Option<usize> {
        let val = *id?;
        (val != NO_VALUE).then_some(val as usize)
    }

    pub(super) fn reference_year(&self, reference_id: u32) -> Option<i16> {
        if reference_id == NO_VALUE {
            return None;
        }
        self.reference_years
            .get(reference_id as usize)
            .copied()
            .flatten()
    }

    /// Builds a columnar set from materialized `CompoundEntry` rows.
    #[must_use]
    pub fn from_entries(entries: &[CompoundEntry]) -> Self {
        let mut builder = ColumnarBuilder::new();
        for entry in entries {
            builder.push(RawRow {
                compound_qid: &entry.compound_qid,
                name: &entry.name,
                inchikey: entry.inchikey.as_deref(),
                smiles: entry.smiles.as_deref(),
                smiles_isomeric: entry.smiles_isomeric,
                mass: entry.mass,
                formula: entry.formula.as_deref(),
                taxon_qid: &entry.taxon_qid,
                taxon_name: &entry.taxon_name,
                reference_qid: &entry.reference_qid,
                reference_node: &entry.reference_node,
                ref_title: entry.ref_title.as_deref(),
                ref_doi: entry.ref_doi.as_deref(),
                pub_year: entry.pub_year,
                statement: entry.statement.as_deref(),
            });
        }
        builder.build()
    }

    /// Total number of rows.
    #[must_use]
    pub const fn row_count(&self) -> usize {
        self.compound_ids.len()
    }

    /// True if the set contains zero rows.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.compound_ids.is_empty()
    }

    /// Precomputed cardinality statistics for this set.
    #[must_use]
    pub fn stats(&self) -> DatasetStats {
        self.stats.clone()
    }

    /// Number of distinct non-UUID fallback statements stored as text.
    #[must_use]
    pub const fn statement_fallback_entries(&self) -> usize {
        self.statement_fallbacks.distinct_len()
    }

    /// Iterates over distinct compound numeric QIDs in first-seen order.
    pub fn compound_qids(&self) -> impl Iterator<Item = u32> + '_ {
        self.compounds.numeric_ids()
    }

    /// Per-dictionary `(label, entry_count, estimated_bytes)` accounting breakdown.
    #[cfg(feature = "diagnostics")]
    #[must_use]
    pub fn dictionary_costs(&self) -> Vec<(&'static str, usize, usize)> {
        let qid_bytes = |dict: &QidDictionary| dict.len() * (std::mem::size_of::<u32>() * 2 + 8);
        vec![
            (
                "compound qids",
                self.compounds.len(),
                qid_bytes(&self.compounds),
            ),
            (
                "compound names",
                self.compound_names.len(),
                self.compound_names.byte_footprint(),
            ),
            (
                "compound inchikeys",
                self.compound_inchikeys.len(),
                self.compound_inchikeys.byte_footprint(),
            ),
            (
                "compound smiles",
                self.compound_smiles.len(),
                self.compound_smiles.byte_footprint(),
            ),
            (
                "compound formulas",
                self.compound_formulas.len(),
                self.compound_formulas.byte_footprint(),
            ),
            (
                "compound masses",
                self.compound_masses.len(),
                self.compound_masses.len() * 8,
            ),
            ("taxon qids", self.taxa.len(), qid_bytes(&self.taxa)),
            (
                "taxon names",
                self.taxon_names.len(),
                self.taxon_names.byte_footprint(),
            ),
            (
                "reference qids",
                self.references.len(),
                qid_bytes(&self.references),
            ),
            (
                "reference titles",
                self.reference_titles.len(),
                self.reference_titles.byte_footprint(),
            ),
            (
                "reference dois",
                self.reference_dois.len(),
                self.reference_dois.byte_footprint(),
            ),
            (
                "reference years",
                self.reference_years.len(),
                self.reference_years.len() * 4,
            ),
            (
                "statement fallbacks",
                self.statement_fallbacks.distinct_len(),
                self.statement_fallbacks.byte_footprint(),
            ),
            (
                "reference nodes",
                self.reference_node_hashes.len(),
                self.reference_node_hashes.byte_footprint(),
            ),
        ]
    }

    /// Sum of estimated bytes across all dictionary columns.
    #[cfg(feature = "diagnostics")]
    #[must_use]
    pub fn total_dictionary_bytes(&self) -> usize {
        self.dictionary_costs()
            .iter()
            .map(|&(_, _, bytes)| bytes)
            .sum()
    }
}

#[cfg(test)]
mod tests;
