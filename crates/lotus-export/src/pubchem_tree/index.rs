// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Per-QID indexes and parent-child hierarchies for the `PubChem` trees.

use std::collections::{BTreeMap, BTreeSet};

use rustc_hash::FxHashMap;

use super::fetch::{KeyValueRow, PubChemData, ReferenceRow};
use super::nodes::{CompoundNode, Descriptors, Qid, Reference};

/// An empty cell means "no value": the documents leave the key out.
pub(super) fn non_empty_str(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}

/// Owned variant of [`non_empty_str`] for index maps.
pub(super) fn non_empty(value: &str) -> Option<String> {
    non_empty_str(value).map(str::to_owned)
}

/// One compound's properties. The last row of a table wins, except that a
/// multilingual (`mul`) label is never overwritten by an English (`en`) one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct CompoundProps {
    pub(super) smiles_can: Option<String>,
    pub(super) smiles_iso: Option<String>,
    pub(super) smarts: Option<String>,
    pub(super) cxsmiles: Option<String>,
    pub(super) label: Option<String>,
    pub(super) label_is_mul: bool,
    /// Every `InChIKey` a compound-taxon row gives the compound. A compound
    /// "has taxa" exactly when this is not empty.
    pub(super) inchikeys: BTreeSet<String>,
}

impl CompoundProps {
    /// Whether the compound has an `InChIKey` and a taxon, which is what puts
    /// it in the biological tree and keeps it in the chemical one.
    pub(super) fn has_taxa(&self) -> bool {
        !self.inchikeys.is_empty()
    }

    /// The structures `NPClassifier` rows can be matched on.
    pub(super) fn smiles(&self) -> impl Iterator<Item = &String> {
        [&self.smiles_iso, &self.smiles_can].into_iter().flatten()
    }

    fn descriptors(&self) -> Descriptors {
        let smiles: BTreeSet<&String> = self.smiles().collect();
        Descriptors {
            inchikey: self.inchikeys.iter().cloned().collect(),
            smiles: smiles.into_iter().cloned().collect(),
            smarts: self.smarts.clone(),
            cxsmiles: self.cxsmiles.clone(),
        }
    }
}

/// One taxon's properties.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TaxonProps {
    pub(super) name: Option<String>,
    pub(super) ncbi: Option<String>,
}

/// One reference's identifiers; empty cells are `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ReferenceProps {
    doi: Option<String>,
    pmid: Option<String>,
}

/// Every table but the two hierarchies, indexed by QID.
#[derive(Debug, Clone, Default)]
pub(super) struct Index {
    pub(super) compounds: FxHashMap<String, CompoundProps>,
    pub(super) taxa: FxHashMap<String, TaxonProps>,
    /// `compound` → `taxon` → reference QID → identifiers. Ordered by QID so
    /// references citing the same DOI and PMID always list in the same order.
    references: FxHashMap<String, FxHashMap<String, BTreeMap<String, ReferenceProps>>>,
}

impl Index {
    pub(super) fn new(data: &PubChemData) -> Self {
        Self {
            compounds: index_compounds(data),
            taxa: index_taxa(data),
            references: index_references(data),
        }
    }

    /// See [`CompoundProps::has_taxa`]; an unknown compound has none.
    pub(super) fn has_taxa(&self, compound: &str) -> bool {
        self.compounds
            .get(compound)
            .is_some_and(CompoundProps::has_taxa)
    }

    /// The compound under its label (its QID when it has none).
    pub(super) fn compound_node(&self, compound: &str) -> CompoundNode {
        let props = self.compounds.get(compound);
        CompoundNode {
            name: props
                .and_then(|p| p.label.clone())
                .unwrap_or_else(|| compound.to_string()),
            identifiers: Qid {
                qid: compound.to_string(),
            },
            descriptors: props.map_or_else(Descriptors::default, CompoundProps::descriptors),
        }
    }

    /// The references for one compound-taxon pair, by DOI then PMID.
    pub(super) fn references(&self, compound: &str, taxon: &str) -> Vec<Reference> {
        let mut list: Vec<Reference> = self
            .references
            .get(compound)
            .and_then(|by_taxon| by_taxon.get(taxon))
            .into_iter()
            .flatten()
            .map(|(qid, props)| Reference {
                qid: qid.clone(),
                doi: props.doi.clone(),
                pmid: props.pmid.clone(),
            })
            .collect();
        list.sort_by(|a, b| (&a.doi, &a.pmid).cmp(&(&b.doi, &b.pmid)));
        list
    }
}

/// A two-column table and where each value goes on a compound.
type Column<'a> = (&'a [KeyValueRow], fn(&mut CompoundProps, &str));

fn index_compounds(data: &PubChemData) -> FxHashMap<String, CompoundProps> {
    let mut compounds: FxHashMap<String, CompoundProps> = FxHashMap::default();
    let columns: [Column<'_>; 4] = [
        (&data.compound_smiles_can, |p, v| {
            if let Some(s) = non_empty(v) {
                p.smiles_can = Some(s);
            }
        }),
        (&data.compound_smiles_iso, |p, v| {
            if let Some(s) = non_empty(v) {
                p.smiles_iso = Some(s);
            }
        }),
        (&data.compound_smarts, |p, v| {
            if let Some(s) = non_empty(v) {
                p.smarts = Some(s);
            }
        }),
        (&data.compound_cxsmiles, |p, v| {
            if let Some(s) = non_empty(v) {
                p.cxsmiles = Some(s);
            }
        }),
    ];
    for (rows, set) in columns {
        fill(&mut compounds, rows, set);
    }
    for row in &data.compound_taxon {
        if row.compound.is_empty() {
            continue;
        }
        let entry = compounds.entry(row.compound.clone()).or_default();
        if let Some(ik) = non_empty(&row.inchikey) {
            entry.inchikeys.insert(ik);
        }
    }
    for row in &data.compound_label {
        if row.compound.is_empty() {
            continue;
        }
        let is_mul = row.lang == "mul";
        let entry = compounds.entry(row.compound.clone()).or_default();
        if (is_mul || !entry.label_is_mul)
            && let Some(label) = non_empty(&row.label)
        {
            entry.label = Some(label);
            entry.label_is_mul = is_mul;
        }
    }
    compounds
}

fn index_taxa(data: &PubChemData) -> FxHashMap<String, TaxonProps> {
    let mut taxa: FxHashMap<String, TaxonProps> = FxHashMap::default();
    fill(&mut taxa, &data.taxon_name, |t, v| {
        if let Some(name) = non_empty(v) {
            t.name = Some(name);
        }
    });
    fill(&mut taxa, &data.taxon_ncbi, |t, v| {
        if let Some(ncbi) = non_empty(v) {
            t.ncbi = Some(ncbi);
        }
    });
    taxa
}

fn index_references(
    data: &PubChemData,
) -> FxHashMap<String, FxHashMap<String, BTreeMap<String, ReferenceProps>>> {
    let mut references: FxHashMap<String, FxHashMap<String, BTreeMap<String, ReferenceProps>>> =
        FxHashMap::default();
    let mut cite = |rows: &[ReferenceRow], set: fn(&mut ReferenceProps, String)| {
        for row in rows {
            if row.compound.is_empty() || row.taxon.is_empty() || row.reference.is_empty() {
                continue;
            }
            if let Some(val) = non_empty(&row.value) {
                let reference = references
                    .entry(row.compound.clone())
                    .or_default()
                    .entry(row.taxon.clone())
                    .or_default()
                    .entry(row.reference.clone())
                    .or_default();
                set(reference, val);
            }
        }
    };
    cite(&data.reference_doi, |r, doi| r.doi = Some(doi));
    cite(&data.reference_pmid, |r, pmid| r.pmid = Some(pmid));
    references
}

/// Assign one typed key-value table to the properties of each row's key QID.
fn fill<P: Default>(
    index: &mut FxHashMap<String, P>,
    rows: &[KeyValueRow],
    set: impl Fn(&mut P, &str),
) {
    for row in rows {
        if row.key.is_empty() {
            continue;
        }
        set(index.entry(row.key.clone()).or_default(), &row.value);
    }
}

/// A `subclass of` / `parent taxon` hierarchy read from child-parent rows.
#[derive(Debug, Clone, Default)]
pub(super) struct Hierarchy {
    parents_of: FxHashMap<String, Vec<String>>,
    children_of: FxHashMap<String, Vec<String>>,
}

impl Hierarchy {
    pub(super) fn new(rows: &[KeyValueRow]) -> Self {
        let mut hierarchy = Self::default();
        for row in rows {
            if row.key.is_empty() || row.value.is_empty() {
                continue;
            }
            hierarchy
                .parents_of
                .entry(row.key.clone())
                .or_default()
                .push(row.value.clone());
            hierarchy
                .children_of
                .entry(row.value.clone())
                .or_default()
                .push(row.key.clone());
        }
        for list in hierarchy
            .parents_of
            .values_mut()
            .chain(hierarchy.children_of.values_mut())
        {
            list.sort_unstable();
            list.dedup();
        }
        hierarchy
    }

    /// All distinct QIDs appearing as parents or children, sorted by QID.
    pub(super) fn all_qids(&self) -> Vec<&String> {
        let qids: BTreeSet<&String> = self
            .children_of
            .keys()
            .chain(self.parents_of.keys())
            .collect();
        qids.into_iter().collect()
    }

    /// The parents in sorted, deduplicated QID order.
    pub(super) fn parents(&self, qid: &str) -> &[String] {
        self.parents_of.get(qid).map_or(&[], Vec::as_slice)
    }

    /// The children in sorted, deduplicated QID order.
    pub(super) fn children(&self, qid: &str) -> &[String] {
        self.children_of.get(qid).map_or(&[], Vec::as_slice)
    }

    /// Every QID that has a child but no parent, by QID so that which root
    /// claims a shared descendant first does not depend on hash order.
    pub(super) fn roots(&self) -> Vec<&String> {
        let mut roots: Vec<&String> = self
            .children_of
            .keys()
            .filter(|qid| !self.parents_of.contains_key(*qid))
            .collect();
        roots.sort_unstable();
        roots
    }
}
