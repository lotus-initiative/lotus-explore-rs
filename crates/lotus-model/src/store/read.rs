// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Row-level column accessors and entry materialization for columnar sets.

use std::borrow::Cow;
use std::sync::Arc;

use crate::CompoundEntry;

use super::NO_VALUE;
use super::interns::qid_text;
use super::table::ColumnarResultSet;

impl ColumnarResultSet {
    /// Numeric compound QID for `row`.
    #[must_use]
    pub fn compound_qid(&self, row: usize) -> Option<u32> {
        self.compounds.get(*self.compound_ids.get(row)?)
    }

    /// Numeric taxon QID for `row`.
    #[must_use]
    pub fn taxon_qid(&self, row: usize) -> Option<u32> {
        self.taxa.get(*self.taxon_ids.get(row)?)
    }

    /// Numeric reference QID for `row`.
    #[must_use]
    pub fn reference_qid(&self, row: usize) -> Option<u32> {
        self.references.get(*self.reference_ids.get(row)?)
    }

    /// Formatted compound QID (`Q...`) for `row`.
    #[must_use]
    pub fn compound_qid_text(&self, row: usize) -> Option<String> {
        self.compound_qid(row).map(qid_text)
    }

    /// Formatted taxon QID (`Q...`) for `row`.
    #[must_use]
    pub fn taxon_qid_text(&self, row: usize) -> Option<String> {
        self.taxon_qid(row).map(qid_text)
    }

    /// Formatted reference QID (`Q...`) for `row`.
    #[must_use]
    pub fn reference_qid_text(&self, row: usize) -> Option<String> {
        self.reference_qid(row).map(qid_text)
    }

    /// Reference node hash string for `row`.
    #[must_use]
    pub fn reference_node_text(&self, row: usize) -> Option<String> {
        self.reference_node_hashes.get(row).map(str::to_owned)
    }

    /// Non-empty compound label for `row`.
    #[must_use]
    pub fn compound_label(&self, row: usize) -> Option<&str> {
        let id = *self.compound_ids.get(row)?;
        self.compound_names
            .get(id as usize)
            .filter(|name| !name.is_empty())
    }

    /// Compound label if present, otherwise formatted compound QID.
    #[must_use]
    pub fn compound_label_or_qid(&self, row: usize) -> Option<Cow<'_, str>> {
        self.compound_label(row)
            .map(Cow::Borrowed)
            .or_else(|| self.compound_qid_text(row).map(Cow::Owned))
    }

    /// Compound `InChIKey` for `row`.
    #[must_use]
    pub fn inchikey(&self, row: usize) -> Option<&str> {
        self.compound_inchikeys
            .get(Self::slot_index(self.compound_ids.get(row))?)
    }

    /// Compound `SMILES` for `row`.
    #[must_use]
    pub fn smiles(&self, row: usize) -> Option<&str> {
        self.compound_smiles
            .get(Self::slot_index(self.compound_ids.get(row))?)
    }

    /// Compound molecular formula for `row`.
    #[must_use]
    pub fn formula(&self, row: usize) -> Option<&str> {
        self.compound_formulas
            .get(Self::slot_index(self.compound_ids.get(row))?)
    }

    /// Reference title for `row`.
    #[must_use]
    pub fn reference_title(&self, row: usize) -> Option<&str> {
        self.reference_titles
            .get(Self::slot_index(self.reference_ids.get(row))?)
    }

    /// Reference DOI for `row`.
    #[must_use]
    pub fn reference_doi(&self, row: usize) -> Option<&str> {
        self.reference_dois
            .get(Self::slot_index(self.reference_ids.get(row))?)
    }

    /// Reference publication year for `row`.
    #[must_use]
    pub fn pub_year(&self, row: usize) -> Option<i16> {
        let id = self.reference_ids.get(row).copied()?;
        self.reference_year(id)
    }

    /// Compound molecular mass in daltons for `row`.
    #[must_use]
    pub fn mass(&self, row: usize) -> Option<f64> {
        let id = self.compound_ids.get(row).copied()?;
        if id == NO_VALUE {
            return None;
        }
        self.compound_mass(id)
    }

    /// Taxon scientific name for `row`.
    #[must_use]
    pub fn taxon_label(&self, row: usize) -> Option<&str> {
        self.taxon_names
            .get(Self::slot_index(self.taxon_ids.get(row))?)
    }

    /// Reconstructed statement ID text for `row`.
    #[must_use]
    pub fn statement_text(&self, row: usize) -> Option<String> {
        let statement = *self.statements.get(row)?;
        let compound = self.compound_qid(row)?;
        statement.text(&qid_text(compound), &self.statement_fallbacks)
    }

    /// Compound mass for dictionary ID `compound_id`, or `None` when absent.
    #[must_use]
    pub fn compound_mass(&self, compound_id: u32) -> Option<f64> {
        self.compound_masses
            .get(compound_id as usize)
            .copied()
            .filter(|mass| !mass.is_nan())
    }

    /// Materializes `row` as a `CompoundEntry`.
    #[must_use]
    pub fn entry(&self, row: usize) -> Option<CompoundEntry> {
        let compound_id = *self.compound_ids.get(row)?;
        let reference_id = *self.reference_ids.get(row)?;
        let compound_slot = compound_id as usize;
        let taxon_slot = Self::slot_index(self.taxon_ids.get(row));
        let reference_slot = Self::slot_index(self.reference_ids.get(row));
        let empty = || Arc::<str>::from("");
        Some(CompoundEntry {
            compound_qid: Arc::<str>::from(self.compound_qid_text(row)?),
            name: self
                .compound_names
                .get_arc(compound_slot)
                .unwrap_or_else(empty),
            inchikey: self.compound_inchikeys.get_arc(compound_slot),
            smiles: self.compound_smiles.get_arc(compound_slot),
            mass: self.compound_mass(compound_id),
            formula: self.compound_formulas.get_arc(compound_slot),
            taxon_qid: self
                .taxon_qid_text(row)
                .map_or_else(empty, Arc::<str>::from),
            taxon_name: taxon_slot
                .and_then(|slot| self.taxon_names.get_arc(slot))
                .unwrap_or_else(empty),
            reference_qid: self
                .reference_qid_text(row)
                .map_or_else(empty, Arc::<str>::from),
            reference_node: self
                .reference_node_hashes
                .get_arc(row)
                .unwrap_or_else(empty),
            ref_title: reference_slot.and_then(|slot| self.reference_titles.get_arc(slot)),
            ref_doi: reference_slot.and_then(|slot| self.reference_dois.get_arc(slot)),
            pub_year: self.reference_year(reference_id),
            statement: self.statement_text(row).map(Arc::<str>::from),
        })
    }
}
