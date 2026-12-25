// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! CONSTRUCT rewriting, WDQS scholarly federation, and split heuristics.

use lotus_model::WDQS_SCHOLARLY;

use super::shared::{DICT_REF_BLOCK_2, DICT_REF_BLOCK_4, REF_METADATA_BLOCK, YEAR_REBIND_TRIPLE};

use std::fmt::Write as _;

const BROAD_CLADE_QIDS: [&str; 63] = [
    "Q2382443",  // Biota
    "Q19088",    // Eukaryota
    "Q756",      // Plantae
    "Q11905549", // Viridiplantae
    "Q133527",   // Streptophyta
    "Q133524",   // Streptophytina
    "Q192154",   // Embryophyta
    "Q131221",   // Tracheophytes
    "Q1492103",  // Euphyllophyta
    "Q25814",    // Spermatophyta
    "Q25314",    // Magnoliopsida
    "Q169458",   // Angiosperms
    "Q148604",   // Mesangiospermae
    "Q1363010",  // Pentapetalae
    "Q165468",   // eudicots
    "Q165479",   // core eudicots
    "Q165458",   // asterids
    "Q1363022",  // campanulids
    "Q1363017",  // lamiids
    "Q165463",   // rosids
    "Q2697791",  // fabids
    "Q2697795",  // malvids
    "Q134267",   // Liliopsida / monocots
    "Q25309",    // Magnoliids
    "Q132089",   // Pinophyta / Acrogymnospermae
    "Q28499",    // Asterales
    "Q25400",    // Asteraceae
    "Q21754",    // Gentianales
    "Q155900",   // Apocynaceae
    "Q156569",   // Rubiaceae
    "Q21878",    // Fabales
    "Q44448",    // Fabaceae
    "Q21887",    // Lamiales
    "Q53476",    // Lamiaceae
    "Q26336",    // Sapindales
    "Q146039",   // Rutaceae
    "Q158438",   // Meliaceae
    "Q27525",    // Malpighiales
    "Q156584",   // Euphorbiaceae
    "Q21111",    // Apiales
    "Q145809",   // Apiaceae
    "Q21809",    // Solanales
    "Q134172",   // Solanaceae
    "Q28505",    // Poales
    "Q43238",    // Poaceae
    "Q27207",    // Ranunculales
    "Q21861",    // Myrtales
    "Q21897",    // Ericales
    "Q21856",    // Caryophyllales
    "Q26229",    // Asparagales
    "Q21882",    // Rosales
    "Q27323",    // Brassicales
    "Q764",      // Fungi
    "Q174645",   // Ascomycota
    "Q174663",   // Basidiomycota
    "Q729",      // Animalia
    "Q10915",    // Chordata
    "Q1360",     // Arthropoda
    "Q5184",     // Porifera
    "Q25441",    // Cnidaria
    "Q10876",    // Bacteria
    "Q131144",   // Actinomycetota
    "Q93315",    // Cyanobacteria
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
    format!(
        concat!(
            "{prefixes}\n",
            "CONSTRUCT {{\n",
            "  ?c wdt:P235 ?compound_inchikey .\n",
            "  ?c wdt:P233 ?compound_smiles_conn .\n",
            "  ?c wdt:P2017 ?compound_smiles_iso .\n",
            "  ?c wdt:P2067 ?compound_mass .\n",
            "  ?c wdt:P274 ?compound_formula .\n",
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
            "}}{suffix}\n",
        ),
        prefixes = prefixes,
        where_body = where_body,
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

/// Returns `query` with string literal contents replaced by spaces, leaving
/// IRIs (`<...>`), keywords, and punctuation intact.
///
/// Handles `"..."`, `'...'`, `"""..."""`, and `'''...'''` with backslash
/// escapes and extra trailing quotes on triple-quoted literals. Comments are
/// not stripped (queries built by this crate contain none).
fn mask_string_literals(query: &str) -> String {
    let mut out: Vec<u8> = Vec::with_capacity(query.len());
    let mut rest = query.as_bytes();
    while let Some(&b) = rest.first() {
        if b == b'<' {
            // Skip `<...>` IRIs so an apostrophe inside an IRIREF does not start a literal.
            out.push(b);
            rest = rest.get(1..).unwrap_or_default();
            while let Some(&c) = rest.first() {
                out.push(c);
                rest = rest.get(1..).unwrap_or_default();
                if c == b'>' || c == b'\n' {
                    break;
                }
            }
            continue;
        }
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
                let escape = rest.get(..2).unwrap_or(rest);
                out.extend(escape.iter().map(|_| b' '));
                rest = rest.get(escape.len()..).unwrap_or_default();
                continue;
            }
            if rest.starts_with(delim) {
                if long {
                    // Up to two extra quotes may belong to the literal body before the closing `"""`/`'''`.
                    let run = rest.iter().take_while(|&&c| c == b).count();
                    let extra = run.saturating_sub(3);
                    out.extend(std::iter::repeat_n(b' ', extra));
                    out.extend_from_slice(delim);
                    rest = rest.get(run..).unwrap_or_default();
                } else {
                    out.extend_from_slice(delim);
                    rest = rest.get(delim.len()..).unwrap_or_default();
                }
                break;
            }
            if !long && (c == b'\n' || c == b'\r') {
                break;
            }
            out.push(if c == b'\n' { b'\n' } else { b' ' });
            rest = rest.get(1..).unwrap_or_default();
        }
    }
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

fn rewrite_reference_by_qid_fallback(query: &str) -> Option<String> {
    const VALUES_PREFIX: &str = "VALUES ?ref { wd:";
    const EXISTS_CLAUSE: &str = "FILTER EXISTS { ?ref ?_p ?_o }";
    if !query.contains("SELECT ?ref WHERE {") || !query.contains(EXISTS_CLAUSE) {
        return None;
    }
    let start = query.find(VALUES_PREFIX)? + VALUES_PREFIX.len();
    let rest = query.get(start..)?;
    let end = rest.find(" }")?;
    let qid = rest.get(..end)?.trim();
    if !lotus_model::is_qid(qid) {
        return None;
    }
    // Check both graphs via independent LIMIT 1 subqueries so scholarly articles
    // absent from WDQS main still resolve under Wikidata's split graph.
    let replacement = format!(
        "OPTIONAL {{\n    SELECT (true AS ?_in_main) WHERE {{\n      wd:{qid} ?_p_main ?_o_main .\n    }} LIMIT 1\n  }}\n  OPTIONAL {{ SERVICE <{WDQS_SCHOLARLY}> {{\n    SELECT (true AS ?_in_sch) WHERE {{\n      wd:{qid} ?_p_sch ?_o_sch .\n    }} LIMIT 1\n  }} }}\n  FILTER(BOUND(?_in_main) || BOUND(?_in_sch))"
    );
    Some(query.replacen(EXISTS_CLAUSE, &replacement, 1))
}

/// Routes `query` to `WDQS`: a DOI lookup to the scholarly endpoint, anything
/// else to the main one with reference metadata read from both graphs.
#[must_use]
pub fn wdqs_fallback(query: &str) -> (FallbackService, String) {
    if is_reference_lookup(query) {
        return (FallbackService::Scholarly, query.to_owned());
    }
    if let Some(rewritten) = rewrite_reference_by_qid_fallback(query) {
        return (FallbackService::Main, rewritten);
    }

    let mut rewritten = query.to_owned();
    if rewritten.contains(REF_METADATA_BLOCK) {
        let fed_ref_meta = format!(
            "\n  BIND(COALESCE(?r, wd:Q0) AS ?_ref_source)\n  {}\n",
            federated_reference_metadata("?_ref_source", "  ", &REFERENCE_PROPERTIES)
        );
        rewritten = rewritten.replace(REF_METADATA_BLOCK, &fed_ref_meta);
    }
    if rewritten.contains(DICT_REF_BLOCK_4) {
        let fed_dict_4 = federated_reference_metadata("?r", "    ", &REFERENCE_PROPERTIES);
        rewritten = rewritten.replace(DICT_REF_BLOCK_4, &fed_dict_4);
    }
    if rewritten.contains(DICT_REF_BLOCK_2) {
        let fed_dict_2 = federated_reference_metadata("?r", "  ", &REFERENCE_PROPERTIES);
        rewritten = rewritten.replace(DICT_REF_BLOCK_2, &fed_dict_2);
    }
    if rewritten.contains(YEAR_REBIND_TRIPLE) {
        let fed_year = federated_reference_metadata("?_year_ref", "", &[("P577", "ref_date")]);
        rewritten = rewritten.replace(YEAR_REBIND_TRIPLE, &fed_year);
    }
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
