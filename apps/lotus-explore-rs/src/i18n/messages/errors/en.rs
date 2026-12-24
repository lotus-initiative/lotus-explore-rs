// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use lotus_explore_core::explore::truncation::Reason;

pub fn err_api_not_configured() -> String {
    "LOTUS API is not configured.".to_string()
}

pub fn err_taxon_too_long() -> String {
    "Taxon input is too long. Please keep it under 500 characters.".to_string()
}

pub fn err_structure_too_long() -> String {
    "Structure input is too long. Please shorten the SMILES/Molfile text.".to_string()
}

pub fn err_structure_not_a_molecule() -> String {
    "Structure input is not a valid molecule.".to_string()
}

pub fn err_mass_out_of_range() -> String {
    "Mass values must be between 0 and 10000.".to_string()
}

pub fn err_mass_range_invalid() -> String {
    "Mass minimum cannot exceed mass maximum.".to_string()
}

pub fn err_year_out_of_range() -> String {
    "Year is outside the supported range.".to_string()
}

pub fn err_year_range_invalid() -> String {
    "Year from cannot exceed year to.".to_string()
}

pub fn err_element_count_too_high() -> String {
    "Formula element counts are too high.".to_string()
}

pub fn err_element_range_invalid() -> String {
    "Formula element minimum cannot exceed maximum.".to_string()
}

pub fn err_similarity_threshold_invalid() -> String {
    "Similarity threshold must be greater than 0.".to_string()
}

pub fn err_unsupported_format(fmt: &str) -> String {
    format!("Unsupported format '{fmt}'. Use csv, json, or rdf.")
}

pub fn err_taxon_parse_failed(detail: &str) -> String {
    format!("Taxon parse failed: {detail}")
}

pub fn err_query_stage_failed(stage: &str, detail: &str) -> String {
    format!("{stage} failed: {detail}")
}

pub fn err_compound_not_found(input: &str) -> String {
    format!("Compound '{input}' not found in Wikidata.")
}

pub fn err_taxon_not_found(taxon: &str) -> String {
    format!("Taxon '{taxon}' not found in Wikidata.")
}

/// A reference input that matched nothing in Wikidata.
pub fn err_reference_not_found(input: &str) -> String {
    format!("Reference '{input}' not found in Wikidata.")
}

/// A reference input that is neither a QID nor a DOI.
pub fn err_reference_not_an_identifier(input: &str) -> String {
    format!("A reference must be a Wikidata QID or a DOI; '{input}' is neither.")
}

pub fn warn_input_standardized(original: &str, normalized: &str) -> String {
    format!("Input standardized from '{original}' to '{normalized}'.")
}

/// The common-name notice. Says which property matched, because that is
/// the actionable part: P1843 rather than P225.
pub fn warn_taxon_common_name(name: &str, qid: &str) -> String {
    format!(
        "Searching by common name is discouraged: '{name}' matched taxon {qid} by its common name (P1843) rather than its scientific name (P225)."
    )
}

/// The structure-resolved notice. Says which compound the name became,
/// because that is the actionable part: the search now runs against a
/// different structure than the one that was typed.
pub fn warn_compound_resolved(label: &str, qid: &str) -> String {
    format!("Resolved '{label}' to compound {qid}, by InChIKey, label or alias.")
}

pub fn warn_ambiguous_taxon(best_name: &str, best_qid: &str, names: &str) -> String {
    format!("Ambiguous taxon name; using {best_name} ({best_qid}). Candidates: {names}")
}

/// More than one compound matched, and the one that was used is named.
///
/// Split from `warn_ambiguous_taxon` rather than shared: the reader's next move is
/// the same, but naming a compound "an ambiguous taxon name" points them at the
/// field they did not type into.
pub fn warn_ambiguous_compound(best_name: &str, best_qid: &str, names: &str) -> String {
    format!("Ambiguous compound; using {best_name} ({best_qid}). Candidates: {names}")
}

pub fn warn_ambiguous_reference(best_qid: &str, names: &str) -> String {
    format!("Several references have this DOI; using {best_qid}. Candidates: {names}")
}

pub fn warn_structure_matches(searched: &str, names: &str) -> String {
    format!(
        "The structure matched {searched} compounds, and all of them are searched. Among them: {names}"
    )
}

pub fn warn_structure_capped(searched: &str, names: &str) -> String {
    format!(
        "The structure matched more than {searched} compounds; only {searched} of them are searched, so the result is incomplete. Among them: {names}"
    )
}

/// The search names no structure, no taxon and no reference, so it walks all of
/// LOTUS. Said as a fact about the scan rather than about the answer, because
/// filters set alongside it narrow the answer without narrowing the walk.
pub fn warn_wdqs_fallback() -> String {
    "Query executed via Wikidata Query Service (QLever fallback).".to_string()
}

pub fn warn_salt_or_mixture() -> String {
    "Multi-component SMILES detected (.); consider searching only the main parent structure without counterions or solvents."
        .to_string()
}

#[cfg(target_arch = "wasm32")]
pub const fn error_hint_memory() -> &'static str {
    "Result too large for current device memory."
}

/// Why the result set was cut short, in this locale.
///
/// `reason` is one of three classifications rather than the endpoint's own words.
/// `QLever`'s notice is English, so quoting it inside a translated sentence puts
/// a service diagnostic in the middle of the prose, and translating it means
/// translating a message another project may reword. An unrecognised reason is
/// reported as not-given rather than dropped: an unknown reason is still a
/// reason, and the reader still needs to know the answer was partial.
pub fn err_truncated_by_endpoint(reason: Reason) -> String {
    let reason = match reason {
        Reason::TimedOut => "the query ran out of time",
        Reason::Cancelled => "the query was cancelled",
        Reason::Other => "the endpoint did not say",
    };
    format!(
        "The endpoint stopped sending before the result was complete, so these rows are only part of the answer and are not being reported as if they were all of it. Reason: {reason}. Re-run the search, or narrow it."
    )
}
