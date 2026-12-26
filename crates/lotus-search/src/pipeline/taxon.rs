// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Taxon name resolution and homonym disambiguation over SPARQL.

use lotus_model::{TaxonMatch, TaxonNameSource, is_qid, qid_number, standardize_taxon_name};
use lotus_query::{
    has_data_row, parse_taxon_csv, taxon_common_name_lookup_query, taxon_has_compounds_query,
    taxon_lookup_query,
};

use crate::transport::{FetchError, Http, ResponseFormat, execute_with_fallback};

use super::model::{TaxonNote, TaxonResolution};

const MAX_AMBIGUOUS_CANDIDATES: usize = 4;

/// Resolves a taxon name, QID, or wildcard (`""` / `"*"`) with homonym disambiguation.
///
/// # Errors
/// Returns [`FetchError`] on transport errors or [`FetchError::Parse`] if no taxon matches.
pub async fn resolve_taxon<H: Http>(http: &H, input: &str) -> Result<TaxonResolution, FetchError> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed == "*" {
        return Ok(TaxonResolution {
            qid: None,
            looked_up: trimmed.to_owned(),
            notes: Vec::new(),
        });
    }
    if is_qid(trimmed) {
        return Ok(TaxonResolution {
            qid: Some(trimmed.to_ascii_uppercase()),
            looked_up: trimmed.to_owned(),
            notes: Vec::new(),
        });
    }

    let looked_up = standardize_taxon_name(trimmed);
    let mut candidates = fetch_taxon_candidates(http, &taxon_lookup_query(&looked_up)).await?;
    if candidates.is_empty() {
        candidates =
            fetch_taxon_candidates(http, &taxon_common_name_lookup_query(&looked_up)).await?;
    }
    candidates.sort_by_key(|cand| qid_number(&cand.qid));
    let candidates = deduplicate_candidates(candidates, &looked_up);

    let Some(mut chosen) = select_taxon_qid(&looked_up, &candidates) else {
        return Err(FetchError::Parse(format!("no taxon matched {trimmed:?}")));
    };

    let exact_matches = candidates
        .iter()
        .filter(|cand| cand.name.eq_ignore_ascii_case(&looked_up))
        .count();
    if exact_matches > 1 {
        for cand in candidates
            .iter()
            .filter(|cand| cand.name.eq_ignore_ascii_case(&looked_up))
        {
            let probe = taxon_has_compounds_query(&cand.qid);
            if let Ok(answer) = execute_with_fallback(http, &probe, ResponseFormat::Csv).await
                && answer.text().is_ok_and(|csv| has_data_row(csv.as_bytes()))
            {
                chosen.clone_from(&cand.qid);
                break;
            }
        }
    }

    let mut notes = Vec::new();
    if looked_up != trimmed {
        notes.push(TaxonNote::Standardized {
            original: trimmed.to_owned(),
            looked_up: looked_up.clone(),
        });
    }
    if let Some(chosen_cand) = candidates.iter().find(|cand| cand.qid == chosen)
        && chosen_cand.source == TaxonNameSource::Common
    {
        notes.push(TaxonNote::CommonName {
            name: chosen_cand.name.clone(),
            qid: chosen.clone(),
        });
    }
    if candidates.len() > 1 {
        let ordered = candidates
            .iter()
            .filter(|cand| cand.qid == chosen)
            .chain(candidates.iter().filter(|cand| cand.qid != chosen))
            .take(MAX_AMBIGUOUS_CANDIDATES)
            .map(|cand| format!("{} ({})", cand.name, cand.qid))
            .collect();
        notes.push(TaxonNote::Ambiguous {
            candidates: ordered,
        });
    }

    Ok(TaxonResolution {
        qid: Some(chosen),
        looked_up,
        notes,
    })
}

async fn fetch_taxon_candidates<H: Http>(
    http: &H,
    query: &str,
) -> Result<Vec<TaxonMatch>, FetchError> {
    let csv = execute_with_fallback(http, query, ResponseFormat::Csv)
        .await?
        .text()?;
    parse_taxon_csv(csv.as_bytes())
        .map_err(|err| super::fold::map_parse_err(&err, csv.len() as u64))
}

fn deduplicate_candidates(candidates: Vec<TaxonMatch>, wanted: &str) -> Vec<TaxonMatch> {
    let mut deduped: Vec<TaxonMatch> = Vec::with_capacity(candidates.len());
    for cand in candidates {
        if let Some(existing) = deduped.iter_mut().find(|seen| seen.qid == cand.qid) {
            if !existing.name.eq_ignore_ascii_case(wanted) && cand.name.eq_ignore_ascii_case(wanted)
            {
                *existing = cand;
            }
        } else {
            deduped.push(cand);
        }
    }
    deduped
}

fn select_taxon_qid(wanted: &str, candidates: &[TaxonMatch]) -> Option<String> {
    candidates
        .iter()
        .find(|cand| cand.name.eq_ignore_ascii_case(wanted))
        .or_else(|| candidates.first())
        .map(|cand| cand.qid.clone())
}

#[cfg(test)]
#[path = "taxon/tests.rs"]
mod tests;
