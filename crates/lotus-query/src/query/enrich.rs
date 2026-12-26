// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Occurrence-edge projection, count aggregation, and dictionary queries.

use std::fmt::Write as _;

use super::shared::{
    COMPOUND_PROPS_BLOCK, CORE_PREFIXES, DICT_REF_BLOCK_2, DICT_REF_BLOCK_4, MAIN_SELECT,
    REF_METADATA_BLOCK, YEAR_REBIND_TRIPLE,
};

/// Maximum `VALUES` list size for a single dictionary enrichment query before falling back to a
/// full scan.
pub const DICTIONARY_VALUES_LIMIT: usize = 50_000;

const NARROW_SELECT: &str = concat!(
    "\nSELECT\n",
    "  (xsd:integer(STRAFTER(STR(?c), \"Q\")) AS ?compound)\n",
    "  (xsd:integer(STRAFTER(STR(?t), \"Q\")) AS ?taxon)\n",
    "  ?taxon_name\n",
    "  (xsd:integer(STRAFTER(STR(?r), \"Q\")) AS ?ref_qid)\n",
);

const YEAR_FILTER_PREFIX: &str = "FILTER(BOUND(?ref_date)";

fn strip_display_blocks_for_narrow(fragment: &str) -> String {
    let stripped = fragment
        .replace(REF_METADATA_BLOCK, "")
        .replace(COMPOUND_PROPS_BLOCK, "");
    if stripped.contains(YEAR_FILTER_PREFIX) {
        let header = format!(
            "BIND(COALESCE(?r, wd:Q0) AS ?_year_ref)\n{YEAR_REBIND_TRIPLE}\n{YEAR_FILTER_PREFIX}"
        );
        stripped.replacen(YEAR_FILTER_PREFIX, &header, 1)
    } else {
        stripped
    }
}

/// Wraps a `SELECT` query in a 5-column `COUNT` aggregation, stripping display-only `OPTIONAL`
/// blocks.
#[must_use]
pub fn counts_query(base: &str) -> String {
    let Some(select_pos) = base.find("SELECT") else {
        return base.to_owned();
    };
    let Some((prefixes, body)) = base.split_at_checked(select_pos) else {
        return base.to_owned();
    };
    let inner = strip_display_blocks_for_narrow(body);
    format!(
        concat!(
            "{prefixes}\n",
            "SELECT\n",
            "  (COUNT(*) AS ?n_entries)\n",
            "  (COUNT(DISTINCT CONCAT(\n",
            "    STR(?compound), \"\\u001F\", ",
            "COALESCE(STR(?taxon), \"\"), \"\\u001F\", COALESCE(STR(?ref_qid), \"\")\n",
            "  )) AS ?n_entries_unique)\n",
            "  (COUNT(DISTINCT ?compound) AS ?n_compounds)\n",
            "  (COUNT(DISTINCT ?taxon) AS ?n_taxa)\n",
            "  (COUNT(DISTINCT ?ref_qid) AS ?n_references)\n",
            "WHERE {{\n",
            "  {{\n",
            "    {inner}\n",
            "  }}\n",
            "}}",
        ),
        prefixes = prefixes,
        inner = inner.trim(),
    )
}

/// Rewrites a 15-column `SELECT` query into the 4-column occurrence-edge query.
#[must_use]
pub fn occurrences_query(base: &str) -> String {
    if !base.contains(MAIN_SELECT) {
        return base.to_owned();
    }
    let projected = base.replacen(MAIN_SELECT, NARROW_SELECT, 1);
    strip_display_blocks_for_narrow(&projected)
}

fn values_qids_clause(var: &str, qids: &[u32]) -> String {
    let mut out = String::with_capacity(qids.len().saturating_mul(12).saturating_add(12));
    let _ = write!(out, "VALUES {var} {{");
    for &id in qids {
        let _ = write!(out, " wd:Q{id}");
    }
    out.push_str(" }");
    out
}

/// Builds the compound metadata dictionary enrichment query for `qids`.
#[must_use]
pub fn compound_dictionary_query(qids: &[u32]) -> String {
    let scope = if qids.len() > DICTIONARY_VALUES_LIMIT {
        concat!(
            "{\n",
            "    SELECT DISTINCT ?c ?compound_inchikey\n",
            "    WHERE {\n",
            "      ?c wdt:P235 ?compound_inchikey ;\n",
            "         p:P703 ?_s .\n",
            "      ?_s wikibase:rank ?_sr .\n",
            "      FILTER(?_sr != wikibase:DeprecatedRank)\n",
            "    }\n",
            "  }",
        )
        .to_owned()
    } else {
        format!(
            "{}\n  OPTIONAL {{ ?c wdt:P235 ?compound_inchikey . }}",
            values_qids_clause("?c", qids)
        )
    };
    format!(
        concat!(
            "{prefixes}\n",
            "SELECT\n",
            "  (xsd:integer(STRAFTER(STR(?c), \"Q\")) AS ?compound)\n",
            "  (COALESCE(?compoundLabelMul, ?compoundLabelEn) AS ?compoundLabel)\n",
            "  ?compound_inchikey\n",
            "  ?compound_smiles_conn\n",
            "  ?compound_smiles_iso\n",
            "  ?compound_mass\n",
            "  ?compound_formula\n",
            "WHERE {{\n",
            "  {scope}\n",
            "  OPTIONAL {{ ?c wdt:P233 ?compound_smiles_conn . }}\n",
            "  OPTIONAL {{ ?c wdt:P2017 ?compound_smiles_iso . }}\n",
            "  OPTIONAL {{ ?c wdt:P2067 ?compound_mass . }}\n",
            "  OPTIONAL {{ ?c wdt:P274 ?compound_formula . }}\n",
            "  OPTIONAL {{ ?c rdfs:label ?compoundLabelEn . ",
            "FILTER(LANG(?compoundLabelEn) = \"en\") }}\n",
            "  OPTIONAL {{ ?c rdfs:label ?compoundLabelMul . ",
            "FILTER(LANG(?compoundLabelMul) = \"mul\") }}\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        scope = scope,
    )
}

/// Builds the reference metadata dictionary enrichment query for `qids`.
#[must_use]
pub fn reference_dictionary_query(qids: &[u32]) -> String {
    let scope = if qids.len() > DICTIONARY_VALUES_LIMIT {
        concat!(
            "{\n",
            "    SELECT DISTINCT ?r\n",
            "    WHERE {\n",
            "      {\n",
            "        SELECT ?_s\n",
            "        WHERE {\n",
            "          ?_c wdt:P235 ?_ik ;\n",
            "              p:P703 ?_s .\n",
            "          ?_s wikibase:rank ?_sr .\n",
            "          FILTER(?_sr != wikibase:DeprecatedRank)\n",
            "        }\n",
            "      }\n",
            "      ?_s prov:wasDerivedFrom ?_rn .\n",
            "      ?_rn pr:P248 ?r .\n",
            "    }\n",
            "  }",
        )
        .to_owned()
    } else {
        values_qids_clause("?r", qids)
    };
    format!(
        concat!(
            "{prefixes}\n",
            "SELECT\n",
            "  (xsd:integer(STRAFTER(STR(?r), \"Q\")) AS ?ref_qid)\n",
            "  ?ref_title\n",
            "  ?ref_doi\n",
            "  (YEAR(?ref_date) AS ?ref_year)\n",
            "WHERE {{\n",
            "  {scope}\n",
            "  {dict_ref}\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        scope = scope,
        dict_ref = DICT_REF_BLOCK_2,
    )
}

/// Builds a combined `UNION` dictionary enrichment query for `compound_qids` and `reference_qids`.
#[must_use]
pub fn entity_dictionary_query(compound_qids: &[u32], reference_qids: &[u32]) -> String {
    let compounds = values_qids_clause("?c", compound_qids);
    let references = values_qids_clause("?r", reference_qids);
    format!(
        concat!(
            "{prefixes}\n",
            "SELECT\n",
            "  (xsd:integer(STRAFTER(STR(?c), \"Q\")) AS ?compound)\n",
            "  (COALESCE(?compoundLabelMul, ?compoundLabelEn) AS ?compoundLabel)\n",
            "  ?compound_inchikey\n",
            "  ?compound_smiles_conn\n",
            "  ?compound_smiles_iso\n",
            "  ?compound_mass\n",
            "  ?compound_formula\n",
            "  (xsd:integer(STRAFTER(STR(?r), \"Q\")) AS ?ref_qid)\n",
            "  ?ref_title\n",
            "  ?ref_doi\n",
            "  (YEAR(?ref_date) AS ?ref_year)\n",
            "WHERE {{\n",
            "  {{\n",
            "    {compounds}\n",
            "    OPTIONAL {{ ?c wdt:P235 ?compound_inchikey . }}\n",
            "    OPTIONAL {{ ?c wdt:P233 ?compound_smiles_conn . }}\n",
            "    OPTIONAL {{ ?c wdt:P2017 ?compound_smiles_iso . }}\n",
            "    OPTIONAL {{ ?c wdt:P2067 ?compound_mass . }}\n",
            "    OPTIONAL {{ ?c wdt:P274 ?compound_formula . }}\n",
            "    OPTIONAL {{ ?c rdfs:label ?compoundLabelEn . ",
            "FILTER(LANG(?compoundLabelEn) = \"en\") }}\n",
            "    OPTIONAL {{ ?c rdfs:label ?compoundLabelMul . ",
            "FILTER(LANG(?compoundLabelMul) = \"mul\") }}\n",
            "  }}\n",
            "  UNION\n",
            "  {{\n",
            "    {references}\n",
            "    {dict_ref}\n",
            "  }}\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        compounds = compounds,
        references = references,
        dict_ref = DICT_REF_BLOCK_4,
    )
}

/// Plans one combined or up to two separate dictionary enrichment queries for `compound_qids`
/// and `reference_qids`.
#[must_use]
pub fn dictionary_queries(compound_qids: &[u32], reference_qids: &[u32]) -> Vec<String> {
    dictionary_queries_for_scope(compound_qids, reference_qids, false)
}

/// Plans dictionary enrichment queries for `compound_qids` and `reference_qids`.
///
/// When `include_untaxonomised` is `true` and `compound_qids` exceeds
/// [`DICTIONARY_VALUES_LIMIT`], compound lookups are chunked into `VALUES ?c`
/// batches instead of falling back to a `p:P703`-scoped scan so untaxonomised
/// compounds are not silently dropped.
#[must_use]
pub fn dictionary_queries_for_scope(
    compound_qids: &[u32],
    reference_qids: &[u32],
    include_untaxonomised: bool,
) -> Vec<String> {
    if !compound_qids.is_empty()
        && !reference_qids.is_empty()
        && compound_qids.len().saturating_add(reference_qids.len()) <= DICTIONARY_VALUES_LIMIT
    {
        return vec![entity_dictionary_query(compound_qids, reference_qids)];
    }
    let mut queries = Vec::new();
    if !compound_qids.is_empty() {
        if include_untaxonomised && compound_qids.len() > DICTIONARY_VALUES_LIMIT {
            for chunk in compound_qids.chunks(DICTIONARY_VALUES_LIMIT) {
                queries.push(compound_dictionary_query(chunk));
            }
        } else {
            queries.push(compound_dictionary_query(compound_qids));
        }
    }
    if !reference_qids.is_empty() {
        queries.push(reference_dictionary_query(reference_qids));
    }
    queries
}
