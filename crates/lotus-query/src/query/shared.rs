// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Shared SPARQL prefix blocks, projection columns, and literal escaping.

use lotus_model::{classify_structure, escape_double_quoted, sanitize_qid};

/// Column names projected by the 15-column main result `SELECT` clause.
pub const SELECT_COLUMNS: [&str; 15] = [
    "compound",
    "compoundLabel",
    "compound_inchikey",
    "compound_smiles_conn",
    "compound_smiles_iso",
    "compound_mass",
    "compound_formula",
    "taxon",
    "taxon_name",
    "ref_qid",
    "ref_node",
    "ref_title",
    "ref_doi",
    "ref_year",
    "statement_id",
];

macro_rules! core_prefixes_str {
    () => {
        concat!(
            "PREFIX xsd:    <http://www.w3.org/2001/XMLSchema#>\n",
            "PREFIX rdfs:   <http://www.w3.org/2000/01/rdf-schema#>\n",
            "PREFIX prov:   <http://www.w3.org/ns/prov#>\n",
            "PREFIX wd:     <http://www.wikidata.org/entity/>\n",
            "PREFIX wdt:    <http://www.wikidata.org/prop/direct/>\n",
            "PREFIX p:      <http://www.wikidata.org/prop/>\n",
            "PREFIX ps:     <http://www.wikidata.org/prop/statement/>\n",
            "PREFIX pq:     <http://www.wikidata.org/prop/qualifier/>\n",
            "PREFIX pr:     <http://www.wikidata.org/prop/reference/>\n",
            "PREFIX wikibase: <http://wikiba.se/ontology#>\n",
            "PREFIX schema: <http://schema.org/>\n",
        )
    };
}

pub(super) const CORE_PREFIXES: &str = core_prefixes_str!();

pub(super) const STRUCTURE_PREFIXES: &str = concat!(
    core_prefixes_str!(),
    "PREFIX sachem: <http://bioinfo.uochb.cas.cz/rdf/v1.0/sachem#>\n",
    "PREFIX idsm:   <https://idsm.elixir-czech.cz/sparql/endpoint/>\n",
);

pub(super) const SKOS_PREFIXES: &str = concat!(
    "PREFIX xsd:    <http://www.w3.org/2001/XMLSchema#>\n",
    "PREFIX rdfs:   <http://www.w3.org/2000/01/rdf-schema#>\n",
    "PREFIX wd:     <http://www.wikidata.org/entity/>\n",
    "PREFIX wdt:    <http://www.wikidata.org/prop/direct/>\n",
    "PREFIX skos:   <http://www.w3.org/2004/02/skos/core#>\n",
);

pub(super) const MAIN_SELECT: &str = concat!(
    "\nSELECT\n",
    "  (xsd:integer(STRAFTER(STR(?c), \"Q\")) AS ?compound)\n",
    "  ?compoundLabel\n",
    "  ?compound_inchikey\n",
    "  ?compound_smiles_conn\n",
    "  ?compound_smiles_iso\n",
    "  ?compound_mass\n",
    "  ?compound_formula\n",
    "  (xsd:integer(STRAFTER(STR(?t), \"Q\")) AS ?taxon)\n",
    "  ?taxon_name\n",
    "  (xsd:integer(STRAFTER(STR(?r), \"Q\")) AS ?ref_qid)\n",
    "  ?ref_node\n",
    "  ?ref_title\n",
    "  ?ref_doi\n",
    "  (YEAR(?ref_date) AS ?ref_year)\n",
    "  ?statement_id\n",
);

pub(super) const REF_METADATA_BLOCK: &str = concat!(
    "\n  BIND(COALESCE(?r, wd:Q0) AS ?_ref_source)\n",
    "  OPTIONAL { ?_ref_source wdt:P1476 ?ref_title. }\n",
    "  OPTIONAL { ?_ref_source wdt:P356 ?ref_doi. }\n",
    "  OPTIONAL { ?_ref_source wdt:P577 ?ref_date. }\n",
);

pub(super) const DICT_REF_BLOCK_2: &str = concat!(
    "OPTIONAL { ?r wdt:P1476 ?ref_title . }\n",
    "  OPTIONAL { ?r wdt:P356 ?ref_doi . }\n",
    "  OPTIONAL { ?r wdt:P577 ?ref_date . }",
);

pub(super) const DICT_REF_BLOCK_4: &str = concat!(
    "OPTIONAL { ?r wdt:P1476 ?ref_title . }\n",
    "    OPTIONAL { ?r wdt:P356 ?ref_doi . }\n",
    "    OPTIONAL { ?r wdt:P577 ?ref_date . }",
);

pub(super) const YEAR_REBIND_TRIPLE: &str = "?_year_ref wdt:P577 ?ref_date .";

pub(super) const COMPOUND_PROPS_BLOCK: &str = concat!(
    "\n  OPTIONAL { ?c rdfs:label ?compoundLabelEn. FILTER(LANG(?compoundLabelEn) = \"en\") }\n",
    "  OPTIONAL { ?c rdfs:label ?compoundLabelMul. FILTER(LANG(?compoundLabelMul) = \"mul\") }\n",
    "  BIND(COALESCE(?compoundLabelMul, ?compoundLabelEn) AS ?compoundLabel)\n",
    "  OPTIONAL { ?c wdt:P233 ?compound_smiles_conn. }\n",
    "  OPTIONAL { ?c wdt:P2017 ?compound_smiles_iso. }\n",
    "  OPTIONAL { ?c wdt:P2067 ?compound_mass. }\n",
    "  OPTIONAL { ?c wdt:P274 ?compound_formula. }\n",
);

const SUBSCRIPT_MAP: [(char, char); 10] = [
    ('₀', '0'),
    ('₁', '1'),
    ('₂', '2'),
    ('₃', '3'),
    ('₄', '4'),
    ('₅', '5'),
    ('₆', '6'),
    ('₇', '7'),
    ('₈', '8'),
    ('₉', '9'),
];

pub(super) fn sanitize_qid_or_q0(value: &str) -> String {
    sanitize_qid(value).unwrap_or_else(|| "Q0".to_owned())
}

pub(super) fn fold_subscripts_sparql(var: &str) -> String {
    SUBSCRIPT_MAP
        .iter()
        .fold(format!("STR({var})"), |expr, &(sub, ascii)| {
            format!("REPLACE({expr}, \"{sub}\", \"{ascii}\")")
        })
}

/// Escapes a string value for interpolation inside a double-quoted SPARQL literal.
#[must_use]
pub fn escape_sparql_string(value: &str) -> String {
    escape_double_quoted(value)
}

/// Escapes a chemical structure as a single-line double-quoted or multi-line triple-quoted SPARQL
/// literal.
#[must_use]
pub fn escape_structure_literal(structure: &str) -> String {
    let lf = structure.replace("\r\n", "\n").replace('\r', "\n");
    let molfile = classify_structure(&lf).is_molfile();
    let body = if molfile { lf.as_str() } else { lf.trim() };
    let escaped = body.replace('\\', r"\\");
    if molfile || body.contains('\n') {
        format!("'''{}'''", escaped.replace('\'', r"\'"))
    } else {
        format!("\"{}\"", escaped.replace('"', "\\\""))
    }
}
