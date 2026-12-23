// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Materialized occurrence rows, taxon matches, and dataset statistics.

use std::sync::Arc;

use rustc_hash::{FxBuildHasher, FxHashSet};

/// Materialized compound-taxon-reference occurrence row.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct CompoundEntry {
    /// Compound Wikidata QID.
    pub compound_qid: Arc<str>,
    /// Compound label (`mul` preferred over `en`).
    pub name: Arc<str>,
    /// IUPAC `InChIKey` (`P235`).
    pub inchikey: Option<Arc<str>>,
    /// Chemical `SMILES` (`P2017` preferred over `P233`).
    pub smiles: Option<Arc<str>>,
    /// Whether `smiles` is the isomeric `SMILES` (`P2017`) and not the
    /// canonical one (`P233`).
    pub smiles_isomeric: bool,
    /// Molecular mass (`P2067`) in daltons.
    pub mass: Option<f64>,
    /// ASCII-normalized molecular formula (`P274`).
    pub formula: Option<Arc<str>>,
    /// Taxon Wikidata QID, empty when absent.
    pub taxon_qid: Arc<str>,
    /// Taxon scientific name (`P225`), empty when absent.
    pub taxon_name: Arc<str>,
    /// Reference Wikidata QID, empty when absent.
    pub reference_qid: Arc<str>,
    /// Provenance reference node hash (`prov:wasDerivedFrom`), empty when absent.
    pub reference_node: Arc<str>,
    /// Reference title (`P1476`).
    pub ref_title: Option<Arc<str>>,
    /// Reference DOI (`P356`), unprefixed.
    pub ref_doi: Option<Arc<str>>,
    /// Publication year (`P577`).
    pub pub_year: Option<i16>,
    /// Backing Wikidata statement identifier without URI prefix.
    pub statement: Option<Arc<str>>,
}

/// Wikidata property that matched a taxon lookup string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub enum TaxonNameSource {
    /// Scientific name (`P225`).
    #[default]
    Scientific,
    /// Common vernacular name (`P1843`).
    Common,
}

/// Single taxon lookup candidate.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TaxonMatch {
    /// Matched taxon QID.
    pub qid: String,
    /// Matched label string from the endpoint.
    pub name: String,
    /// Property kind that produced the match.
    pub source: TaxonNameSource,
}

/// Aggregate cardinality metrics for a result set.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct DatasetStats {
    /// Distinct non-empty compound QIDs.
    pub n_compounds: usize,
    /// Distinct non-empty taxon QIDs.
    pub n_taxa: usize,
    /// Distinct non-empty reference QIDs.
    pub n_references: usize,
    /// Total rows including duplicates.
    pub n_entries: usize,
    /// Distinct `(compound_qid, taxon_qid, reference_qid)` triples with non-empty compound QID.
    pub n_entries_unique: usize,
    /// Distinct 2D structures: compounds counted by the first block of their
    /// `InChIKey`, so stereoisomers of one skeleton count once. Compounds with no
    /// `InChIKey` are not counted. `0` when not known, as for counts an endpoint
    /// aggregated without seeing the keys.
    #[serde(default)]
    pub n_skeletons: usize,
}

/// The first block of an `InChIKey`: the hash of its connectivity, which is the
/// same for every stereoisomer, isotopologue and protonation state of one 2D
/// structure.
#[must_use]
pub fn inchikey_skeleton(inchikey: &str) -> Option<&str> {
    let block = inchikey.trim().split('-').next()?;
    (block.len() == 14 && block.bytes().all(|b| b.is_ascii_uppercase())).then_some(block)
}

impl DatasetStats {
    /// Computes cardinality counts directly from materialized rows.
    #[must_use]
    pub fn from_entries(entries: &[CompoundEntry]) -> Self {
        let entity_cap = entries.len().min(4_096);
        let mut compounds = FxHashSet::with_capacity_and_hasher(entity_cap, FxBuildHasher);
        let mut taxa = FxHashSet::with_capacity_and_hasher(entity_cap, FxBuildHasher);
        let mut references = FxHashSet::with_capacity_and_hasher(entity_cap, FxBuildHasher);
        let mut triples =
            FxHashSet::with_capacity_and_hasher(entries.len().min(65_536), FxBuildHasher);
        let mut skeletons = FxHashSet::with_capacity_and_hasher(entity_cap, FxBuildHasher);

        for row in entries {
            if !row.compound_qid.is_empty()
                && let Some(skeleton) = row.inchikey.as_deref().and_then(inchikey_skeleton)
            {
                skeletons.insert(skeleton);
            }
            let taxon = row.taxon_qid.as_ref();
            if !taxon.is_empty() {
                taxa.insert(taxon);
            }
            let reference = row.reference_qid.as_ref();
            if !reference.is_empty() {
                references.insert(reference);
            }
            let compound = row.compound_qid.as_ref();
            if !compound.is_empty() {
                compounds.insert(compound);
                triples.insert((compound, taxon, reference));
            }
        }

        Self {
            n_compounds: compounds.len(),
            n_taxa: taxa.len(),
            n_references: references.len(),
            n_entries: entries.len(),
            n_entries_unique: triples.len(),
            n_skeletons: skeletons.len(),
        }
    }
}
