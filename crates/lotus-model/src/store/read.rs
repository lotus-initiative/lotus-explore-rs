// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Row-level column accessors and entry materialization for columnar sets.

use std::borrow::Cow;
use std::sync::Arc;

use crate::CompoundEntry;

use super::NO_VALUE;
use super::interns::{qid_text, write_qid};
use super::table::ColumnarResultSet;

fn qid_slice(numeric: u32, buf: &mut [u8; 16]) -> &str {
    let written = write_qid(numeric, buf);
    std::str::from_utf8(buf.get(..written).unwrap_or_default()).unwrap_or("")
}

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

    /// Borrowed reference node hash string for `row`.
    #[must_use]
    pub fn reference_node(&self, row: usize) -> Option<&str> {
        self.reference_node_hashes.get(row)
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

    /// Whether the `SMILES` for `row` is the isomeric one (`P2017`) and not
    /// the canonical one (`P233`).
    #[must_use]
    pub fn smiles_is_isomeric(&self, row: usize) -> bool {
        Self::slot_index(self.compound_ids.get(row))
            .is_some_and(|slot| self.smiles_slot_is_isomeric(slot))
    }

    pub(super) fn smiles_slot_is_isomeric(&self, slot: usize) -> bool {
        self.compound_smiles_isomeric
            .get(slot)
            .copied()
            .unwrap_or(false)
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

    /// Appends the reconstructed statement ID text for `row` to `out`, returning `true` if written.
    pub fn write_statement(&self, row: usize, out: &mut String) -> bool {
        let Some(&statement) = self.statements.get(row) else {
            return false;
        };
        let Some(compound) = self.compound_qid(row) else {
            return false;
        };
        let mut qid_buf = [0u8; 16];
        statement.write_to(
            qid_slice(compound, &mut qid_buf),
            &self.statement_fallbacks,
            out,
        )
    }

    /// Reconstructed statement ID text for `row`.
    #[must_use]
    pub fn statement_text(&self, row: usize) -> Option<String> {
        let statement = *self.statements.get(row)?;
        let compound = self.compound_qid(row)?;
        let mut qid_buf = [0u8; 16];
        statement.text(qid_slice(compound, &mut qid_buf), &self.statement_fallbacks)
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
        let empty = Arc::<str>::from("");
        let qid_arc = |numeric: u32| -> Arc<str> {
            let mut buf = [0u8; 16];
            Arc::<str>::from(qid_slice(numeric, &mut buf))
        };
        Some(CompoundEntry {
            compound_qid: self.compound_qid(row).map(qid_arc)?,
            name: self
                .compound_names
                .get_arc(compound_slot)
                .unwrap_or_else(|| Arc::clone(&empty)),
            inchikey: self.compound_inchikeys.get_arc(compound_slot),
            smiles: self.compound_smiles.get_arc(compound_slot),
            smiles_isomeric: self.smiles_slot_is_isomeric(compound_slot),
            mass: self.compound_mass(compound_id),
            formula: self.compound_formulas.get_arc(compound_slot),
            taxon_qid: self
                .taxon_qid(row)
                .map_or_else(|| Arc::clone(&empty), qid_arc),
            taxon_name: taxon_slot
                .and_then(|slot| self.taxon_names.get_arc(slot))
                .unwrap_or_else(|| Arc::clone(&empty)),
            reference_qid: self
                .reference_qid(row)
                .map_or_else(|| Arc::clone(&empty), qid_arc),
            reference_node: self.reference_node_hashes.get_arc(row).unwrap_or(empty),
            ref_title: reference_slot.and_then(|slot| self.reference_titles.get_arc(slot)),
            ref_doi: reference_slot.and_then(|slot| self.reference_dois.get_arc(slot)),
            pub_year: self.reference_year(reference_id),
            statement: self.statement_text(row).map(Arc::<str>::from),
        })
    }
}
