// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Enrichment and statement builders for compounds already present in Wikidata.

use super::super::occurrence_cache::{
    OccurrenceAskCache, compound_has_taxon_cached, compound_has_taxon_with_ref_cached,
};
use super::super::{
    curation_note_dependencies_pending, curation_note_existing_complete,
    curation_note_existing_updates, resolve_exact_mass,
};
use super::row_context::Row;
use crate::features::curation::repositories::CurationKnowledgeRepository;
use lotus_curation::{
    CurationError, CurationResultRow, CurationStatus, MassResolution, QS_REF_INFERRED_FROM_SMILES,
    WikidataCompound, has_stereo_marks, qs_canonical_smiles_statement, qs_inchi_statement,
    qs_isomeric_smiles_statement, qs_mass_statement, qs_statement_with_refs,
};
use std::sync::Mutex;

/// Build the update statements and status for an existing Wikidata compound item.
pub async fn update_existing(
    row: &Row<'_>,
    existing: &WikidataCompound,
    repository: &dyn CurationKnowledgeRepository,
    occurrence_ask_cache: &Mutex<OccurrenceAskCache>,
) -> Result<CurationResultRow, CurationError> {
    let structure = row.structure;
    // Wikidata's recorded mass is authoritative; ask RDKit only when missing.
    let mass_resolution = if existing.mass.is_none() {
        resolve_exact_mass(&row.input.smiles, &structure.canonical_smiles).await
    } else {
        MassResolution::default()
    };

    let (mut lines, mut changes) = missing_statements(row, existing, mass_resolution.exact_mass);
    let mut status = CurationStatus::ExistingComplete;
    let mut note = curation_note_existing_complete(row.locale).into();

    if let Some(statement) =
        occurrence_statement(row, existing, repository, occurrence_ask_cache).await?
    {
        lines.push(statement);
        changes += 1;
    }

    let pending = row.pending_messages();
    if !pending.is_empty() {
        status = CurationStatus::PendingDependencies;
        note = format!(
            "{}\n{}",
            curation_note_dependencies_pending(row.locale),
            pending.join("\n")
        );
    } else if changes > 0 {
        status = CurationStatus::ExistingNeedsUpdates;
        note = curation_note_existing_updates(row.locale).into();
    }
    if let Some(warn) = row.missing_doi_warning() {
        note.push('\n');
        note.push_str(warn);
    }
    for dep_note in row.dependency_notes() {
        note.push('\n');
        note.push_str(dep_note);
    }

    Ok(CurationResultRow {
        input: row.input.clone(),
        canonical_smiles: Some(structure.canonical_smiles.clone()),
        isomeric_smiles: has_stereo_marks(&structure.isomeric_smiles)
            .then(|| structure.isomeric_smiles.clone())
            .or_else(|| existing.isomeric_smiles.clone()),
        inchikey: Some(structure.inchikey.clone()),
        inchi: Some(structure.inchi.clone()),
        formula: existing
            .formula
            .clone()
            .or_else(|| structure.formula.clone()),
        exact_mass: existing.mass.or(mass_resolution.exact_mass),
        mass_warning: if existing.mass.is_some() {
            None
        } else {
            mass_resolution.warning
        },
        wikidata_qid: Some(existing.qid.clone()),
        status,
        note,
        dependency_blocks: row.dependency_blocks(),
        quickstatements: lines,
    })
}

/// Each statement Wikidata is missing, ordered for curator review, plus statement count.
pub fn missing_statements(
    row: &Row<'_>,
    existing: &WikidataCompound,
    exact_mass: Option<f64>,
) -> (Vec<String>, usize) {
    let structure = row.structure;
    let mut lines = Vec::new();

    if existing.canonical_smiles.is_none() {
        lines.push(qs_canonical_smiles_statement(
            &existing.qid,
            &structure.canonical_smiles,
            has_stereo_marks(&structure.isomeric_smiles),
        ));
    }
    if existing.inchi.is_none() {
        lines.push(qs_inchi_statement(&existing.qid, &structure.inchi));
    }
    if existing.formula.is_none()
        && let Some(formula) = structure.formula.as_deref()
    {
        lines.push(qs_statement_with_refs(
            &existing.qid,
            "P274",
            formula,
            &[QS_REF_INFERRED_FROM_SMILES],
        ));
    }
    if existing.mass.is_none()
        && let Some(mass) = exact_mass
    {
        lines.push(qs_mass_statement(&existing.qid, mass));
    }
    if has_stereo_marks(&structure.isomeric_smiles) && existing.isomeric_smiles.is_none() {
        lines.push(qs_isomeric_smiles_statement(
            &existing.qid,
            &structure.isomeric_smiles,
        ));
    }

    let changes = lines.len();
    (lines, changes)
}

/// Emit the `P703` occurrence statement when Wikidata does not already record it.
pub async fn occurrence_statement(
    row: &Row<'_>,
    existing: &WikidataCompound,
    repository: &dyn CurationKnowledgeRepository,
    occurrence_ask_cache: &Mutex<OccurrenceAskCache>,
) -> Result<Option<String>, CurationError> {
    let Some(resolved) = row.resolved() else {
        return Ok(None);
    };
    let Some(statement) = resolved.statement_for(&existing.qid) else {
        return Ok(None);
    };

    let recorded = match (resolved.taxon_qid, resolved.reference_qid) {
        (Some(taxon), Some(reference)) => {
            compound_has_taxon_with_ref_cached(
                repository,
                occurrence_ask_cache,
                &existing.qid,
                taxon,
                reference,
            )
            .await?
        }
        (Some(taxon), None) => {
            compound_has_taxon_cached(repository, occurrence_ask_cache, &existing.qid, taxon)
                .await?
        }
        (None, _) => false,
    };

    Ok((!recorded).then_some(statement))
}
