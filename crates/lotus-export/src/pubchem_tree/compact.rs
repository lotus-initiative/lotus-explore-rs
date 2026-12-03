// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `PubChem`'s compact form of the trees: every level is an object keyed by
//! name, and compounds are keyed by `InChIKey`.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use super::index::non_empty_str;
use super::nodes::{
    ChemicalNode, ClassMember, CompoundNode, Pathway, Reference, TaxonNode, TreeNode,
};

/// One level: its QID when it has one, and its children by name (with colliding
/// sibling names disambiguated by QID).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Branch<'a, C> {
    #[serde(rename = "QID", skip_serializing_if = "Option::is_none")]
    qid: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    children: Option<BTreeMap<Cow<'a, str>, C>>,
}

/// Compact branch nodes provide a QID to disambiguate colliding sibling names.
trait CompactNode: TreeNode {
    fn disambiguator(&self) -> &str;
}

impl CompactNode for TaxonNode {
    fn disambiguator(&self) -> &str {
        &self.identifiers.qid
    }
}

impl CompactNode for ChemicalNode {
    fn disambiguator(&self) -> &str {
        &self.compound.identifiers.qid
    }
}

impl<'a, C> Branch<'a, C> {
    /// A branch over `nodes`, which has no `children` key when there are none.
    /// Sibling name collisions are disambiguated rather than overwriting an earlier sibling.
    fn new<N: CompactNode + 'a>(
        qid: Option<&'a str>,
        nodes: &'a [N],
        convert: impl Fn(&'a N) -> C,
    ) -> Self {
        let children = (!nodes.is_empty()).then(|| {
            let mut map: BTreeMap<Cow<'a, str>, C> = BTreeMap::new();
            for node in nodes {
                let name = node.name();
                let key = if map.contains_key(name) {
                    non_empty_str(node.disambiguator())
                        .map_or(Cow::Borrowed(name), |d| Cow::Owned(format!("{name} ({d})")))
                } else {
                    Cow::Borrowed(name)
                };
                map.insert(key, convert(node));
            }
            map
        });
        Self { qid, children }
    }

    fn insert(&mut self, key: Cow<'a, str>, child: C) {
        self.children.get_or_insert_default().insert(key, child);
    }
}

/// A compound keyed by one of its `InChIKey`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(super) struct CompactCompound<'a> {
    #[serde(rename = "Name", skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    #[serde(rename = "QID", skip_serializing_if = "Option::is_none")]
    qid: Option<&'a str>,
}

/// The compound once per `InChIKey`. "Unknown" is the Python generator's
/// placeholder for a missing name, so it is not written as one.
fn by_inchikey(compound: &CompoundNode) -> impl Iterator<Item = (&str, CompactCompound<'_>)> {
    compound.descriptors.inchikey.iter().map(|inchikey| {
        let leaf = CompactCompound {
            name: non_empty_str(&compound.name).filter(|&name| name != "Unknown"),
            qid: non_empty_str(&compound.identifiers.qid),
        };
        (inchikey.as_str(), leaf)
    })
}

/// A biological-tree entry: a taxon, or the organism record its NCBI id keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub(super) enum TaxonEntry<'a> {
    Taxon(Branch<'a, Self>),
    Organism(Organism<'a>),
}

/// A taxon's compounds, under the taxon's NCBI id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Organism<'a> {
    organism_name: [&'a str; 1],
    compounds: BTreeMap<&'a str, OrganismCompound<'a>>,
}

/// A compound of an organism, merged across every compound with its `InChIKey`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(super) struct OrganismCompound<'a> {
    #[serde(rename = "Name", skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    #[serde(rename = "QID", skip_serializing_if = "Option::is_none")]
    qid: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    references: Option<Vec<CompactReference<'a>>>,
    #[serde(skip)]
    cited: HashSet<(Option<&'a str>, Option<&'a str>)>,
}

/// A reference without its QID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(super) struct CompactReference<'a> {
    #[serde(rename = "DOI", skip_serializing_if = "Option::is_none")]
    doi: Option<&'a str>,
    #[serde(rename = "PMID", skip_serializing_if = "Option::is_none")]
    pmid: Option<&'a str>,
}

impl<'a> OrganismCompound<'a> {
    /// Take the first name and QID seen, and every reference not cited yet.
    fn merge(&mut self, compound: &'a CompoundNode, references: &'a [Reference]) {
        self.name = self.name.or_else(|| non_empty_str(&compound.name));
        self.qid = self
            .qid
            .or_else(|| non_empty_str(&compound.identifiers.qid));
        if references.is_empty() {
            return;
        }
        for r in references {
            if r.doi.is_none() && r.pmid.is_none() {
                continue;
            }
            let key = (r.doi.as_deref(), r.pmid.as_deref());
            if self.cited.insert(key) {
                self.references
                    .get_or_insert_default()
                    .push(CompactReference {
                        doi: key.0,
                        pmid: key.1,
                    });
            }
        }
    }
}

/// The biological tree in compact form.
pub(super) fn biological(tree: &[TaxonNode]) -> Branch<'_, TaxonEntry<'_>> {
    Branch::new(None, tree, taxon_entry)
}

fn taxon_entry(node: &TaxonNode) -> TaxonEntry<'_> {
    let mut branch = Branch::new(
        non_empty_str(&node.identifiers.qid),
        &node.children,
        taxon_entry,
    );
    if let (Some(ncbi), Some(organism)) = (&node.identifiers.ncbi_taxid, organism(node)) {
        branch.insert(Cow::Borrowed(ncbi.as_str()), TaxonEntry::Organism(organism));
    }
    TaxonEntry::Taxon(branch)
}

/// The taxon's compounds by `InChIKey`, or `None` when none has one.
fn organism(node: &TaxonNode) -> Option<Organism<'_>> {
    let mut compounds: BTreeMap<&str, OrganismCompound<'_>> = BTreeMap::new();
    for c in &node.compounds {
        for inchikey in &c.compound.descriptors.inchikey {
            compounds
                .entry(inchikey.as_str())
                .or_default()
                .merge(&c.compound, &c.references);
        }
    }
    (!compounds.is_empty()).then(|| Organism {
        organism_name: [node.name.as_str()],
        compounds,
    })
}

/// A chemical-tree entry: a class, or a compound under one of its `InChIKey`s.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub(super) enum ChemicalEntry<'a> {
    Class(Branch<'a, Self>),
    Compound(CompactCompound<'a>),
}

/// The chemical tree in compact form.
pub(super) fn chemical(tree: &[ChemicalNode]) -> Branch<'_, ChemicalEntry<'_>> {
    Branch::new(None, tree, chemical_entry)
}

fn chemical_entry(node: &ChemicalNode) -> ChemicalEntry<'_> {
    let mut branch = Branch::new(
        non_empty_str(&node.compound.identifiers.qid),
        &node.children,
        chemical_entry,
    );
    for (inchikey, compound) in by_inchikey(&node.compound) {
        branch.insert(Cow::Borrowed(inchikey), ChemicalEntry::Compound(compound));
    }
    ChemicalEntry::Class(branch)
}

/// One superclass in compact form: class → `InChIKey` → compound.
type ClassEntries<'a> = BTreeMap<&'a str, BTreeMap<&'a str, CompactCompound<'a>>>;

/// The `NPClassifier` tree in compact form. Compounds with no class have no
/// key to sit under, so a superclass or pathway left without a class goes.
pub(super) fn npclassifier(tree: &[Pathway]) -> Branch<'_, Branch<'_, ClassEntries<'_>>> {
    let pathways = tree
        .iter()
        .filter_map(|pathway| {
            let superclasses: BTreeMap<Cow<'_, str>, ClassEntries<'_>> = pathway
                .children
                .iter()
                .filter_map(|superclass| {
                    let classes: ClassEntries<'_> = superclass
                        .children
                        .iter()
                        .filter_map(|member| match member {
                            ClassMember::Class(class) => Some((
                                class.name.as_str(),
                                class.children.iter().flat_map(by_inchikey).collect(),
                            )),
                            ClassMember::Unclassified(_) => None,
                        })
                        .collect();
                    (!classes.is_empty())
                        .then_some((Cow::Borrowed(superclass.name.as_str()), classes))
                })
                .collect();
            (!superclasses.is_empty()).then(|| {
                let branch = Branch {
                    qid: None,
                    children: Some(superclasses),
                };
                (Cow::Borrowed(pathway.name.as_str()), branch)
            })
        })
        .collect();
    Branch {
        qid: None,
        children: Some(pathways),
    }
}
