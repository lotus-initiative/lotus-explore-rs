// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Full-graph SPARQL queries and pagination helpers for bulk exports.

use lotus_model::{WIKIDATA_ENTITY_BASE, WIKIDATA_ENTITY_BASE_HTTPS};

macro_rules! base_prefixes {
    () => {
        concat!(
            "PREFIX wdt: <http://www.wikidata.org/prop/direct/>\n",
            "PREFIX p: <http://www.wikidata.org/prop/>\n",
            "PREFIX ps: <http://www.wikidata.org/prop/statement/>\n",
            "PREFIX prov: <http://www.w3.org/ns/prov#>\n",
            "PREFIX pr: <http://www.wikidata.org/prop/reference/>\n",
            "PREFIX wd: <http://www.wikidata.org/entity/>\n",
            "PREFIX wikibase: <http://wikiba.se/ontology#>\n",
        )
    };
}

macro_rules! distinct_where {
    ($vars:expr, $($clause:expr),+ $(,)?) => {
        concat!(
            base_prefixes!(),
            "\nSELECT DISTINCT ",
            $vars,
            " WHERE {\n",
            $("  ", $clause, "\n",)+
            "}"
        )
    };
}

macro_rules! single_prop_query {
    ($subj:literal, $prop:literal, $col:literal) => {
        distinct_where!(
            concat!("?", $subj, " ?", $col),
            concat!("?", $subj, " wdt:", $prop, " ?", $col, " .")
        )
    };
}

macro_rules! occ_ref_query {
    ($vars:expr, $extra:expr) => {
        distinct_where!(
            $vars,
            "?compound wdt:P235 ?inchikey .",
            "?compound p:P703 ?statement .",
            "?statement ps:P703 ?taxon .",
            "?statement wikibase:rank ?_rank .",
            "FILTER(?_rank != wikibase:DeprecatedRank)",
            "?statement prov:wasDerivedFrom/pr:P248 ?reference .",
            $extra
        )
    };
}

macro_rules! archive_smiles_query {
    ($vars:expr, $ik_clause:expr, $order_by:expr) => {
        concat!(
            "\nPREFIX wdt: <http://www.wikidata.org/prop/direct/>\n",
            "PREFIX p: <http://www.wikidata.org/prop/>\n",
            "PREFIX ps: <http://www.wikidata.org/prop/statement/>\n",
            "PREFIX wikibase: <http://wikiba.se/ontology#>\n\n",
            "SELECT DISTINCT ",
            $vars,
            " WHERE {\n",
            $ik_clause,
            "  {\n    ?compound wdt:P233 ?smiles .\n    BIND(\"canonical\" AS ?smilesKind)\n  }\n",
            "  UNION\n",
            "  {\n    ?compound wdt:P2017 ?smiles .\n    BIND(\"isomeric\" AS ?smilesKind)\n  }\n",
            "}\nORDER BY ",
            $order_by,
            "\n",
        )
    };
}

/// Page size for paginated `QLever` archive queries.
pub const ARCHIVE_PAGE_SIZE: usize = 50_000;

/// Strips a Wikidata entity HTTP/HTTPS base IRI prefix, returning non-IRI strings unchanged.
#[must_use]
pub fn extract_qid(value: &str) -> &str {
    for prefix in [WIKIDATA_ENTITY_BASE, WIKIDATA_ENTITY_BASE_HTTPS] {
        if let Some(rest) = value.strip_prefix(prefix) {
            return rest;
        }
    }
    value
}

/// Appends `LIMIT` (`ARCHIVE_PAGE_SIZE`) and `OFFSET` clauses to `base_query`.
#[must_use]
pub fn archive_page(base_query: &str, offset: usize) -> String {
    format!("{base_query}\nLIMIT {ARCHIVE_PAGE_SIZE}\nOFFSET {offset}")
}

/// Core compound-`InChIKey`-taxon-reference occurrence query.
pub const COMPOUND_TAXON_REFERENCE_QUERY: &str = distinct_where!(
    "?compound ?compound_inchikey ?taxon ?reference",
    "?compound wdt:P235 ?compound_inchikey .",
    "?compound p:P703 ?statement .",
    "?statement ps:P703 ?taxon .",
    "?statement wikibase:rank ?_rank .",
    "FILTER(?_rank != wikibase:DeprecatedRank)",
    "?statement prov:wasDerivedFrom/pr:P248 ?reference .",
);

/// Taxon scientific names (`P225`).
pub const TAXON_NAME_QUERY: &str = single_prop_query!("taxon", "P225", "taxon_name");

/// Taxon NCBI taxonomy identifiers (`P685`).
pub const TAXON_NCBI_QUERY: &str = single_prop_query!("taxon", "P685", "taxon_ncbi");

/// Taxon parent edges (`P171`) under Biota (`Q2382443`).
pub const TAXON_PARENT_QUERY: &str = distinct_where!(
    "?taxon ?taxon_parent",
    "?taxon wdt:P171 ?taxon_parent .",
    "?taxon_parent wdt:P171* wd:Q2382443 .",
);

/// Consolidated `SMILES` and `PubChem` CID export query for occurring compounds.
///
/// Requires a non-deprecated `P703` statement qualified with
/// `prov:wasDerivedFrom/pr:P248`, matching [`COMPOUND_TAXON_REFERENCE_QUERY`] so
/// `frozen.manifest.json` compound counts match `frozen.csv`.
pub const EXPORT_COMPOUNDS_QUERY: &str = concat!(
    base_prefixes!(),
    "\nSELECT ?compound ?compound_smiles_can ?compound_smiles_iso ?compound_cid WHERE {\n",
    "  {\n    SELECT DISTINCT ?compound WHERE {\n",
    "      ?compound wdt:P235 ?inchikey ;\n                p:P703 ?statement .\n",
    "      ?statement ps:P703 ?taxon ;\n                 ",
    "prov:wasDerivedFrom/pr:P248 ?reference ;\n                 ",
    "wikibase:rank ?_rank .\n",
    "      FILTER(?_rank != wikibase:DeprecatedRank)\n    }\n  }\n",
    "  OPTIONAL { ?compound wdt:P233 ?compound_smiles_can . }\n",
    "  OPTIONAL { ?compound wdt:P2017 ?compound_smiles_iso . }\n",
    "  OPTIONAL { ?compound wdt:P662 ?compound_cid . }\n}",
);

/// Consolidated taxon metadata export query scoped to occurring taxa.
///
/// Requires a non-deprecated `P703` statement qualified with
/// `prov:wasDerivedFrom/pr:P248`, matching [`COMPOUND_TAXON_REFERENCE_QUERY`] so
/// `frozen.manifest.json` taxon counts match `frozen.csv`.
///
/// `?taxon_gbif` is `P846`, the numeric key `GBIF` gave a taxon before its 2026
/// change of identifiers (`gbif.org/species/<key>`). The identifier `GBIF` uses
/// since, `P14607` (`gbif.org/taxon/<id>`), is a different one and is not read.
pub const EXPORT_TAXA_QUERY: &str = concat!(
    base_prefixes!(),
    "\nPREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n",
    "SELECT ?taxon ?taxon_name ?taxon_ncbi ?taxon_ott ?taxon_gbif ",
    "?taxon_parent ?taxon_rank ?taxon_rank_label WHERE {\n",
    "  {\n    SELECT DISTINCT ?taxon WHERE {\n",
    "      ?compound wdt:P235 ?inchikey ;\n                p:P703 ?statement .\n",
    "      ?statement ps:P703 ?taxon ;\n                 ",
    "prov:wasDerivedFrom/pr:P248 ?reference ;\n                 ",
    "wikibase:rank ?_rank .\n",
    "      FILTER(?_rank != wikibase:DeprecatedRank)\n    }\n  }\n",
    "  OPTIONAL { ?taxon wdt:P225 ?taxon_name . }\n",
    "  OPTIONAL { ?taxon wdt:P685 ?taxon_ncbi . }\n",
    "  OPTIONAL { ?taxon wdt:P9157 ?taxon_ott . }\n",
    "  OPTIONAL { ?taxon wdt:P846 ?taxon_gbif . }\n",
    "  OPTIONAL { ?taxon wdt:P171 ?taxon_parent . }\n",
    "  OPTIONAL { ?taxon wdt:P105 ?taxon_rank . }\n",
    "  BIND(COALESCE(?taxon_rank, wd:Q0) AS ?_taxon_rank)\n",
    "  OPTIONAL { ?_taxon_rank rdfs:label ?taxon_rank_label . ",
    "FILTER(LANG(?taxon_rank_label) = \"en\") }\n}",
);

/// Consolidated reference bibliographic metadata export query scoped to occurrence references.
pub const EXPORT_REFERENCES_QUERY: &str = concat!(
    base_prefixes!(),
    "\nSELECT ?reference ?doi ?pmid ?pmcid ?title ?date ?journal ?journal_label WHERE {\n",
    "  {\n    SELECT DISTINCT ?reference WHERE {\n",
    "      {\n        SELECT ?statement WHERE {\n",
    "          ?compound wdt:P235 ?inchikey ;\n                    p:P703 ?statement .\n",
    "          ?statement wikibase:rank ?_rank .\n",
    "          FILTER(?_rank != wikibase:DeprecatedRank)\n        }\n      }\n",
    "      ?statement ps:P703 ?taxon ;\n                 ",
    "prov:wasDerivedFrom/pr:P248 ?reference .\n    }\n  }\n",
    "  OPTIONAL { ?reference wdt:P356 ?doi . }\n",
    "  OPTIONAL { ?reference wdt:P698 ?pmid . }\n",
    "  OPTIONAL { ?reference wdt:P932 ?pmcid . }\n",
    "  OPTIONAL { ?reference wdt:P1476 ?title . }\n",
    "  OPTIONAL { ?reference wdt:P577 ?date . }\n",
    "  OPTIONAL { ?reference wdt:P1433 ?journal . }\n",
    "  BIND(COALESCE(?journal, wd:Q0) AS ?_journal)\n",
    "  OPTIONAL { ?_journal wdt:P1476 ?journal_label . }\n}",
);

/// Compound-`InChIKey`-taxon leaf occurrences for `PubChem` tree export: the
/// referenced occurrences of [`COMPOUND_TAXON_REFERENCE_QUERY`], without the
/// reference.
pub const COMPOUND_INCHIKEY_TAXON_QUERY: &str = distinct_where!(
    "?compound ?compound_inchikey ?taxon",
    "?compound wdt:P235 ?compound_inchikey .",
    "?compound p:P703 ?statement .",
    "?statement ps:P703 ?taxon .",
    "?statement wikibase:rank ?_rank .",
    "FILTER(?_rank != wikibase:DeprecatedRank)",
    "?statement prov:wasDerivedFrom/pr:P248 ?reference .",
);

/// Compound subclass edges (`P279`) under chemical compound (`Q11173`).
pub const COMPOUND_PARENT_QUERY: &str = distinct_where!(
    "?compound ?compound_parent",
    "?compound wdt:P279 ?compound_parent .",
    "?compound_parent wdt:P279* wd:Q11173 .",
);

/// Canonical `SMILES` (`P233`) for all compounds.
pub const COMPOUND_SMILES_CAN_ALL_QUERY: &str =
    single_prop_query!("compound", "P233", "compound_smiles_can");

/// Isomeric `SMILES` (`P2017`) for all compounds.
pub const COMPOUND_SMILES_ISO_ALL_QUERY: &str =
    single_prop_query!("compound", "P2017", "compound_smiles_iso");

/// `SMARTS` patterns (`P8533`) for all compounds.
pub const COMPOUND_SMARTS_QUERY: &str = single_prop_query!("compound", "P8533", "compound_smarts");

/// `CXSMILES` strings (`P10718`) for all compounds.
pub const COMPOUND_CXSMILES_QUERY: &str =
    single_prop_query!("compound", "P10718", "compound_cxsmiles");

/// English and multilingual compound labels (`rdfs:label`) under `Q11173`.
pub const COMPOUND_LABEL_QUERY: &str = concat!(
    "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n",
    base_prefixes!(),
    "\nSELECT DISTINCT ?compound ?compound_label ?lang WHERE {\n",
    "  ?compound wdt:P279* wd:Q11173 .\n",
    "  ?compound rdfs:label ?compound_label .\n",
    "  BIND(LANG(?compound_label) AS ?lang)\n",
    "  FILTER (?lang IN (\"en\", \"mul\"))\n}",
);

/// Reference DOIs (`P356`) paired with occurring compounds and taxa.
pub const REFERENCE_DOI_COMPOUND_TAXON_QUERY: &str = occ_ref_query!(
    "?compound ?taxon ?reference ?doi",
    "?reference wdt:P356 ?doi ."
);

/// Reference PMIDs (`P698`) paired with occurring compounds and taxa.
pub const REFERENCE_PMID_COMPOUND_TAXON_QUERY: &str = occ_ref_query!(
    "?compound ?taxon ?reference ?pmid",
    "?reference wdt:P698 ?pmid ."
);

/// Paginated `SMILES` archive query for occurring compounds with an `InChIKey`.
pub const ARCHIVE_SMILES_QUERY: &str = archive_smiles_query!(
    "?compound ?inchiKey ?smiles ?smilesKind",
    concat!(
        "  ?compound p:P703 ?statement ;\n            wdt:P235 ?inchiKey .\n",
        "  ?statement ps:P703 ?taxon ;\n             wikibase:rank ?_rank .\n",
        "  FILTER(?_rank != wikibase:DeprecatedRank)\n",
    ),
    "?compound ?smilesKind ?smiles ?inchiKey"
);

/// Paginated `SMILES` archive query for occurring compounds lacking an `InChIKey`.
pub const ARCHIVE_SMILES_WITHOUT_INCHIKEY_QUERY: &str = archive_smiles_query!(
    "?compound ?smiles ?smilesKind",
    concat!(
        "  ?compound p:P703 ?statement .\n",
        "  ?statement ps:P703 ?taxon ;\n             wikibase:rank ?_rank .\n",
        "  FILTER(?_rank != wikibase:DeprecatedRank)\n",
        "  FILTER NOT EXISTS { ?compound wdt:P235 ?inchiKey }\n",
    ),
    "?compound ?smilesKind ?smiles"
);
