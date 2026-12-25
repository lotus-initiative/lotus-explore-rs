// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Ask live Wikidata, not a query index, before anything is created.
//!
//! The SPARQL lookups read an index that trails Wikidata. An item created by
//! the previous batch can be absent from it, so a second pass would create it
//! again. Wikidata's own search answers from the live wiki within minutes, so
//! every `CREATE` this crate would emit is checked there first.
//!
//! The query is `haswbstatement:` through the Action API's `list=search`
//! (`WikibaseCirrusSearch`). Response shape and quoting for `P235`, `P225`
//! (with spaces), and `P356` (including lowercase and parenthesized DOIs) were
//! verified against the live Wikidata Action API on 2026-12-20.

use lotus_search::{Http, HttpResponse as _};

use crate::{CurationInputRow, CurationResultRow, CurationStatus, is_binomial, property};

use super::lookup::WikidataLookup;

/// Wikidata's Action API.
pub const WIKIDATA_ACTION_API: &str = "https://www.wikidata.org/w/api.php";

/// What live Wikidata said about one statement value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveAnswer {
    /// These items carry the statement.
    Present(Vec<String>),
    /// No item carries it.
    Absent,
    /// The question could not be answered, with the reason.
    Unknown(String),
}

/// The search URL that finds items with `property` = `value`.
///
/// Escapes double quotes and backslashes and quotes values containing
/// whitespace or `|` so `CirrusSearch` does not split on `OR` or break out of
/// the quoted term.
#[must_use]
pub fn statement_search_url(property: &str, value: &str) -> String {
    let value = value.trim();
    let needs_quotes = value
        .chars()
        .any(|ch| ch.is_whitespace() || matches!(ch, '|' | '"' | '\\'));
    let term = if needs_quotes {
        let escaped = value.replace(['"', '\\'], "");
        format!("haswbstatement:\"{property}={escaped}\"")
    } else {
        format!("haswbstatement:{property}={value}")
    };
    format!(
        "{WIKIDATA_ACTION_API}?action=query&list=search&srsearch={}&srnamespace=0&srlimit=5&srprop=&maxlag=5&origin=*&format=json&formatversion=2",
        lotus_model::percent_encode(&term)
    )
}

/// Read the item titles out of a `list=search` answer.
///
/// # Errors
/// Returns the reason when the body is not a search answer, including the API's
/// own `error` object (rate limit, `maxlag`).
pub fn items_in_search_answer(body: &str) -> Result<Vec<String>, String> {
    let json: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("not JSON: {e}"))?;
    if let Some(error) = json.get("error") {
        let code = error
            .get("code")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("error");
        return Err(format!("Wikidata answered {code}"));
    }
    let hits = json
        .get("query")
        .and_then(|q| q.get("search"))
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "the answer has no query.search list".to_string())?;
    Ok(hits
        .iter()
        .filter_map(|hit| hit.get("title").and_then(serde_json::Value::as_str))
        .filter(|title| lotus_model::is_qid(title))
        .map(str::to_owned)
        .collect())
}

/// Ask live Wikidata which items carry `property` = `value`.
pub async fn live_items<H: Http>(http: &H, property: &str, value: &str) -> LiveAnswer {
    let url = statement_search_url(property, value);
    let response = match http.get(&url, "application/json").await {
        Ok(response) => response,
        Err(e) => return LiveAnswer::Unknown(e.to_string()),
    };
    let status = response.status();
    if status != 200 {
        return LiveAnswer::Unknown(format!("Wikidata answered HTTP {status}"));
    }
    match response.text().await {
        Ok(body) => match items_in_search_answer(&body) {
            Ok(items) if items.is_empty() => LiveAnswer::Absent,
            Ok(items) => LiveAnswer::Present(items),
            Err(reason) => LiveAnswer::Unknown(reason),
        },
        Err(e) => LiveAnswer::Unknown(e.to_string()),
    }
}

/// What the live check concluded for one row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LiveCheck {
    /// The compound exists live but not yet in the query index.
    pub unindexed_compound: Option<String>,
    /// Sentences for the curator: what could not be checked, what was found.
    pub notes: Vec<String>,
}

/// Check live Wikidata for everything the lookup did not find.
///
/// A taxon or a reference found live is written into `lookup`, so the row
/// links to it instead of creating it. A compound found live is returned in
/// [`LiveCheck::unindexed_compound`]: what it lacks cannot be read until the
/// index has it, so [`LiveCheck::apply`] holds the row back.
pub async fn check_live<H: Http>(
    http: &H,
    row: &CurationInputRow,
    converted: &crate::ConvertedStructure,
    lookup: &mut WikidataLookup,
) -> LiveCheck {
    let mut out = LiveCheck::default();
    let mut resolved_unindexed_target = false;
    if lookup.compound.is_none()
        && let Some(key) = converted
            .inchikey
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
    {
        let answer = live_items(http, property::INCHIKEY, key).await;
        out.unindexed_compound = out.record(answer, "InChIKey");
    }
    if lookup.taxon_qid.is_none()
        && let Some(taxon) = row
            .taxon
            .as_deref()
            .map(str::trim)
            .filter(|t| is_binomial(t))
    {
        let canonical = crate::extract_canonical_taxon_name(taxon);
        let query_name = canonical.as_deref().unwrap_or(taxon);
        let answer = live_items(http, property::SCIENTIFIC_NAME, query_name).await;
        lookup.taxon_qid = out.record(answer, "taxon name");
        if lookup.taxon_qid.is_some() {
            resolved_unindexed_target = true;
        }
    }
    if lookup.reference_qid.is_none()
        && let Some(doi) = row.doi.as_deref().and_then(lotus_model::normalize_doi)
    {
        let answer = live_items(http, property::DOI, &doi).await;
        lookup.reference_qid = out.record(answer, "DOI");
        if lookup.reference_qid.is_some() {
            resolved_unindexed_target = true;
        }
    }
    // A taxon or reference missing from the trailing SPARQL index cannot already
    // appear on an indexed P703 occurrence statement in that index.
    if resolved_unindexed_target && lookup.compound.is_some() && lookup.taxon_qid.is_some() {
        lookup.has_occurrence = Some(false);
    }
    out
}

impl LiveCheck {
    /// Keep the first item of a live answer, noting several items or no answer.
    ///
    /// `what` names the value for the curator, such as `InChIKey` or DOI.
    pub fn record(&mut self, answer: LiveAnswer, what: &str) -> Option<String> {
        match answer {
            LiveAnswer::Present(items) => {
                if items.len() > 1 {
                    self.notes.push(format!(
                        "live Wikidata has several items for this {what} ({}); review before merging",
                        items.join(", ")
                    ));
                }
                items.into_iter().next()
            }
            LiveAnswer::Absent => None,
            LiveAnswer::Unknown(reason) => {
                self.notes.push(format!(
                    "live Wikidata could not be checked for this {what} ({reason}); confirm it is absent before submitting"
                ));
                None
            }
        }
    }

    /// Fold the check into a result row.
    ///
    /// A compound that exists live is not created again: the row waits, with
    /// no statements, until the index has the item and a rerun can say what it
    /// lacks.
    pub fn apply(&self, result: &mut CurationResultRow) {
        if let Some(qid) = &self.unindexed_compound {
            result.wikidata_qid = Some(qid.clone());
            result.status = CurationStatus::PendingDependencies;
            result.quickstatements.clear();
            result.dependency_blocks.clear();
            push_note(
                result,
                &format!(
                    "{qid} already has this InChIKey on Wikidata but is not in the query index yet; run curation again later"
                ),
            );
        }
        for note in &self.notes {
            push_note(result, note);
        }
    }
}

fn push_note(result: &mut CurationResultRow, note: &str) {
    if !result.note.is_empty() {
        result.note.push_str("; ");
    }
    result.note.push_str(note);
}

#[cfg(test)]
#[path = "live/tests.rs"]
mod tests;
