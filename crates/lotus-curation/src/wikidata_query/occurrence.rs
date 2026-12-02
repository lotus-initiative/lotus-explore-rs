// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `P703` occurrence `ASK` and batched lookup queries.

use super::statements::property;
use crate::CURATION_SPARQL_PREFIXES;

fn sanitize_qid(value: &str) -> Option<String> {
    let trimmed = value.trim();
    lotus_model::is_qid(trimmed).then(|| trimmed.to_ascii_uppercase())
}

fn sanitize_qid_or_sentinel(value: &str) -> String {
    sanitize_qid(value).unwrap_or_else(|| "Q0".to_string())
}

/// Whether a compound already has an occurrence in a taxon (excluding deprecated statements).
#[must_use]
pub fn has_occurrence_query(compound_qid: &str, taxon_qid: &str) -> String {
    format!(
        "{CURATION_SPARQL_PREFIXES}\n\
         ASK {{\n  \
           wd:{compound} p:{occurs} ?stmt .\n  \
           ?stmt ps:{occurs} wd:{taxon} ;\n        \
                 wikibase:rank ?rank .\n  \
           FILTER(?rank != wikibase:DeprecatedRank)\n\
         }}",
        compound = sanitize_qid_or_sentinel(compound_qid),
        occurs = property::OCCURS_IN_TAXON,
        taxon = sanitize_qid_or_sentinel(taxon_qid),
    )
}

/// Whether a compound already has an occurrence in a taxon stated in a specific
/// reference (`P248` on the `P703` statement's reference node), excluding
/// `wikibase:DeprecatedRank` statements.
#[must_use]
pub fn has_occurrence_with_ref_query(compound_qid: &str, taxon_qid: &str, ref_qid: &str) -> String {
    format!(
        "{CURATION_SPARQL_PREFIXES}\n\
         ASK {{\n  \
           wd:{compound} p:{occurs} ?stmt .\n  \
           ?stmt ps:{occurs} wd:{taxon} ;\n        \
                 wikibase:rank ?rank ;\n        \
                 prov:wasDerivedFrom ?refnode .\n  \
           ?refnode pr:P248 wd:{reference} .\n  \
           FILTER(?rank != wikibase:DeprecatedRank)\n\
         }}",
        compound = sanitize_qid_or_sentinel(compound_qid),
        occurs = property::OCCURS_IN_TAXON,
        taxon = sanitize_qid_or_sentinel(taxon_qid),
        reference = sanitize_qid_or_sentinel(ref_qid),
    )
}

/// The batched `(compound, taxon)` occurrence query (excluding deprecated statements).
#[must_use]
pub fn build_occurrence_query(pairs: &[(String, String)]) -> String {
    let values = pairs
        .iter()
        .filter_map(|(compound, taxon)| {
            Some(format!(
                "(wd:{} wd:{})",
                sanitize_qid(compound)?,
                sanitize_qid(taxon)?
            ))
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{CURATION_SPARQL_PREFIXES}\n\
         SELECT DISTINCT ?compound ?taxon WHERE {{\n  \
           VALUES (?compound ?taxon) {{ {values} }}\n  \
           ?compound p:{occurs} ?stmt .\n  \
           ?stmt ps:{occurs} ?taxon ;\n        \
                 wikibase:rank ?rank .\n  \
           FILTER(?rank != wikibase:DeprecatedRank)\n\
         }}",
        occurs = property::OCCURS_IN_TAXON,
    )
}

/// The batched `(compound, taxon, reference)` occurrence query.
#[must_use]
pub fn build_occurrence_with_ref_query(triples: &[(String, String, String)]) -> String {
    let values = triples
        .iter()
        .filter_map(|(compound, taxon, reference)| {
            Some(format!(
                "(wd:{} wd:{} wd:{})",
                sanitize_qid(compound)?,
                sanitize_qid(taxon)?,
                sanitize_qid(reference)?
            ))
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{CURATION_SPARQL_PREFIXES}\n\
         SELECT DISTINCT ?compound ?taxon ?ref WHERE {{\n  \
           VALUES (?compound ?taxon ?ref) {{ {values} }}\n  \
           ?compound p:{occurs} ?stmt .\n  \
           ?stmt ps:{occurs} ?taxon ;\n        \
                 wikibase:rank ?rank ;\n        \
                 prov:wasDerivedFrom ?refnode .\n  \
           ?refnode pr:P248 ?ref .\n  \
           FILTER(?rank != wikibase:DeprecatedRank)\n\
         }}",
        occurs = property::OCCURS_IN_TAXON,
    )
}
