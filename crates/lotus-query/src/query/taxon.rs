// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Taxon nomenclature selection and descendant closure SPARQL patterns.

use lotus_model::taxon_nomenclature::{self, Relation};
use lotus_model::{SearchCriteria, TaxonNomenclature};

use super::shared::sanitize_qid_or_q0;

/// Selection of taxon nomenclatural relationships expanded during taxon queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nomenclature {
    toggles: TaxonNomenclature,
}

impl Nomenclature {
    /// All four nomenclatural relationships enabled.
    pub const ALL_ON: Self = Self {
        toggles: TaxonNomenclature::ALL_ON,
    };

    /// All four nomenclatural relationships disabled.
    pub const ALL_OFF: Self = Self {
        toggles: TaxonNomenclature::ALL_OFF,
    };

    /// Enables only the accepted/synonym relation (`P1420` / `P12763`).
    #[must_use]
    pub const fn accepted_synonyms_only() -> Self {
        Self::single(&taxon_nomenclature::ACCEPTED_SYNONYM)
    }

    /// Enables only the basionym relation (`P566` / `P12766`).
    #[must_use]
    pub const fn basionyms_only() -> Self {
        Self::single(&taxon_nomenclature::BASIONYM)
    }

    /// Enables only the protonym / original-combination relation (`P1403` / `P12765`).
    #[must_use]
    pub const fn protonyms_only() -> Self {
        Self::single(&taxon_nomenclature::PROTONYM)
    }

    /// Enables only the replacement-name relation (`P694` / `P12764`).
    #[must_use]
    pub const fn replacements_only() -> Self {
        Self::single(&taxon_nomenclature::REPLACEMENT)
    }

    const fn single(relation: &Relation) -> Self {
        let mut toggles = TaxonNomenclature::ALL_OFF;
        toggles.set_for_relation(relation, true);
        Self { toggles }
    }

    /// Returns a copy with `relation` disabled.
    #[must_use]
    pub const fn without(mut self, relation: &Relation) -> Self {
        self.toggles.set_for_relation(relation, false);
        self
    }

    /// Returns a copy with `relation` enabled.
    #[must_use]
    pub const fn with(mut self, relation: &Relation) -> Self {
        self.toggles.set_for_relation(relation, true);
        self
    }

    /// Returns `true` when `relation` is enabled.
    #[must_use]
    pub const fn follows(&self, relation: &Relation) -> bool {
        self.toggles.for_relation(relation)
    }

    /// Enabled relations in canonical `taxon_nomenclature::ALL` order.
    #[must_use]
    pub fn enabled_relations(&self) -> Vec<Relation> {
        taxon_nomenclature::ALL
            .into_iter()
            .filter(|rel| self.follows(rel))
            .collect()
    }

    /// Deduplicated Wikidata property CURIEs across all enabled relations.
    #[must_use]
    pub fn properties(&self) -> Vec<&'static str> {
        let mut props = Vec::new();
        for rel in self.enabled_relations() {
            for prop in rel.properties() {
                if !props.contains(&prop) {
                    props.push(prop);
                }
            }
        }
        props
    }
}

impl Default for Nomenclature {
    fn default() -> Self {
        Self::ALL_ON
    }
}

impl From<&SearchCriteria> for Nomenclature {
    fn from(criteria: &SearchCriteria) -> Self {
        Self::from(&criteria.taxon_names)
    }
}

impl From<&TaxonNomenclature> for Nomenclature {
    fn from(toggles: &TaxonNomenclature) -> Self {
        Self { toggles: *toggles }
    }
}

fn build_nomenclature_path(nom: Nomenclature) -> Option<String> {
    let props = nom.properties();
    if props.is_empty() {
        return None;
    }
    let mut parts = Vec::with_capacity(props.len() * 2);
    for &p in &props {
        parts.push(p.to_owned());
    }
    for &p in &props {
        parts.push(format!("^{p}"));
    }
    Some(format!("({})", parts.join("|")))
}

pub(super) fn taxon_closure_pattern(qid: &str, nom: Nomenclature) -> String {
    let safe_qid = sanitize_qid_or_q0(qid);
    let Some(path) = build_nomenclature_path(nom) else {
        return format!("?t (wdt:P171*) wd:{safe_qid} .");
    };
    format!(
        concat!(
            "{{\n",
            "            SELECT ?desc\n",
            "            WHERE {{\n",
            "              {{\n",
            "                SELECT DISTINCT ?root\n",
            "                WHERE {{\n",
            "                  {{ VALUES ?root {{ wd:{qid} }} }}\n",
            "                  UNION\n",
            "                  {{ wd:{qid} {path} ?root . }}\n",
            "                }}\n",
            "              }}\n",
            "              ?desc (wdt:P171*) ?root .\n",
            "            }}\n",
            "          }}\n",
            "          {{\n",
            "            SELECT ?desc ?t\n",
            "            WHERE {{\n",
            "              {{\n",
            "                SELECT DISTINCT ?t\n",
            "                WHERE {{\n",
            "                  ?_s ps:P703 ?t .\n",
            "                }}\n",
            "              }}\n",
            "              ?t {path}? ?desc .\n",
            "            }}\n",
            "          }}",
        ),
        qid = safe_qid,
        path = path,
    )
}
