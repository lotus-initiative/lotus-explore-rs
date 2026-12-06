// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Pure SPARQL query inspection and limit-stripping helpers.

/// High-level taxonomic clades whose unnarrowed subtrees in LOTUS are large
/// enough that streaming all 15 denormalized columns in a single response is
/// orders of magnitude slower on `QLever` than normalized occurrence +
/// dictionary streams.
const BROAD_TAXON_QIDS: &[&str] = &[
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

/// Remove a trailing `LIMIT <digits>` (ASCII case-insensitive) clause from a SPARQL query.
///
/// Inner `LIMIT` clauses in subqueries or queries with trailing clauses after the
/// count (such as `OFFSET`) are left intact.
#[must_use]
pub fn strip_limit_clause(query: &str) -> String {
    let trimmed = query.trim_end();
    let bytes = trimmed.as_bytes();
    let mut best_pos = None;
    for (i, window) in bytes.windows(5).enumerate() {
        if !window.eq_ignore_ascii_case(b"limit") {
            continue;
        }
        let preceded_ok = i == 0
            || trimmed
                .get(..i)
                .and_then(|prefix| prefix.chars().next_back())
                .is_some_and(char::is_whitespace);
        if !preceded_ok {
            continue;
        }
        let Some(after) = trimmed.get(i + 5..).map(str::trim_start) else {
            continue;
        };
        let num = after.split_whitespace().next().unwrap_or("");
        if !num.is_empty()
            && num.bytes().all(|b| b.is_ascii_digit())
            && after
                .get(num.len()..)
                .is_some_and(|rest| rest.trim().is_empty())
        {
            best_pos = Some(i);
        }
    }
    best_pos
        .and_then(|pos| trimmed.get(..pos))
        .map_or_else(|| query.to_string(), |prefix| prefix.trim_end().to_string())
}

/// Whether `query` mentions `wd:{qid}` as a complete prefixed QID token (not a prefix of a longer QID).
#[must_use]
pub fn contains_taxon_qid(query: &str, qid: &str) -> bool {
    if qid.is_empty() {
        return false;
    }
    query.match_indices("wd:").any(|(pos, _)| {
        let valid_before = pos == 0
            || query
                .as_bytes()
                .get(pos - 1)
                .is_some_and(|b| !b.is_ascii_alphanumeric() && *b != b'_');
        valid_before
            && query
                .get(pos + 3..)
                .and_then(|rest| rest.strip_prefix(qid))
                .is_some_and(|after| {
                    after
                        .as_bytes()
                        .first()
                        .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_')
                })
    })
}

/// Whether `query` lacks any structure, compound, reference, formula, mass, or date narrowing clause.
#[must_use]
pub fn is_unnarrowed_query(query: &str) -> bool {
    !(query.contains("SERVICE idsm:wikidata")
        || query.contains("VALUES ?c {")
        || query.contains("VALUES ?r {")
        || query.contains("FILTER(BOUND(?compound_formula))")
        || query.contains("FILTER(?compound_mass")
        || query.contains("FILTER(BOUND(?ref_date)"))
}

/// True when `query` is an unconstrained whole-graph scan or an unnarrowed
/// broad-clade query that should use normalized occurrence + dictionary streams
/// rather than a single 15-column query.
#[must_use]
pub fn needs_split_occurrences(query: &str) -> bool {
    if !is_unnarrowed_query(query) {
        return false;
    }
    if !query.contains("wdt:P171*") {
        return true;
    }
    BROAD_TAXON_QIDS
        .iter()
        .any(|qid| contains_taxon_qid(query, qid))
}

#[cfg(test)]
#[path = "inspect/tests.rs"]
mod tests;
