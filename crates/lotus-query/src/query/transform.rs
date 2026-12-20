// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! CONSTRUCT rewriting, WDQS scholarly federation, and split heuristics.

use lotus_model::WDQS_SCHOLARLY;

use super::shared::{REF_METADATA_BLOCK, fold_subscripts_sparql};

use std::fmt::Write as _;

const YEAR_REBIND_TRIPLE: &str = "?_year_ref wdt:P577 ?ref_date .";

const BROAD_CLADE_QIDS: [&str; 63] = [
    "Q2382443",
    "Q19088",
    "Q756",
    "Q11905549",
    "Q133527",
    "Q133524",
    "Q192154",
    "Q131221",
    "Q1492103",
    "Q25814",
    "Q25314",
    "Q169458",
    "Q148604",
    "Q1363010",
    "Q165468",
    "Q165479",
    "Q165458",
    "Q1363022",
    "Q1363017",
    "Q165463",
    "Q2697791",
    "Q2697795",
    "Q134267",
    "Q25309",
    "Q132089",
    "Q28499",
    "Q25400",
    "Q21754",
    "Q155900",
    "Q156569",
    "Q21878",
    "Q44448",
    "Q21887",
    "Q53476",
    "Q26336",
    "Q146039",
    "Q158438",
    "Q27525",
    "Q156584",
    "Q21111",
    "Q145809",
    "Q21809",
    "Q134172",
    "Q28505",
    "Q43238",
    "Q27207",
    "Q21861",
    "Q21897",
    "Q21856",
    "Q26229",
    "Q21882",
    "Q27323",
    "Q764",
    "Q174645",
    "Q174663",
    "Q729",
    "Q10915",
    "Q1360",
    "Q5184",
    "Q25441",
    "Q10876",
    "Q131144",
    "Q93315",
];

/// Target `WDQS` endpoint selected by `wdqs_fallback`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackService {
    /// Main Wikidata Query Service endpoint.
    Main,
    /// Wikidata scholarly subgraph endpoint.
    Scholarly,
}

/// Rewrites a `SELECT` query into a `CONSTRUCT` query emitting LOTUS provenance triples.
#[must_use]
pub fn construct_from_select(select: &str) -> String {
    let Some(select_pos) = select.find("SELECT") else {
        return select.to_owned();
    };
    let Some((prefixes, after_select)) = select.split_at_checked(select_pos) else {
        return select.to_owned();
    };
    let Some(where_offset) = after_select.find("WHERE") else {
        return select.to_owned();
    };
    let Some(trailing) = after_select.get(where_offset..).map(str::trim) else {
        return select.to_owned();
    };
    let Some((where_body, suffix)) = trailing.rsplit_once('}') else {
        return select.to_owned();
    };
    let norm_formula = fold_subscripts_sparql("?compound_formula");
    format!(
        concat!(
            "{prefixes}\n",
            "CONSTRUCT {{\n",
            "  ?c wdt:P235 ?compound_inchikey .\n",
            "  ?c wdt:P233 ?compound_smiles_conn .\n",
            "  ?c wdt:P2017 ?compound_smiles_iso .\n",
            "  ?c wdt:P2067 ?compound_mass .\n",
            "  ?c wdt:P274 ?compound_formula_norm .\n",
            "  ?c rdfs:label ?compoundLabel .\n",
            "  ?c p:P703 ?statement_id .\n",
            "  ?statement_id ps:P703 ?t ;\n",
            "                prov:wasDerivedFrom ?ref_node .\n",
            "  ?ref_node pr:P248 ?r .\n",
            "  ?t wdt:P225 ?taxon_name .\n",
            "  ?r wdt:P1476 ?ref_title .\n",
            "  ?r wdt:P356 ?ref_doi .\n",
            "  ?r wdt:P577 ?ref_date .\n",
            "}}\n",
            "{where_body}\n",
            "  BIND({norm_formula} AS ?compound_formula_norm)\n",
            "}}{suffix}\n",
        ),
        prefixes = prefixes,
        where_body = where_body,
        norm_formula = norm_formula,
        suffix = suffix,
    )
}

/// Returns `true` for bare DOI reference lookup queries routed directly to `WDQS_SCHOLARLY`.
///
/// The keywords are looked for in the query *structure* only: the contents of
/// string literals are masked first. A DOI is upper-cased into the query, so
/// `10.1109/SERVICES.2008.31` carries the word `SERVICE`, and reading the raw
/// text sent that lookup to the main graph, where articles no longer live.
#[must_use]
pub fn is_reference_lookup(query: &str) -> bool {
    let structure = mask_string_literals(query);
    (structure.contains("SELECT ?ref WHERE {") || structure.contains("SELECT ?lookup ?ref WHERE {"))
        && structure.contains("wdt:P356")
        && !structure.contains("SERVICE")
        && !structure.contains("OPTIONAL")
}

/// Returns `query` with the contents of every string literal replaced by spaces.
///
/// Handles the four SPARQL literal forms (`"…"`, `'…'`, `"""…"""`, `'''…'''`) and
/// backslash escapes inside them, and leaves IRIs, comments and keywords alone.
/// Comments are not recognised, which is safe for the queries this crate builds:
/// they carry none.
fn mask_string_literals(query: &str) -> String {
    let mut out: Vec<u8> = Vec::with_capacity(query.len());
    let mut rest = query.as_bytes();
    while let Some(&b) = rest.first() {
        if b != b'"' && b != b'\'' {
            out.push(b);
            rest = rest.get(1..).unwrap_or_default();
            continue;
        }
        let long = rest.starts_with(&[b, b, b]);
        let delim: &[u8] = if long { &[b, b, b] } else { &[b] };
        out.extend_from_slice(delim);
        rest = rest.get(delim.len()..).unwrap_or_default();
        while let Some(&c) = rest.first() {
            if c == b'\\' {
                // The backslash and the byte it escapes.
                let escape = rest.get(..2).unwrap_or(rest);
                out.extend(escape.iter().map(|_| b' '));
                rest = rest.get(escape.len()..).unwrap_or_default();
                continue;
            }
            if rest.starts_with(delim) {
                out.extend_from_slice(delim);
                rest = rest.get(delim.len()..).unwrap_or_default();
                break;
            }
            if !long && (c == b'\n' || c == b'\r') {
                break;
            }
            // One output byte per input byte: a multi-byte UTF-8 char becomes
            // as many spaces as it has bytes.
            out.push(if c == b'\n' { b'\n' } else { b' ' });
            rest = rest.get(1..).unwrap_or_default();
        }
    }
    // Only whole characters inside literals are replaced with ASCII, so the
    // bytes stay UTF-8; the input itself is the fallback if they ever did not.
    String::from_utf8(out).unwrap_or_else(|_| query.to_owned())
}

/// Reference metadata for `subject` read from both halves of the split
/// Wikidata graph, at `indent`.
///
/// Since the 2025 graph split, `WDQS` main no longer holds scholarly articles
/// and the scholarly endpoint holds nothing else. A reference can be either: an
/// article, or a book, a database, a thesis. Each property is therefore asked of
/// the main graph locally and of the scholarly graph by federation, and the two
/// are merged with `COALESCE`.
///
/// The federation is itself `OPTIONAL`. `WDQS` joins a bare `SERVICE` as an
/// inner join, so a reference the scholarly graph does not hold lost its whole
/// row, not just its metadata (checked live, 2026-12-19: a book in `VALUES ?r`
/// came back only once the `SERVICE` was wrapped).
fn federated_reference_metadata(
    subject: &str,
    indent: &str,
    properties: &[(&str, &str)],
) -> String {
    let mut out = String::new();
    for (property, var) in properties {
        let _ = write!(
            out,
            "OPTIONAL {{ {subject} wdt:{property} ?_{var}_main . }}\n{indent}"
        );
    }
    let _ = writeln!(out, "OPTIONAL {{ SERVICE <{WDQS_SCHOLARLY}> {{");
    for (property, var) in properties {
        let _ = writeln!(
            out,
            "{indent}  OPTIONAL {{ {subject} wdt:{property} ?_{var}_sch . }}"
        );
    }
    let _ = write!(out, "{indent}}} }}");
    for (_, var) in properties {
        let _ = write!(
            out,
            "\n{indent}BIND(COALESCE(?_{var}_main, ?_{var}_sch) AS ?{var})"
        );
    }
    out
}

const REFERENCE_PROPERTIES: [(&str, &str); 3] = [
    ("P1476", "ref_title"),
    ("P356", "ref_doi"),
    ("P577", "ref_date"),
];

/// Routes `query` to `WDQS`: a DOI lookup to the scholarly endpoint, anything
/// else to the main one with reference metadata read from both graphs.
#[must_use]
pub fn wdqs_fallback(query: &str) -> (FallbackService, String) {
    const DICT_REF_2: &str = concat!(
        "OPTIONAL { ?r wdt:P1476 ?ref_title . }\n",
        "  OPTIONAL { ?r wdt:P356 ?ref_doi . }\n",
        "  OPTIONAL { ?r wdt:P577 ?ref_date . }",
    );
    const DICT_REF_4: &str = concat!(
        "OPTIONAL { ?r wdt:P1476 ?ref_title . }\n",
        "    OPTIONAL { ?r wdt:P356 ?ref_doi . }\n",
        "    OPTIONAL { ?r wdt:P577 ?ref_date . }",
    );

    if is_reference_lookup(query) {
        return (FallbackService::Scholarly, query.to_owned());
    }

    let fed_ref_meta = format!(
        "\n  BIND(COALESCE(?r, wd:Q0) AS ?_ref_source)\n  {}\n",
        federated_reference_metadata("?_ref_source", "  ", &REFERENCE_PROPERTIES)
    );
    let fed_dict_2 = federated_reference_metadata("?r", "  ", &REFERENCE_PROPERTIES);
    let fed_dict_4 = federated_reference_metadata("?r", "    ", &REFERENCE_PROPERTIES);
    let fed_year = federated_reference_metadata("?_year_ref", "", &[("P577", "ref_date")]);

    let rewritten = query
        .replace(REF_METADATA_BLOCK, &fed_ref_meta)
        .replace(DICT_REF_4, &fed_dict_4)
        .replace(DICT_REF_2, &fed_dict_2)
        .replace(YEAR_REBIND_TRIPLE, &fed_year);
    (FallbackService::Main, rewritten)
}

const fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Returns `true` if `query` contains `wd:{qid}` as a standalone prefixed token.
#[must_use]
pub fn contains_taxon_qid(query: &str, qid: &str) -> bool {
    if qid.is_empty() {
        return false;
    }
    query.match_indices("wd:").any(|(pos, _)| {
        let left_ok = pos == 0
            || query
                .as_bytes()
                .get(pos.saturating_sub(1))
                .is_some_and(|&b| !is_ident_byte(b));
        left_ok
            && query
                .get(pos + 3..)
                .and_then(|rest| rest.strip_prefix(qid))
                .is_some_and(|after| after.as_bytes().first().is_none_or(|&b| !is_ident_byte(b)))
    })
}

/// Returns `true` when `query` carries no structure, compound, reference, formula, mass, or year
/// filter.
#[must_use]
pub fn is_unnarrowed_query(query: &str) -> bool {
    const MARKERS: [&str; 6] = [
        "SERVICE idsm:wikidata",
        "VALUES ?c {",
        "VALUES ?r {",
        "FILTER(BOUND(?compound_formula))",
        "FILTER(?compound_mass",
        "FILTER(BOUND(?ref_date)",
    ];
    !MARKERS.iter().any(|m| query.contains(m))
}

/// Returns `true` when `query` should run via split occurrence + dictionary streams instead of
/// 15 columns.
#[must_use]
pub fn needs_split_occurrences(query: &str) -> bool {
    if !is_unnarrowed_query(query) {
        return false;
    }
    if !query.contains("wdt:P171*") {
        return true;
    }
    BROAD_CLADE_QIDS
        .iter()
        .any(|qid| contains_taxon_qid(query, qid))
}

#[cfg(test)]
#[path = "transform/tests.rs"]
mod tests;
