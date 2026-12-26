// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `QuickStatements` statement generation for new and updated compounds/occurrences.

use std::fmt::Write as _;

use super::lookup::WikidataLookup;
use crate::{
    CurationInputRow, QS_REF_INFERRED_FROM_SMILES, WikidataCompound, create_compound_statements,
    escape_quickstatements, property, qs_canonical_smiles_statement, qs_inchi_statement,
    qs_inchikey_statement, qs_isomeric_smiles_statement, qs_mass_statement, qs_statement_with_refs,
};

/// Shared note explaining why `status=revised` rows suppress automated writes.
pub const REVISED_ROW_NOTE: &str = "row marked status=revised; manual review required to deprecate or update the superseded Wikidata statement instead of creating a duplicate.";

/// Whether `row` marks a structural or biological revision (`status=revised`).
#[must_use]
pub fn is_revised_row(row: &CurationInputRow) -> bool {
    row.status
        .as_deref()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("revised"))
}

/// Comment block emitted in place of `CREATE`/`P703` statements for `status=revised` rows.
#[must_use]
pub fn revised_row_statement(row: &CurationInputRow) -> String {
    let name = escape_quickstatements(row.name.trim());
    format!(
        "## {name}\n# marked status=revised: automatic item creation and statement emission are suppressed. \
         Review the prior Wikidata item and deprecate or update the superseded statement manually."
    )
}

pub(super) fn is_reference_pending(row: &CurationInputRow, lookup: &WikidataLookup) -> bool {
    row.doi
        .as_deref()
        .and_then(lotus_model::normalize_doi)
        .is_some()
        && lookup.reference_qid.is_none()
}

fn occurrence_line(subject: &str, taxon: &str, reference: Option<&str>) -> String {
    let occurs = property::OCCURS_IN_TAXON;
    reference.map_or_else(
        || format!("{subject}|{occurs}|{taxon}"),
        |ref_qid| format!("{subject}|{occurs}|{taxon}|S248|{ref_qid}"),
    )
}

fn missing_compound_property_statements(
    compound: &WikidataCompound,
    converted: &crate::ConvertedStructure,
) -> Vec<String> {
    let mut lines = Vec::new();
    let qid = &compound.qid;

    let has_isomeric = compound.isomeric_smiles.is_some()
        || converted
            .isomeric_smiles
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

    if compound.canonical_smiles.is_none()
        && let Some(canonical) = converted
            .canonical_smiles
            .as_deref()
            .filter(|s| !s.trim().is_empty())
    {
        lines.push(qs_canonical_smiles_statement(qid, canonical, has_isomeric));
    }
    if compound.isomeric_smiles.is_none()
        && let Some(isomeric) = converted
            .isomeric_smiles
            .as_deref()
            .filter(|s| !s.trim().is_empty())
    {
        lines.push(qs_isomeric_smiles_statement(qid, isomeric));
    }
    if compound.inchi.is_none()
        && let Some(inchi) = converted.inchi.as_deref().filter(|s| !s.trim().is_empty())
    {
        lines.push(qs_inchi_statement(qid, inchi));
    }
    if compound.formula.is_none()
        && let Some(formula) = converted.formula()
    {
        lines.push(qs_statement_with_refs(
            qid,
            property::FORMULA,
            &formula,
            &[QS_REF_INFERRED_FROM_SMILES],
        ));
    }
    if compound.mass.is_none()
        && let Some(mass) = converted.exact_mass()
    {
        lines.push(qs_mass_statement(qid, mass));
    }

    lines
}

/// The statements a row needs, and what curation concluded about it.
#[must_use]
pub(super) fn statements_for(
    row: &CurationInputRow,
    converted: &crate::ConvertedStructure,
    lookup: &WikidataLookup,
) -> Vec<String> {
    if is_revised_row(row) {
        return vec![revised_row_statement(row)];
    }

    let name = escape_quickstatements(row.name.trim());
    let mut out = Vec::new();
    let ref_pending = is_reference_pending(row, lookup);

    let Some(compound) = &lookup.compound else {
        if converted.is_known() {
            let canonical = converted.canonical_smiles.as_deref().unwrap_or_default();
            let isomeric = converted.isomeric_smiles.as_deref().unwrap_or_default();
            let mut block = create_compound_statements(row.name.trim(), canonical, isomeric);
            if let Some(inchikey) = converted
                .inchikey
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                let stmt = qs_inchikey_statement("LAST", inchikey);
                let _ = write!(block, "\n  {stmt}");
            }
            if let Some(inchi) = converted.inchi.as_deref().filter(|s| !s.trim().is_empty()) {
                let stmt = qs_inchi_statement("LAST", inchi);
                let _ = write!(block, "\n  {stmt}");
            }
            if let Some(formula) = converted.formula() {
                let stmt = qs_statement_with_refs(
                    "LAST",
                    property::FORMULA,
                    &formula,
                    &[QS_REF_INFERRED_FROM_SMILES],
                );
                let _ = write!(block, "\n  {stmt}");
            }
            if let Some(mass) = converted.exact_mass() {
                let stmt = qs_mass_statement("LAST", mass);
                let _ = write!(block, "\n  {stmt}");
            }
            if let Some(taxon) = lookup.taxon_qid.as_deref()
                && !ref_pending
            {
                let line = occurrence_line("LAST", taxon, lookup.reference_qid.as_deref());
                let _ = write!(block, "\n  {line}");
            }
            out.push(block);
        } else {
            out.push(format!(
                "## {name}\n# no InChIKey for this structure, so no item can be \
                 created or matched. Check the structure in this row."
            ));
        }
        return out;
    };

    out.extend(missing_compound_property_statements(compound, converted));

    if let Some(taxon) = &lookup.taxon_qid
        && lookup.has_occurrence == Some(false)
        && !ref_pending
    {
        let statement = occurrence_line(&compound.qid, taxon, lookup.reference_qid.as_deref());
        out.push(format!(
            "## {name} — {qid} in {taxon}\n{statement}",
            qid = compound.qid,
        ));
    }

    out
}
