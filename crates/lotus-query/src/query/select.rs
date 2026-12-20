// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Core 15-column SPARQL occurrence and exact-compound query builders.

use lotus_model::sanitize_qid;

use super::shared::{COMPOUND_PROPS_BLOCK, CORE_PREFIXES, MAIN_SELECT, REF_METADATA_BLOCK};
use super::taxon::{Nomenclature, taxon_closure_pattern};

const SEEDED_OCCURRENCE_CHAIN: &str = concat!(
    "?c p:P703 ?statement_id .",
    "?statement_id ps:P703 ?t ;",
    "wikibase:rank ?_stmt_rank ;",
    "prov:wasDerivedFrom ?ref_node .",
    "FILTER(?_stmt_rank != wikibase:DeprecatedRank) ",
    "?ref_node pr:P248 ?r .",
    "?t wdt:P225 ?taxon_name .",
);

/// Builds the 15-column `SELECT` query for all compounds with recorded taxon occurrences.
#[must_use]
pub fn all_compounds_query() -> String {
    format!(
        concat!(
            "{prefixes}\n{select}\nWHERE {{\n",
            "  {{\n",
            "    SELECT *\n",
            "    WHERE {{\n",
            "      {{\n",
            "        SELECT *\n",
            "        WHERE {{\n",
            "          {{\n",
            "            SELECT *\n",
            "            WHERE {{\n",
            "              ?c wdt:P235 ?compound_inchikey .\n",
            "              ?c p:P703 ?statement_id .\n",
            "              ?statement_id ps:P703 ?t ;\n",
            "                            wikibase:rank ?_stmt_rank .\n",
            "              FILTER(?_stmt_rank != wikibase:DeprecatedRank)\n",
            "              ?t wdt:P225 ?taxon_name .\n",
            "            }}\n",
            "          }}\n",
            "          ?statement_id prov:wasDerivedFrom ?ref_node .\n",
            "          ?ref_node pr:P248 ?r .\n",
            "        }}\n",
            "      }}\n",
            "      {props}\n",
            "    }}\n",
            "  }}\n",
            "  {ref_meta}\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        select = MAIN_SELECT,
        props = COMPOUND_PROPS_BLOCK,
        ref_meta = REF_METADATA_BLOCK,
    )
}

/// Builds the 15-column `SELECT` query for all compounds, keeping untaxonomised ones via
/// `OPTIONAL`.
#[must_use]
pub fn all_compounds_including_untaxonomised_query() -> String {
    format!(
        concat!(
            "{prefixes}\n{select}\nWHERE {{\n",
            "  {{\n",
            "    SELECT *\n",
            "    WHERE {{\n",
            "      ?c wdt:P235 ?compound_inchikey .\n",
            "      OPTIONAL {{\n",
            "        {{\n",
            "          SELECT *\n",
            "          WHERE {{\n",
            "            {{\n",
            "              SELECT *\n",
            "              WHERE {{\n",
            "                {{\n",
            "                  SELECT *\n",
            "                  WHERE {{\n",
            "                    ?c wdt:P235 ?compound_inchikey ;\n",
            "                       p:P703 ?statement_id .\n",
            "                    ?statement_id ps:P703 ?t ;\n",
            "                                  wikibase:rank ?_stmt_rank .\n",
            "                    FILTER(?_stmt_rank != wikibase:DeprecatedRank)\n",
            "                    ?t wdt:P225 ?taxon_name .\n",
            "                  }}\n",
            "                }}\n",
            "                ?statement_id prov:wasDerivedFrom ?ref_node .\n",
            "                ?ref_node pr:P248 ?r .\n",
            "              }}\n",
            "            }}\n",
            "            {ref_meta}\n",
            "          }}\n",
            "        }}\n",
            "      }}\n",
            "    }}\n",
            "  }}\n",
            "  {props}\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        select = MAIN_SELECT,
        ref_meta = REF_METADATA_BLOCK,
        props = COMPOUND_PROPS_BLOCK,
    )
}

/// Builds the 15-column `SELECT` query for compounds in `taxon_qid` and descendants with all
/// nomenclature on.
#[must_use]
pub fn compounds_by_taxon_query(taxon_qid: &str) -> String {
    compounds_by_taxon_query_with(taxon_qid, &Nomenclature::ALL_ON)
}

/// Builds the 15-column `SELECT` query for compounds in `taxon_qid` using the selected
/// `nomenclature`.
#[must_use]
pub fn compounds_by_taxon_query_with(taxon_qid: &str, nomenclature: &Nomenclature) -> String {
    if taxon_qid == "*" {
        return all_compounds_query();
    }
    let closure = taxon_closure_pattern(taxon_qid, *nomenclature);
    format!(
        concat!(
            "{prefixes}\n{select}\nWHERE {{\n",
            "  {{\n",
            "    SELECT *\n",
            "    WHERE {{\n",
            "      {{\n",
            "        SELECT *\n",
            "        WHERE {{\n",
            "          {{\n",
            "            SELECT DISTINCT ?t\n",
            "            WHERE {{\n",
            "          {closure}\n",
            "            }}\n",
            "          }}\n",
            "          ?t wdt:P225 ?taxon_name .\n",
            "          ?c wdt:P235 ?compound_inchikey ;\n",
            "             p:P703 ?statement_id .\n",
            "          ?statement_id ps:P703 ?t ;\n",
            "                        wikibase:rank ?_stmt_rank .\n",
            "          FILTER(?_stmt_rank != wikibase:DeprecatedRank)\n",
            "        }}\n",
            "      }}\n",
            "      ?statement_id prov:wasDerivedFrom ?ref_node .\n",
            "      ?ref_node pr:P248 ?r .\n",
            "      {props}\n",
            "    }}\n",
            "  }}\n",
            "  {ref_meta}\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        select = MAIN_SELECT,
        closure = closure,
        props = COMPOUND_PROPS_BLOCK,
        ref_meta = REF_METADATA_BLOCK,
    )
}

/// Builds the 15-column `SELECT` query for one exact compound QID, optionally scoped to a taxon.
#[must_use]
pub fn exact_compound_query(
    compound_qid: &str,
    taxon_qid: Option<(&str, &Nomenclature)>,
) -> String {
    exact_compounds_query(&[compound_qid.to_owned()], taxon_qid)
}

/// Builds the 15-column `SELECT` query for a set of exact compound QIDs, optionally scoped to a
/// taxon.
#[must_use]
pub fn exact_compounds_query(
    compound_qids: &[String],
    taxon_qid: Option<(&str, &Nomenclature)>,
) -> String {
    let mut seeds: Vec<String> = compound_qids
        .iter()
        .filter_map(|raw| sanitize_qid(raw))
        .map(|qid| format!("wd:{qid}"))
        .collect();
    if seeds.is_empty() {
        seeds.push("wd:Q0".to_owned());
    }
    let seeded = seeds.join(" ");

    let (core, outer_ref) = if let Some((tq, nom)) = taxon_qid {
        let taxon_block = if tq == "*" {
            String::new()
        } else {
            let closure = taxon_closure_pattern(tq, *nom);
            format!(
                concat!(
                    "\n          {{\n",
                    "            SELECT DISTINCT ?t\n",
                    "            WHERE {{\n",
                    "          {closure}\n",
                    "            }}\n",
                    "          }}",
                ),
                closure = closure,
            )
        };
        let core = format!(
            concat!(
                "VALUES ?c {{ {seeded} }}\n",
                "          ?c wdt:P235 ?compound_inchikey . {chain}{taxon_block}",
            ),
            seeded = seeded,
            chain = SEEDED_OCCURRENCE_CHAIN,
            taxon_block = taxon_block,
        );
        (core, REF_METADATA_BLOCK)
    } else {
        let core = format!(
            concat!(
                "VALUES ?c {{ {seeded} }}\n",
                "          ?c wdt:P235 ?compound_inchikey . OPTIONAL {{\n",
                "            {{ SELECT * WHERE {{\n",
                "              VALUES ?c {{ {seeded} }}\n",
                "              {chain}\n",
                "              {ref_meta}\n",
                "            }} }}\n",
                "          }}",
            ),
            seeded = seeded,
            chain = SEEDED_OCCURRENCE_CHAIN,
            ref_meta = REF_METADATA_BLOCK,
        );
        (core, "")
    };

    format!(
        concat!(
            "{prefixes}\n{select}\nWHERE {{\n",
            "  {{\n",
            "    SELECT *\n",
            "    WHERE {{\n",
            "      {{\n",
            "        SELECT *\n",
            "        WHERE {{\n",
            "          {core}\n",
            "        }}\n",
            "      }}\n",
            "      {outer_ref}\n",
            "      {props}\n",
            "    }}\n",
            "  }}\n",
            "}}",
        ),
        prefixes = CORE_PREFIXES,
        select = MAIN_SELECT,
        core = core,
        outer_ref = outer_ref,
        props = COMPOUND_PROPS_BLOCK,
    )
}
