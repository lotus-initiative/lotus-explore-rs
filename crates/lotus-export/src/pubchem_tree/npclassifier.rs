// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The `NPClassifier` tree: pathway → superclass → class → compound, read from
//! the classifier's cache and matched to Wikidata compounds by SMILES.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use rustc_hash::FxHashMap;

use super::index::Index;
use super::nodes::{
    ClassMember, Classification, CompoundNode, Descriptors, Level, Pathway, Qid, Superclass,
    sort_by_name,
};
use crate::pipeline::{Row, cell};

/// The class name the Python generator files a classless compound under. A
/// class of that name is read the same way, and the name decides where those
/// compounds sit among the classes before the sort by name.
const UNCLASSIFIED: &str = "_unclassified";

/// One superclass's SMILES, by class and without one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct SuperclassMembers {
    pub(super) classes: BTreeMap<String, BTreeSet<String>>,
    pub(super) unclassified: BTreeSet<String>,
}

/// pathway → superclass → members, as the cache classifies the SMILES.
pub(super) type Classified = BTreeMap<String, BTreeMap<String, SuperclassMembers>>;

/// `NPClassifier`'s own ontology: the superclasses of a class, and the pathways
/// of a superclass, from the classifier's `index_v1.json` (see the data file's
/// header for the pinned commit and licence).
struct Ontology {
    superclasses_of: FxHashMap<&'static str, Vec<&'static str>>,
    pathways_of: FxHashMap<&'static str, Vec<&'static str>>,
}

static ONTOLOGY: std::sync::LazyLock<Ontology> = std::sync::LazyLock::new(|| {
    let mut ontology = Ontology {
        superclasses_of: FxHashMap::default(),
        pathways_of: FxHashMap::default(),
    };
    let lines = include_str!("../../data/npclassifier-hierarchy.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1);
    for line in lines {
        let mut fields = line.split('\t');
        let (Some(level), Some(name), Some(parent)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let map = match level {
            "class" => &mut ontology.superclasses_of,
            "superclass" => &mut ontology.pathways_of,
            _ => continue,
        };
        map.entry(name).or_default().push(parent);
    }
    ontology
});

/// The parents a name has among the row's `predicted` ones.
///
/// The classifier predicts each level on its own, so its lists do not line up
/// by position: a class belongs under the superclasses the ontology gives it.
/// The row's own predictions narrow that when they agree with it; when they do
/// not (the classifier named a class but not its superclass), the ontology
/// decides. A name the ontology does not know, from a newer classifier, goes
/// under every predicted parent, as there is nothing better to go on.
fn parents<'a>(known: Option<&Vec<&'static str>>, predicted: &[&'a str]) -> Vec<&'a str>
where
    'static: 'a,
{
    let Some(known) = known.filter(|k| !k.is_empty()) else {
        return predicted.to_vec();
    };
    let agreed: Vec<&str> = predicted
        .iter()
        .copied()
        .filter(|p| known.contains(p))
        .collect();
    if agreed.is_empty() {
        known.clone()
    } else {
        agreed
    }
}

/// Classify every error-free row with a SMILES under `NPClassifier`'s ontology.
///
/// Each class goes under its own superclass, and each superclass under its
/// own pathway (see [`parents`]). A predicted superclass none of the row's
/// classes belongs to keeps the SMILES unclassified.
pub(super) fn classify(rows: &[Row]) -> Classified {
    let ontology = &*ONTOLOGY;
    let mut classified = Classified::new();
    for row in rows {
        let smiles = cell(row, "smiles");
        if !cell(row, "error").is_empty() || smiles.is_empty() {
            continue;
        }
        let pathways = levels(cell(row, "pathway"));
        let superclasses = levels(cell(row, "superclass"));
        let classes: Vec<&str> = levels(cell(row, "class"))
            .into_iter()
            .filter(|c| *c != UNCLASSIFIED)
            .collect();

        // superclass → the row's classes under it.
        let mut placed: BTreeMap<&str, BTreeSet<&str>> =
            superclasses.iter().map(|s| (*s, BTreeSet::new())).collect();
        for class in &classes {
            for superclass in parents(ontology.superclasses_of.get(class), &superclasses) {
                placed.entry(superclass).or_default().insert(class);
            }
        }
        for (superclass, its_classes) in placed {
            for pathway in parents(ontology.pathways_of.get(superclass), &pathways) {
                let members = classified
                    .entry(pathway.to_string())
                    .or_default()
                    .entry(superclass.to_string())
                    .or_default();
                if its_classes.is_empty() {
                    members.unclassified.insert(smiles.to_string());
                }
                for class in &its_classes {
                    members
                        .classes
                        .entry((*class).to_string())
                        .or_default()
                        .insert(smiles.to_string());
                }
            }
        }
    }
    classified
}

/// The non-empty values of one ` $ `-separated multi-value cell.
fn levels(raw: &str) -> Vec<&str> {
    raw.split(" $ ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// The Wikidata compound a SMILES belongs to, with every `InChIKey` it has.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SmilesEntry {
    qid: String,
    inchikeys: BTreeSet<String>,
}

/// SMILES → compound, for the compounds that have taxa.
#[derive(Debug, Clone, Default)]
pub(super) struct SmilesIndex(FxHashMap<String, SmilesEntry>);

impl SmilesIndex {
    /// A SMILES shared by several compounds names the lexicographically smallest
    /// QID and carries the `InChIKey`s of them all.
    pub(super) fn new(index: &Index) -> Self {
        let mut entries: FxHashMap<String, SmilesEntry> = FxHashMap::default();
        for (compound, props) in &index.compounds {
            if !props.has_taxa() {
                continue;
            }
            for smiles in props.smiles() {
                let entry = if let Some(entry) = entries.get_mut(smiles.as_str()) {
                    entry
                } else {
                    entries.insert(
                        smiles.clone(),
                        SmilesEntry {
                            qid: compound.clone(),
                            inchikeys: BTreeSet::new(),
                        },
                    );
                    if let Some(entry) = entries.get_mut(smiles.as_str()) {
                        entry
                    } else {
                        continue;
                    }
                };
                if compound < &entry.qid {
                    entry.qid.clone_from(compound);
                }
                entry.inchikeys.extend(props.inchikeys.iter().cloned());
            }
        }
        Self(entries)
    }

    /// The compound leaf for one classified SMILES, under its label.
    fn leaf(&self, smiles: &str, index: &Index) -> Option<CompoundNode> {
        let entry = self.0.get(smiles)?;
        Some(CompoundNode {
            name: index
                .compounds
                .get(&entry.qid)
                .and_then(|p| p.label.clone())
                .unwrap_or_else(|| smiles.to_string()),
            identifiers: Qid {
                qid: entry.qid.clone(),
            },
            descriptors: Descriptors {
                inchikey: entry.inchikeys.iter().cloned().collect(),
                smiles: vec![smiles.to_string()],
                ..Descriptors::default()
            },
        })
    }
}

/// Build the `NPClassifier` tree, keeping only levels with a known compound.
pub(super) fn npclassifier_tree(
    classified: &Classified,
    smiles: &SmilesIndex,
    index: &Index,
) -> Vec<Pathway> {
    classified
        .iter()
        .filter_map(|(pathway, superclasses)| {
            let children: Vec<Superclass> = superclasses
                .iter()
                .filter_map(|(name, members)| superclass(name, members, smiles, index))
                .collect();
            (!children.is_empty()).then(|| Classification {
                level: Level::Pathway,
                name: pathway.clone(),
                children,
            })
        })
        .collect()
}

/// One superclass node: its classes with a known compound, and its known
/// unclassified compounds as bare leaves.
fn superclass(
    name: &str,
    members: &SuperclassMembers,
    smiles: &SmilesIndex,
    index: &Index,
) -> Option<Superclass> {
    let leaves = |set: &BTreeSet<String>| -> Vec<CompoundNode> {
        set.iter().filter_map(|s| smiles.leaf(s, index)).collect()
    };
    let class = |(class, set): (&String, &BTreeSet<String>)| {
        let children = leaves(set);
        (!children.is_empty()).then(|| {
            ClassMember::Class(Classification {
                level: Level::Class,
                name: class.clone(),
                children,
            })
        })
    };
    let before = (Bound::Unbounded, Bound::Excluded(UNCLASSIFIED));
    let after = (Bound::Excluded(UNCLASSIFIED), Bound::Unbounded);
    let children: Vec<ClassMember> = members
        .classes
        .range::<str, _>(before)
        .filter_map(class)
        .chain(
            leaves(&members.unclassified)
                .into_iter()
                .map(ClassMember::Unclassified),
        )
        .chain(members.classes.range::<str, _>(after).filter_map(class))
        .collect();
    (!children.is_empty()).then(|| Classification {
        level: Level::Superclass,
        name: name.to_string(),
        children: sort_by_name(children),
    })
}
