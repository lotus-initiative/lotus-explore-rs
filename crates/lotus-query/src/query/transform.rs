// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! CONSTRUCT rewriting, WDQS scholarly federation, and split heuristics.

use lotus_model::WDQS_SCHOLARLY;

use super::shared::{REF_METADATA_BLOCK, fold_subscripts_sparql};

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
#[must_use]
pub fn is_reference_lookup(query: &str) -> bool {
    (query.contains("SELECT ?ref WHERE {") || query.contains("SELECT ?lookup ?ref WHERE {"))
        && query.contains("wdt:P356")
        && !query.contains("SERVICE")
        && !query.contains("OPTIONAL")
}

fn is_values_ref_dict(query: &str) -> bool {
    query.contains("VALUES ?r {")
        && !query.contains("VALUES ?c {")
        && !query.contains("p:P703")
        && !query.contains("SERVICE")
}

/// Routes `query` to `WDQS` (`Main` or `Scholarly`), wrapping reference `OPTIONAL`s in scholarly
/// federation.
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

    if is_reference_lookup(query) || is_values_ref_dict(query) {
        return (FallbackService::Scholarly, query.to_owned());
    }

    let fed_ref_meta = format!(
        concat!(
            "\n  BIND(COALESCE(?r, wd:Q0) AS ?_ref_source)\n",
            "  SERVICE <{scholarly}> {{\n",
            "    OPTIONAL {{ ?_ref_source wdt:P1476 ?ref_title. }}\n",
            "    OPTIONAL {{ ?_ref_source wdt:P356 ?ref_doi. }}\n",
            "    OPTIONAL {{ ?_ref_source wdt:P577 ?ref_date. }}\n",
            "  }}\n",
        ),
        scholarly = WDQS_SCHOLARLY,
    );
    let fed_dict_2 = format!(
        concat!(
            "SERVICE <{scholarly}> {{\n",
            "    OPTIONAL {{ ?r wdt:P1476 ?ref_title . }}\n",
            "    OPTIONAL {{ ?r wdt:P356 ?ref_doi . }}\n",
            "    OPTIONAL {{ ?r wdt:P577 ?ref_date . }}\n",
            "  }}",
        ),
        scholarly = WDQS_SCHOLARLY,
    );
    let fed_dict_4 = format!(
        concat!(
            "SERVICE <{scholarly}> {{\n",
            "      OPTIONAL {{ ?r wdt:P1476 ?ref_title . }}\n",
            "      OPTIONAL {{ ?r wdt:P356 ?ref_doi . }}\n",
            "      OPTIONAL {{ ?r wdt:P577 ?ref_date . }}\n",
            "    }}",
        ),
        scholarly = WDQS_SCHOLARLY,
    );
    let fed_year = format!("SERVICE <{WDQS_SCHOLARLY}> {{\n  {YEAR_REBIND_TRIPLE}\n}}");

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
