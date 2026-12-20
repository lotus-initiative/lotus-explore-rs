// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Orchestrating per-row chemical enrichment and Wikidata statement generation.

#![expect(
    clippy::future_not_send,
    reason = "drives ?Send CurationKnowledgeRepository futures and WebView document::eval calls"
)]

mod dependencies;
mod existing;
mod new_compound;
mod row_context;

use super::occurrence_cache::OccurrenceAskCache;
use crate::features::curation::repositories::CurationKnowledgeRepository;
use crate::i18n::Locale;
use dependencies::resolve_row_dependencies;
use existing::update_existing;
use lotus_curation::{
    CurationError, CurationInputRow, CurationResultRow, CurationStatus, WikidataCompound,
    is_revised_row,
};
use lotus_model::normalize_doi;
use new_compound::create_new;
pub(super) use row_context::{Converted, convert_structure};
use row_context::{Row, revised_result_row};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[cfg(test)]
use self::{
    dependencies::resolve_or_create_reference,
    existing::{missing_statements, occurrence_statement},
    new_compound::build_new_compound_row,
};
#[cfg(test)]
use super::curation_note_missing_doi;
#[cfg(test)]
use lotus_curation::QS_REF_INFERRED_FROM_SMILES;

#[cfg(test)]
fn pending_messages<'a>(row: &'a Row<'_>) -> &'a [String] {
    row.pending_messages()
}

/// Curation for one row, reporting errors in-band as a failed [`CurationResultRow`].
#[expect(
    clippy::too_many_arguments,
    reason = "injects repository plus shared per-run prefetch maps and cache"
)]
pub async fn curate_single_row(
    locale: Locale,
    input: CurationInputRow,
    repository: Arc<dyn CurationKnowledgeRepository>,
    prefetched_compounds: Arc<HashMap<String, WikidataCompound>>,
    prefetched_structures: Arc<HashMap<String, Converted>>,
    prefetched_taxa: Arc<HashMap<String, String>>,
    prefetched_references: Arc<HashMap<String, String>>,
    occurrence_ask_cache: Arc<Mutex<OccurrenceAskCache>>,
) -> CurationResultRow {
    enrich_and_generate(
        locale,
        &input,
        repository.as_ref(),
        prefetched_compounds.as_ref(),
        prefetched_structures.as_ref(),
        prefetched_taxa.as_ref(),
        prefetched_references.as_ref(),
        occurrence_ask_cache.as_ref(),
    )
    .await
    .unwrap_or_else(|err| CurationResultRow {
        input,
        canonical_smiles: None,
        isomeric_smiles: None,
        inchikey: None,
        inchi: None,
        formula: None,
        exact_mass: None,
        mass_warning: None,
        wikidata_qid: None,
        status: CurationStatus::Error,
        note: err.to_string(),
        dependency_blocks: Vec::new(),
        quickstatements: Vec::new(),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "receives shared per-run prefetch maps and repository handles"
)]
async fn enrich_and_generate(
    locale: Locale,
    input: &CurationInputRow,
    repository: &dyn CurationKnowledgeRepository,
    prefetched_compounds: &HashMap<String, WikidataCompound>,
    prefetched_structures: &HashMap<String, Converted>,
    prefetched_taxa: &HashMap<String, String>,
    prefetched_references: &HashMap<String, String>,
    occurrence_ask_cache: &Mutex<OccurrenceAskCache>,
) -> Result<CurationResultRow, CurationError> {
    let structure = match prefetched_structures.get(input.smiles.trim()) {
        Some(converted) => converted.clone(),
        None => convert_structure(&input.smiles).await?,
    };
    let normalized_doi = input.doi.as_deref().and_then(normalize_doi);
    let existing = prefetched_compounds.get(&structure.inchikey).cloned();

    if is_revised_row(input) {
        return Ok(revised_result_row(locale, input, &structure, existing));
    }

    let dependencies = resolve_row_dependencies(
        locale,
        input,
        normalized_doi.as_deref(),
        repository,
        prefetched_taxa,
        prefetched_references,
    )
    .await?;

    let context = Row {
        locale,
        input,
        structure: &structure,
        doi: normalized_doi.as_deref(),
        dependencies,
    };

    if let Some(existing) = existing {
        return update_existing(&context, &existing, repository, occurrence_ask_cache).await;
    }
    // The index trails Wikidata: a compound created by the previous batch is
    // held back, not created again.
    let mut live = lotus_curation::LiveCheck::default();
    let answer = repository
        .live_items(lotus_curation::property::INCHIKEY, &structure.inchikey)
        .await;
    live.unindexed_compound = live.record(answer, "InChIKey");
    let mut result = create_new(&context).await?;
    live.apply(&mut result);
    Ok(result)
}

#[cfg(test)]
#[path = "enrichment/tests.rs"]
mod tests;
