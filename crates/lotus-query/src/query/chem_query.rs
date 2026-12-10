// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Federated structure search queries and criteria-to-query planning.

use lotus_model::{
    DEFAULT_STRUCTURE_THRESHOLD, SearchCriteria, SmilesSearchType, is_valid_structure_threshold,
};

use super::select::{
    all_compounds_including_untaxonomised_query, all_compounds_query,
    compounds_by_taxon_query_with, exact_compounds_query,
};
use super::shared::{
    COMPOUND_PROPS_BLOCK, MAIN_SELECT, REF_METADATA_BLOCK, STRUCTURE_PREFIXES,
    escape_structure_literal,
};
use super::taxon::{Nomenclature, taxon_closure_pattern};

fn sachem_service_clause(
    structure: &str,
    search: SmilesSearchType,
    threshold: f64,
    score_var: &str,
) -> String {
    let literal = escape_structure_literal(structure);
    let multiline = literal.starts_with("'''");
    match search {
        SmilesSearchType::Exact => format!(
            concat!(
                "SERVICE idsm:wikidata {{\n",
                "    ?c sachem:similarCompoundSearch [\n",
                "      sachem:query {literal};\n",
                "      sachem:cutoff \"1\"^^xsd:double\n",
                "    ].\n",
                "  }}",
            ),
            literal = literal,
        ),
        SmilesSearchType::Substructure if multiline => format!(
            concat!(
                "SERVICE idsm:wikidata {{\n",
                "    [ sachem:compound ?c; sachem:score {score_var} ]\n",
                "      sachem:scoredSubstructureSearch [\n",
                "        sachem:query {literal};\n",
                "        sachem:searchMode sachem:substructureSearch;\n",
                "        sachem:chargeMode sachem:defaultChargeAsAny;\n",
                "        sachem:isotopeMode sachem:ignoreIsotopes;\n",
                "        sachem:aromaticityMode sachem:aromaticityDetectIfMissing;\n",
                "        sachem:stereoMode sachem:ignoreStereo;\n",
                "        sachem:tautomerMode sachem:ignoreTautomers;\n",
                "        sachem:radicalMode sachem:ignoreSpinMultiplicity;\n",
                "        sachem:topn \"-1\"^^xsd:integer;\n",
                "        sachem:internalMatchingLimit \"1000000\"^^xsd:integer\n",
                "      ].\n",
                "  }}",
            ),
            score_var = score_var,
            literal = literal,
        ),
        SmilesSearchType::Substructure => format!(
            concat!(
                "SERVICE idsm:wikidata {{\n",
                "    ?c sachem:substructureSearch [\n",
                "      sachem:query {literal}\n",
                "    ].\n",
                "  }}",
            ),
            literal = literal,
        ),
        SmilesSearchType::Similarity => {
            let cutoff = if is_valid_structure_threshold(threshold) {
                threshold
            } else {
                DEFAULT_STRUCTURE_THRESHOLD
            };
            format!(
                concat!(
                    "SERVICE idsm:wikidata {{\n",
                    "    ?c sachem:similarCompoundSearch [\n",
                    "      sachem:query {literal};\n",
                    "      sachem:cutoff \"{cutoff}\"^^xsd:double\n",
                    "    ].\n",
                    "  }}",
                ),
                literal = literal,
                cutoff = cutoff,
            )
        }
    }
}

/// Builds a federated IDSM/Sachem chemical structure search query with all nomenclature enabled.
#[must_use]
pub fn structure_search_query(
    structure: &str,
    search: SmilesSearchType,
    threshold: f64,
    taxon_qid: Option<&str>,
) -> String {
    structure_search_query_with(
        structure,
        search,
        threshold,
        taxon_qid,
        &Nomenclature::ALL_ON,
    )
}

/// Builds a federated IDSM/Sachem chemical structure search query using `nomenclature`.
#[must_use]
pub fn structure_search_query_with(
    structure: &str,
    search: SmilesSearchType,
    threshold: f64,
    taxon_qid: Option<&str>,
    nomenclature: &Nomenclature,
) -> String {
    let outer_svc = sachem_service_clause(structure, search, threshold, "?_sachem_score");
    let occ_svc = sachem_service_clause(structure, search, threshold, "?_sachem_score_occ");

    let body = taxon_qid.map_or_else(
        || {
            format!(
                concat!(
                    "\n  {outer_svc}\n\n",
                    "  ?c wdt:P235 ?compound_inchikey .\n\n",
                    "  OPTIONAL {{\n",
                    "    ?c p:P703 ?statement_id .\n",
                    "    {occ_svc}\n",
                    "    ?statement_id ps:P703 ?t ;\n",
                    "                  wikibase:rank ?_stmt_rank ;\n",
                    "                  prov:wasDerivedFrom ?ref_node .\n",
                    "    FILTER(?_stmt_rank != wikibase:DeprecatedRank)\n",
                    "    ?ref_node pr:P248 ?r .\n",
                    "    ?t wdt:P225 ?taxon_name .\n",
                    "  }}\n\n",
                    "  {ref_meta}\n",
                    "  {props}\n",
                ),
                outer_svc = outer_svc,
                occ_svc = occ_svc,
                ref_meta = REF_METADATA_BLOCK,
                props = COMPOUND_PROPS_BLOCK,
            )
        },
        |qid| {
            let taxon_sub = if qid == "*" {
                String::new()
            } else {
                let closure = taxon_closure_pattern(qid, *nomenclature);
                format!(
                    concat!(
                        "\n  {{\n",
                        "    SELECT DISTINCT ?t\n",
                        "    WHERE {{\n",
                        "      {closure}\n",
                        "    }}\n",
                        "  }}",
                    ),
                    closure = closure,
                )
            };
            format!(
                concat!(
                    "\n  {{\n",
                    "    SELECT DISTINCT ?c\n",
                    "    WHERE {{\n",
                    "      {outer_svc}\n",
                    "    }}\n",
                    "  }}\n\n",
                    "  ?c wdt:P235 ?compound_inchikey .\n",
                    "  ?c p:P703 ?statement_id .\n",
                    "  ?statement_id ps:P703 ?t ;\n",
                    "                wikibase:rank ?_stmt_rank ;\n",
                    "                prov:wasDerivedFrom ?ref_node .\n",
                    "  FILTER(?_stmt_rank != wikibase:DeprecatedRank)\n",
                    "  ?ref_node pr:P248 ?r .\n",
                    "  ?t wdt:P225 ?taxon_name .{taxon_sub}\n\n",
                    "  {ref_meta}\n",
                    "  {props}\n",
                ),
                outer_svc = outer_svc,
                taxon_sub = taxon_sub,
                ref_meta = REF_METADATA_BLOCK,
                props = COMPOUND_PROPS_BLOCK,
            )
        },
    );

    format!("{STRUCTURE_PREFIXES}\n{MAIN_SELECT}\nWHERE {{\n{body}\n}}")
}

fn effective_taxon<'a>(criteria: &SearchCriteria, taxon_qid: Option<&'a str>) -> Option<&'a str> {
    taxon_qid.or_else(|| {
        (criteria.taxon.trim() == "*" || !criteria.reference.trim().is_empty()).then_some("*")
    })
}

/// Selects the base 15-column `SELECT` query for `criteria`, normalized `structure`, and resolved
/// `taxon_qid`.
#[must_use]
pub fn base_query_for_criteria(
    criteria: &SearchCriteria,
    structure: &str,
    taxon_qid: Option<&str>,
) -> String {
    let nom = Nomenclature::from(criteria);
    if !structure.is_empty() {
        return structure_search_query_with(
            structure,
            criteria.structure_search,
            criteria.structure_threshold,
            effective_taxon(criteria, taxon_qid),
            &nom,
        );
    }
    match taxon_qid {
        Some(qid) => compounds_by_taxon_query_with(qid, &nom),
        None if criteria.taxon.trim() == "*" || !criteria.reference.trim().is_empty() => {
            all_compounds_query()
        }
        None => all_compounds_including_untaxonomised_query(),
    }
}

/// Selects the base `SELECT` query, preferring `exact_compounds_query` when `Exact` search
/// resolved QIDs.
#[must_use]
pub fn plan_base_query(
    criteria: &SearchCriteria,
    structure: &str,
    exact_compounds: &[String],
    taxon_qid: Option<&str>,
) -> String {
    if criteria.structure_search == SmilesSearchType::Exact && !exact_compounds.is_empty() {
        let nom = Nomenclature::from(criteria);
        let taxon = effective_taxon(criteria, taxon_qid).map(|t| (t, &nom));
        return exact_compounds_query(exact_compounds, taxon);
    }
    base_query_for_criteria(criteria, structure, taxon_qid)
}
