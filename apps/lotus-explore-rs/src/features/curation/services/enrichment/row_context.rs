// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Shared converted structure and per-row dependency context for curation enrichment.

use super::super::{convert_smiles, curation_note_missing_doi, curation_note_revised};
use super::super::{curation_note_dependencies_pending, curation_note_new_compound};
use crate::features::curation::services::occurrence::Resolved;
use crate::i18n::Locale;
use lotus_curation::{
    CurationError, CurationInputRow, CurationResultRow, CurationStatus, DependencyResolution,
    WikidataCompound, extract_formula_from_inchi, has_stereo_marks, normalize_formula_for_wikidata,
    revised_row_statement,
};

/// Everything both outcomes need from the row, resolved once.
#[derive(Clone)]
pub struct Converted {
    pub canonical_smiles: String,
    pub isomeric_smiles: String,
    pub inchikey: String,
    pub inchi: String,
    /// Formula implied by the `InChI` for rows without an explicit formula.
    pub formula: Option<String>,
}

/// Borrowed inputs shared between the existing-compound and new-compound builders.
pub struct Row<'a> {
    pub locale: Locale,
    pub input: &'a CurationInputRow,
    pub structure: &'a Converted,
    pub doi: Option<&'a str>,
    pub dependencies: Option<DependencyResolution>,
}

impl Row<'_> {
    /// Resolved entity QIDs for `P703`, or `None` for compound-only rows.
    pub fn resolved(&self) -> Option<Resolved<'_>> {
        self.dependencies.as_ref().map(|deps| Resolved {
            taxon_qid: deps.taxon_qid.as_deref(),
            reference_qid: deps.reference_qid.as_deref(),
            row_has_doi: self.doi.is_some(),
        })
    }

    /// Statements that must be submitted before the row's own statements.
    pub fn dependency_blocks(&self) -> Vec<String> {
        self.dependencies
            .as_ref()
            .map_or_else(Vec::new, |deps| deps.dependency_blocks.clone())
    }

    /// Warning text when the row names a taxon without a literature DOI.
    pub fn missing_doi_warning(&self) -> Option<&'static str> {
        (self.dependencies.is_some() && self.doi.is_none())
            .then(|| curation_note_missing_doi(self.locale))
    }

    /// Pending dependency slices attached to this row, if any.
    pub fn pending_messages(&self) -> &[String] {
        self.dependencies
            .as_ref()
            .map_or(&[][..], |deps| deps.pending_messages.as_slice())
    }

    /// Live-Wikidata warnings gathered while resolving this row's dependencies.
    pub fn dependency_notes(&self) -> &[String] {
        self.dependencies
            .as_ref()
            .map_or(&[][..], |deps| deps.notes.as_slice())
    }

    /// Status and note for a new compound row whose dependencies may still be pending.
    pub fn pending_outcome(&self) -> (CurationStatus, String) {
        let pending = self
            .dependencies
            .as_ref()
            .is_some_and(|deps| !deps.pending_messages.is_empty());
        let notes = self
            .dependencies
            .as_ref()
            .map_or_else(String::new, |deps| deps.pending_messages.join("\n"));
        let (status, mut note) = if pending {
            (
                CurationStatus::PendingDependencies,
                format!(
                    "{}\n{notes}",
                    curation_note_dependencies_pending(self.locale)
                ),
            )
        } else {
            (
                CurationStatus::NewCompound,
                curation_note_new_compound(self.locale).into(),
            )
        };
        if let Some(warn) = self.missing_doi_warning() {
            note.push('\n');
            note.push_str(warn);
        }
        for dep_note in self.dependency_notes() {
            note.push('\n');
            note.push_str(dep_note);
        }
        (status, note)
    }
}

/// Convert input SMILES into standardized SMILES, `InChI`, `InChIKey`, and formula.
pub async fn convert_structure(smiles: &str) -> Result<Converted, CurationError> {
    let converted = convert_smiles(smiles).await?;
    Ok(Converted {
        formula: extract_formula_from_inchi(&converted.inchi)
            .map(|formula| normalize_formula_for_wikidata(&formula)),
        canonical_smiles: converted.canonical_smiles,
        isomeric_smiles: converted.isomeric_smiles,
        inchikey: converted.inchikey,
        inchi: converted.inchi,
    })
}

/// Build the result row for a manual-revision marker row.
pub fn revised_result_row(
    locale: Locale,
    input: &CurationInputRow,
    structure: &Converted,
    existing: Option<WikidataCompound>,
) -> CurationResultRow {
    CurationResultRow {
        input: input.clone(),
        canonical_smiles: Some(structure.canonical_smiles.clone()),
        isomeric_smiles: has_stereo_marks(&structure.isomeric_smiles)
            .then(|| structure.isomeric_smiles.clone()),
        inchikey: Some(structure.inchikey.clone()),
        inchi: Some(structure.inchi.clone()),
        formula: existing
            .as_ref()
            .and_then(|c| c.formula.clone())
            .or_else(|| structure.formula.clone()),
        exact_mass: existing.as_ref().and_then(|c| c.mass),
        mass_warning: None,
        wikidata_qid: existing.map(|c| c.qid),
        status: CurationStatus::ExistingNeedsUpdates,
        note: curation_note_revised(locale).to_owned(),
        dependency_blocks: Vec::new(),
        quickstatements: vec![revised_row_statement(input)],
    }
}
