// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Taxon, reference, and compound SPARQL lookup query builders.

use lotus_model::strip_doi_prefix;

use super::clause::limit_query;
use super::enrich::occurrences_query;
use super::select::compounds_by_taxon_query;
use super::shared::{
    CORE_PREFIXES, STRUCTURE_PREFIXES, escape_sparql_string, escape_structure_literal,
    sanitize_qid_or_q0,
};

/// Compounds an exact structure lookup keeps. The fingerprint ignores stereo, so
/// one flat sugar matches hundreds.
pub const STRUCTURE_LOOKUP_LIMIT: usize = 500;

pub(super) const LOOKUP_COMPOUND_PROPS: &str = concat!(
    "OPTIONAL { ?compound rdfs:label ?_label_en . FILTER(LANG(?_label_en) = \"en\") }\n",
    "  OPTIONAL { ?compound rdfs:label ?_label_mul . FILTER(LANG(?_label_mul) = \"mul\") }\n",
    "  BIND(COALESCE(?_label_mul, ?_label_en) AS ?compound_label)\n",
    "  OPTIONAL { ?compound wdt:P233 ?_smiles_conn . }\n",
    "  OPTIONAL { ?compound wdt:P2017 ?_smiles_iso . }\n",
    "  BIND(COALESCE(?_smiles_iso, ?_smiles_conn) AS ?canonical_smiles)",
);

/// Builds an indexed scientific-name (`P225`) taxon lookup query.
#[must_use]
pub fn taxon_lookup_query(name: &str) -> String {
    let escaped = escape_sparql_string(name);
    format!(
        concat!(
            "PREFIX wdt: <http://www.wikidata.org/prop/direct/>\n",
            "SELECT ?taxon ?taxon_name ?matched_by\n",
            "WHERE {{\n",
            "  VALUES ?taxon_name {{ \"{escaped}\" }}\n",
            "  ?taxon wdt:P225 ?taxon_name .\n",
            "  BIND(\"scientific\" AS ?matched_by)\n",
            "}}",
        ),
        escaped = escaped,
    )
}

/// Builds a case- and language-insensitive common-name (`P1843`) taxon lookup query.
#[must_use]
pub fn taxon_common_name_lookup_query(name: &str) -> String {
    let escaped = escape_sparql_string(name);
    format!(
        concat!(
            "PREFIX wdt: <http://www.wikidata.org/prop/direct/>\n",
            "PREFIX p: <http://www.wikidata.org/prop/>\n",
            "PREFIX ps: <http://www.wikidata.org/prop/statement/>\n",
            "SELECT ?taxon ?taxon_name ?matched_by\n",
            "WHERE {{\n",
            "  ?taxon p:P1843/ps:P1843 ?taxon_name .\n",
            "  FILTER(LCASE(STR(?taxon_name)) = LCASE(\"{escaped}\"))\n",
            "  BIND(\"common\" AS ?matched_by)\n",
            "}}",
        ),
        escaped = escaped,
    )
}

/// Builds a `LIMIT 1` occurrence probe checking whether `taxon_qid` has any recorded compound.
#[must_use]
pub fn taxon_has_compounds_query(taxon_qid: &str) -> String {
    limit_query(&occurrences_query(&compounds_by_taxon_query(taxon_qid)), 1)
}

/// Returns `true` when `csv` has at least one non-empty row after the header line and before any
/// `QLever` truncation notice (`!!!!>>#`).
#[must_use]
pub fn has_data_row(csv: &[u8]) -> bool {
    csv.split(|&byte| byte == b'\n')
        .map(<[u8]>::trim_ascii)
        .take_while(|line| !line.starts_with(b"!!!!>>#"))
        .filter(|line| !line.is_empty())
        .nth(1)
        .is_some()
}

/// Builds a bare DOI (`P356`) reference lookup query with prefix stripped and ASCII-uppercased.
#[must_use]
pub fn reference_by_doi_query(doi: &str) -> String {
    let canonical = escape_sparql_string(&strip_doi_prefix(doi).to_ascii_uppercase());
    format!("{CORE_PREFIXES}\nSELECT ?ref WHERE {{\n  ?ref wdt:P356 \"{canonical}\" .\n}}")
}

/// Builds a bare QID reference existence lookup query.
#[must_use]
pub fn reference_by_qid_query(qid: &str) -> String {
    let safe_qid = sanitize_qid_or_q0(qid);
    format!(
        concat!(
            "{prefixes}\n",
            "SELECT ?ref WHERE {{\n",
            "  VALUES ?ref {{ wd:{qid} }}\n",
            "  FILTER EXISTS {{ ?ref ?_p ?_o }}\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        qid = safe_qid,
    )
}

/// Builds a compound lookup query by Wikidata QID.
#[must_use]
pub fn compound_by_qid_query(qid: &str) -> String {
    let safe_qid = sanitize_qid_or_q0(qid);
    format!(
        concat!(
            "{prefixes}\n",
            "SELECT (xsd:integer(STRAFTER(STR(?compound), \"Q\")) AS ?compound_qid) ",
            "?compound_label ?canonical_smiles ?matched_by\n",
            "WHERE {{\n",
            "  VALUES ?compound {{ wd:{qid} }}\n",
            "  FILTER EXISTS {{ ?compound ?_p ?_o }}\n",
            "{props}\n",
            "  BIND(\"qid\" AS ?matched_by)\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        qid = safe_qid,
        props = LOOKUP_COMPOUND_PROPS,
    )
}

/// Builds a compound lookup query by `InChIKey` (`P235`).
#[must_use]
pub fn compound_inchikey_query(inchikey: &str) -> String {
    let escaped = escape_sparql_string(&inchikey.trim().to_ascii_uppercase());
    format!(
        concat!(
            "{prefixes}\n",
            "SELECT (xsd:integer(STRAFTER(STR(?compound), \"Q\")) AS ?compound_qid) ",
            "?compound_label ?canonical_smiles ?matched_by\n",
            "WHERE {{\n",
            "  VALUES ?name {{ \"{escaped}\" }}\n",
            "  ?compound wdt:P235 ?name .\n",
            "{props}\n",
            "  BIND(\"inchikey\" AS ?matched_by)\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        escaped = escaped,
        props = LOOKUP_COMPOUND_PROPS,
    )
}

/// Builds a lookup of every compound whose `InChIKey` starts with `skeleton`.
///
/// `skeleton` is the first block of an `InChIKey`, so the lookup returns every
/// stereoisomer, isotopologue and protonation state of one 2D structure. For
/// aspirin that is the acid, its anion, and its deuterated and ¹³C-labelled forms.
///
/// The match keeps the trailing `-`, so a block can only match a first block.
#[must_use]
pub fn compound_inchikey_skeleton_query(skeleton: &str) -> String {
    let escaped = escape_sparql_string(&skeleton.trim().to_ascii_uppercase());
    format!(
        concat!(
            "{prefixes}\n",
            "SELECT (xsd:integer(STRAFTER(STR(?compound), \"Q\")) AS ?compound_qid) ",
            "?compound_label ?canonical_smiles ?matched_by\n",
            "WHERE {{\n",
            "  ?compound wdt:P235 ?name .\n",
            "  FILTER(STRSTARTS(STR(?name), \"{escaped}-\"))\n",
            "{props}\n",
            "  BIND(\"inchikey_skeleton\" AS ?matched_by)\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        escaped = escaped,
        props = LOOKUP_COMPOUND_PROPS,
    )
}

/// Builds an IDSM/Sachem exact-structure (cutoff 1.0) compound lookup query.
///
/// It asks for one compound more than [`STRUCTURE_LOOKUP_LIMIT`], so a caller can
/// tell a full answer from a capped one.
#[must_use]
pub fn structure_compound_lookup_query(structure: &str) -> String {
    let literal = escape_structure_literal(structure);
    format!(
        concat!(
            "{prefixes}\n",
            "SELECT DISTINCT (xsd:integer(STRAFTER(STR(?compound), \"Q\")) AS ?compound_qid) ",
            "?compound_label ?canonical_smiles ?matched_by\n",
            "WHERE {{\n",
            "  {{\n",
            "    SELECT DISTINCT ?compound WHERE {{\n",
            "      SERVICE idsm:wikidata {{\n",
            "        ?compound sachem:similarCompoundSearch [\n",
            "          sachem:query {literal};\n",
            "          sachem:cutoff \"1\"^^xsd:double\n",
            "        ].\n",
            "      }}\n",
            "    }}\n",
            "    ORDER BY ?compound\n",
            "    LIMIT {limit}\n",
            "  }}\n",
            "{props}\n",
            "  BIND(\"structure\" AS ?matched_by)\n",
            "}}\n",
            "ORDER BY ?compound_qid",
        ),
        prefixes = STRUCTURE_PREFIXES,
        literal = literal,
        props = LOOKUP_COMPOUND_PROPS,
        limit = STRUCTURE_LOOKUP_LIMIT + 1,
    )
}
