// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Structure, compound, and reference input resolution over SPARQL.

use std::collections::HashSet;

use lotus_model::{
    SearchCriteria, SmilesSearchType, could_be_a_compound_name, is_qid, looks_like_inchikey,
    looks_like_inchikey_skeleton, names_a_compound, normalize_structure, qid_number,
};
use lotus_query::{
    CompoundMatch, STRUCTURE_LOOKUP_LIMIT, compound_alias_query, compound_by_qid_query,
    compound_inchikey_query, compound_inchikey_skeleton_query, compound_label_query,
    parse_compound_lookup_csv, parse_reference_lookup_csv, reference_by_doi_query,
    structure_compound_lookup_query,
};

use crate::transport::{FetchError, Http, ResponseFormat, execute_with_fallback};

use super::fold::map_parse_err;
use super::model::{InputNote, ResolvedInputs, StructureResolution};

/// Reports whether [`resolve_inputs`] must issue at least one upstream query for `criteria`.
#[must_use]
pub fn inputs_require_lookup(criteria: &SearchCriteria) -> bool {
    let normalized = normalize_structure(&criteria.structure);
    let structure = normalized.trim();
    let structure_lookup = !structure.is_empty()
        && if criteria.structure_search == SmilesSearchType::Exact {
            !is_qid(structure)
        } else {
            names_a_compound(structure)
        };
    let reference = criteria.reference.trim();
    let reference_lookup = !reference.is_empty() && !is_qid(reference);
    structure_lookup || reference_lookup
}

/// Resolves a reference QID or DOI to the Wikidata reference QIDs that carry it,
/// lowest first.
///
/// # Errors
/// Returns [`FetchError`] on transport failure or [`FetchError::Parse`] if no reference matches.
pub async fn resolve_reference<H: Http>(http: &H, input: &str) -> Result<Vec<String>, FetchError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if is_qid(trimmed) {
        return Ok(vec![trimmed.to_ascii_uppercase()]);
    }

    let csv = execute_with_fallback(http, &reference_by_doi_query(trimmed), ResponseFormat::Csv)
        .await?
        .text()?;
    let matches = parse_reference_lookup_csv(csv.as_bytes())
        .map_err(|err| map_parse_err(&err, csv.len() as u64))?;

    let mut qids: Vec<String> = matches.into_iter().map(|entry| entry.qid).collect();
    qids.sort_by_key(|qid| qid_number(qid));
    qids.dedup();
    if qids.is_empty() {
        return Err(FetchError::Parse(format!(
            "no reference matched {trimmed:?}"
        )));
    }
    Ok(qids)
}

/// Resolves a chemical structure, QID, `InChIKey`, or compound name into Wikidata compound QIDs.
///
/// # Errors
/// Returns [`FetchError`] if an upstream lookup query fails or returns unparsable CSV.
pub async fn resolve_structure<H: Http>(
    http: &H,
    input: &str,
) -> Result<StructureResolution, FetchError> {
    let (resolution, _) = resolve_structure_inner(http, input).await?;
    Ok(resolution)
}

async fn resolve_structure_inner<H: Http>(
    http: &H,
    input: &str,
) -> Result<(StructureResolution, Option<String>), FetchError> {
    let normalized = normalize_structure(input);
    let trimmed = normalized.trim();
    let mut compounds = Vec::new();
    let mut canonical = None;
    let mut capped = false;

    if is_qid(trimmed) {
        compounds.push(trimmed.to_ascii_uppercase());
    } else if looks_like_inchikey(trimmed) {
        let rows = query_compound_matches(http, &compound_inchikey_query(trimmed)).await?;
        canonical = first_canonical_smiles(&rows);
        extend_distinct_qids(&mut compounds, rows);
    } else if looks_like_inchikey_skeleton(trimmed) {
        let rows = query_compound_matches(http, &compound_inchikey_skeleton_query(trimmed)).await?;
        canonical = first_canonical_smiles(&rows);
        extend_distinct_qids(&mut compounds, rows);
    } else if could_be_a_compound_name(trimmed) {
        let by_label = query_compound_matches(http, &compound_label_query(trimmed)).await?;
        canonical = first_canonical_smiles(&by_label);
        extend_distinct_qids(&mut compounds, by_label);
        if compounds.is_empty() {
            let by_alias = query_compound_matches(http, &compound_alias_query(trimmed)).await?;
            canonical = first_canonical_smiles(&by_alias);
            extend_distinct_qids(&mut compounds, by_alias);
        }
    } else {
        let by_structure =
            query_compound_matches(http, &structure_compound_lookup_query(&normalized)).await?;
        extend_distinct_qids(&mut compounds, by_structure);
        capped = compounds.len() > STRUCTURE_LOOKUP_LIMIT;
        compounds.truncate(STRUCTURE_LOOKUP_LIMIT);
    }

    Ok((
        StructureResolution {
            compounds,
            capped,
            smiles: canonical.clone().unwrap_or_else(|| normalized.clone()),
            looked_up: normalized,
        },
        canonical,
    ))
}

/// Resolves structure and reference criteria fields into identifiers ready for query planning.
///
/// # Errors
/// Returns [`FetchError`] on transport errors or when a compound name, `InChIKey`, QID, or DOI
/// cannot be resolved.
pub async fn resolve_inputs<H: Http>(
    http: &H,
    criteria: &SearchCriteria,
) -> Result<ResolvedInputs, FetchError> {
    let mut resolved = ResolvedInputs::default();
    let normalized = normalize_structure(&criteria.structure);
    let trimmed = normalized.trim();
    let is_exact = criteria.structure_search == SmilesSearchType::Exact;

    if !trimmed.is_empty() && (is_exact || names_a_compound(trimmed)) {
        let (found, canonical) = resolve_structure_inner(http, &normalized).await?;
        if found.compounds.is_empty()
            && (looks_like_inchikey(trimmed)
                || looks_like_inchikey_skeleton(trimmed)
                || could_be_a_compound_name(trimmed))
        {
            return Err(FetchError::Parse(format!(
                "no compound in Wikidata for '{}'",
                found.looked_up
            )));
        }

        if !is_exact {
            if is_qid(trimmed) {
                let qid = trimmed.to_ascii_uppercase();
                let rows = query_compound_matches(http, &compound_by_qid_query(&qid)).await?;
                let Some(smiles) = first_canonical_smiles(&rows) else {
                    return Err(FetchError::Parse(format!(
                        "no compound structure in Wikidata for '{qid}'"
                    )));
                };
                resolved.smiles = Some(smiles);
            } else {
                let Some(smiles) = canonical else {
                    return Err(FetchError::Parse(format!(
                        "no compound structure in Wikidata for '{}'",
                        found.looked_up
                    )));
                };
                resolved.smiles = Some(smiles);
            }
        } else if found.smiles != trimmed {
            resolved.smiles = Some(found.smiles);
        }
        resolved.compounds = found.compounds;
        if found.capped {
            resolved.notes.push(InputNote::StructureCapped {
                limit: STRUCTURE_LOOKUP_LIMIT,
            });
        }
    }

    let references = resolve_reference(http, &criteria.reference).await?;
    resolved.reference_qid = references.first().cloned();
    if references.len() > 1 {
        resolved.notes.push(InputNote::AmbiguousReference {
            candidates: references,
        });
    }
    Ok(resolved)
}

async fn query_compound_matches<H: Http>(
    http: &H,
    query: &str,
) -> Result<Vec<CompoundMatch>, FetchError> {
    let csv = execute_with_fallback(http, query, ResponseFormat::Csv)
        .await?
        .text()?;
    let mut matches = parse_compound_lookup_csv(csv.as_bytes())
        .map_err(|err| map_parse_err(&err, csv.len() as u64))?;
    matches.sort_by(|a, b| {
        lotus_model::qid_number(&a.qid)
            .cmp(&lotus_model::qid_number(&b.qid))
            .then_with(|| {
                a.canonical_smiles
                    .is_empty()
                    .cmp(&b.canonical_smiles.is_empty())
            })
            .then_with(|| a.canonical_smiles.cmp(&b.canonical_smiles))
    });
    Ok(matches)
}

fn first_canonical_smiles(matches: &[CompoundMatch]) -> Option<String> {
    matches
        .iter()
        .find_map(|item| (!item.canonical_smiles.is_empty()).then(|| item.canonical_smiles.clone()))
}

fn extend_distinct_qids(out: &mut Vec<String>, matches: Vec<CompoundMatch>) {
    let mut seen: HashSet<String> = out.iter().cloned().collect();
    for item in matches {
        if seen.insert(item.qid.clone()) {
            out.push(item.qid);
        }
    }
}
