// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Enrichment and `QuickStatements` generation for novel Wikidata compounds.

use super::super::{has_undefined_stereo, resolve_exact_mass};
use super::row_context::Row;
use lotus_curation::{
    CurationError, CurationResultRow, MassResolution, QS_REF_INFERRED_FROM_SMILES,
    WD_CHEMICAL_COMPOUND_QID, WD_STEREOISOMER_GROUP_QID, WD_TYPE_CHEMICAL_ENTITY_QID,
    escape_quickstatements, has_stereo_marks, qs_canonical_smiles_statement, qs_inchi_statement,
    qs_inchikey_statement, qs_isomeric_smiles_statement, qs_mass_statement, qs_statement_with_refs,
};

/// Resolve toolkit properties and construct the result row for a new Wikidata compound.
pub async fn create_new(row: &Row<'_>) -> Result<CurationResultRow, CurationError> {
    let structure = row.structure;
    let mass_resolution = resolve_exact_mass(&row.input.smiles, &structure.canonical_smiles).await;
    let stereo_warning = match has_undefined_stereo(&row.input.smiles).await {
        Ok(flag) => (flag, None),
        Err(err) => {
            log::warn!(
                "event=curation_stereo state=unavailable name={:?} error={err}",
                row.input.name
            );
            (
                false,
                Some(format!(
                    "stereochemistry check unavailable ({err}); defaulted P31 to type of chemical entity ({WD_TYPE_CHEMICAL_ENTITY_QID}) — confirm before submitting"
                )),
            )
        }
    };
    let mut result = build_new_compound_row(row, mass_resolution, stereo_warning.0);
    append_stereo_warning(&mut result, stereo_warning.1.as_deref());
    Ok(result)
}

pub(super) fn append_stereo_warning(result: &mut CurationResultRow, warning: Option<&str>) {
    let Some(warning) = warning else {
        return;
    };
    if !result.note.is_empty() {
        result.note.push_str("; ");
    }
    result.note.push_str(warning);
}

/// Assemble the `CREATE` statement block and result row from precomputed toolkit properties.
pub fn build_new_compound_row(
    row: &Row<'_>,
    mass_resolution: MassResolution,
    undefined_stereo: bool,
) -> CurationResultRow {
    let structure = row.structure;
    let mut lines = vec!["CREATE".into()];
    lines.push(format!(
        "LAST|Len|\"{}\"",
        escape_quickstatements(&row.input.name)
    ));
    lines.push("LAST|Den|\"chemical compound\"".into());
    if undefined_stereo {
        lines.push(format!("LAST|P31|{WD_STEREOISOMER_GROUP_QID}"));
    } else {
        lines.push(format!("LAST|P31|{WD_TYPE_CHEMICAL_ENTITY_QID}"));
    }
    lines.push(format!("LAST|P279|{WD_CHEMICAL_COMPOUND_QID}"));
    lines.push(qs_inchikey_statement("LAST", &structure.inchikey));
    lines.push(qs_canonical_smiles_statement(
        "LAST",
        &structure.canonical_smiles,
        has_stereo_marks(&structure.isomeric_smiles),
    ));
    if has_stereo_marks(&structure.isomeric_smiles) {
        lines.push(qs_isomeric_smiles_statement(
            "LAST",
            &structure.isomeric_smiles,
        ));
    }
    lines.push(qs_inchi_statement("LAST", &structure.inchi));
    if let Some(formula) = structure.formula.as_deref() {
        lines.push(qs_statement_with_refs(
            "LAST",
            "P274",
            formula,
            &[QS_REF_INFERRED_FROM_SMILES],
        ));
    }
    if let Some(mass) = mass_resolution.exact_mass {
        lines.push(qs_mass_statement("LAST", mass));
    }
    if let Some(resolved) = row.resolved()
        && let Some(statement) = resolved.statement_for_new()
    {
        lines.push(statement);
    }

    let (status, note) = row.pending_outcome();
    CurationResultRow {
        input: row.input.clone(),
        canonical_smiles: Some(structure.canonical_smiles.clone()),
        isomeric_smiles: has_stereo_marks(&structure.isomeric_smiles)
            .then(|| structure.isomeric_smiles.clone()),
        inchikey: Some(structure.inchikey.clone()),
        inchi: Some(structure.inchi.clone()),
        formula: structure.formula.clone(),
        exact_mass: mass_resolution.exact_mass,
        mass_warning: mass_resolution.warning,
        wikidata_qid: None,
        status,
        note,
        dependency_blocks: row.dependency_blocks(),
        quickstatements: lines,
    }
}
