// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Metadata seeding and finalization for columnar result builders.

use rustc_hash::{FxBuildHasher, FxHashSet};

use crate::DatasetStats;

use super::ingest::{ColumnarBuilder, RawRow};
use super::table::ColumnarResultSet;
use super::{next_generation, slot_to_id};

impl ColumnarBuilder {
    /// Copies metadata for matching compound and reference QIDs from `previous` and marks them
    /// seeded.
    pub fn seed_from(&mut self, previous: &ColumnarResultSet) {
        self.seeded_compounds.ensure_len(self.set.compounds.len());
        for slot in 0..self.set.compounds.len() {
            let id = slot_to_id(slot);
            if let Some(prev_id) = self
                .set
                .compounds
                .get(id)
                .and_then(|num| previous.compounds.lookup(num))
            {
                let prev_slot = prev_id as usize;
                self.fill_compound(
                    slot,
                    RawRow {
                        name: previous.compound_names.get(prev_slot).unwrap_or_default(),
                        inchikey: previous.compound_inchikeys.get(prev_slot),
                        smiles: previous.compound_smiles.get(prev_slot),
                        smiles_isomeric: previous.smiles_slot_is_isomeric(prev_slot),
                        mass: previous.compound_mass(prev_id),
                        formula: previous.compound_formulas.get(prev_slot),
                        ..RawRow::default()
                    },
                );
                self.seeded_compounds.insert(id);
            }
        }

        self.seeded_references.ensure_len(self.set.references.len());
        for slot in 0..self.set.references.len() {
            let id = slot_to_id(slot);
            if let Some(prev_id) = self
                .set
                .references
                .get(id)
                .and_then(|num| previous.references.lookup(num))
            {
                let prev_slot = prev_id as usize;
                self.fill_reference(
                    slot,
                    RawRow {
                        ref_title: previous.reference_titles.get(prev_slot),
                        ref_doi: previous.reference_dois.get(prev_slot),
                        pub_year: previous.reference_year(prev_id),
                        ..RawRow::default()
                    },
                );
                self.seeded_references.insert(id);
            }
        }
    }

    /// Freezes interning indexes, computes statistics, and finalizes the `ColumnarResultSet`.
    #[must_use]
    pub fn build(mut self) -> ColumnarResultSet {
        self.set.freeze_sparse_columns();
        let used_compounds = self.set.compounds.used(self.set.compound_ids.iter());
        let used_taxa = self.set.taxa.used(self.set.taxon_ids.iter());
        let used_references = self.set.references.used(self.set.reference_ids.iter());
        let mut triples =
            FxHashSet::with_capacity_and_hasher(self.set.compound_ids.len(), FxBuildHasher);
        for ((&c_id, &t_id), &r_id) in self
            .set
            .compound_ids
            .iter()
            .zip(&self.set.taxon_ids)
            .zip(&self.set.reference_ids)
        {
            triples.insert((c_id, t_id, r_id));
        }
        let skeletons: FxHashSet<&str> = (0..self.set.compounds.len())
            .filter(|&slot| u32::try_from(slot).is_ok_and(|id| used_compounds.contains(id)))
            .filter_map(|slot| self.set.compound_inchikeys.get(slot))
            .filter_map(crate::inchikey_skeleton)
            .collect();
        let n_skeletons = skeletons.len();
        let mut result = self.set;
        result.generation = next_generation();
        result.stats = DatasetStats {
            n_compounds: used_compounds.len(),
            n_taxa: used_taxa.len(),
            n_references: used_references.len(),
            n_entries: result.compound_ids.len(),
            n_entries_unique: triples.len(),
            n_skeletons,
        };
        result
    }
}
