// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Hash-join triplets against per-QID property tables and stream `frozen.csv`.

use std::io::Write;

use rustc_hash::FxHashMap;

use super::ExportError;
use super::index::{CompoundProps, ReferenceProps, TaxonProps, TripletRow};

/// The columns of `frozen.csv`, in write order.
const FROZEN_COLUMNS: &[&str] = &[
    "compound_qid",
    "compound_inchikey",
    "compound_smiles_can",
    "compound_smiles_iso",
    "compound_cid",
    "taxon_qid",
    "taxon_name",
    "taxon_ncbi",
    "taxon_ott",
    "taxon_gbif",
    "taxon_parent",
    "taxon_rank",
    "taxon_rank_label",
    "reference_qid",
    "reference_title",
    "reference_doi",
    "reference_pmid",
    "reference_pmcid",
    "reference_date",
    "reference_journal",
    "reference_journal_label",
];

/// Join every triplet and stream the resulting rows to `out` as a CSV,
/// writing each row as soon as it is produced instead of buffering them all.
///
/// Returns the number of rows written.
pub(super) fn write_joined_rows<W: Write>(
    triplets: &[TripletRow],
    compounds: &FxHashMap<String, CompoundProps>,
    taxa: &FxHashMap<String, TaxonProps>,
    references: &FxHashMap<String, ReferenceProps>,
    out: &mut W,
) -> Result<usize, ExportError> {
    let mut writer = csv::Writer::from_writer(out);
    writer.write_record(FROZEN_COLUMNS)?;
    let mut count = 0;
    for triplet in triplets {
        let compound_qid = triplet.compound_qid.as_str();
        let taxon_qid = triplet.taxon_qid.as_str();
        let reference_qid = triplet.reference_qid.as_str();

        let compound = compounds.get(compound_qid);
        let taxon = taxa.get(taxon_qid);
        let reference = references.get(reference_qid);

        let record = [
            compound_qid,
            triplet.compound_inchikey.as_str(),
            compound.and_then(|c| c.smiles_can.as_deref()).unwrap_or(""),
            compound.and_then(|c| c.smiles_iso.as_deref()).unwrap_or(""),
            compound.and_then(|c| c.cid.as_deref()).unwrap_or(""),
            taxon_qid,
            taxon.and_then(|t| t.name.as_deref()).unwrap_or(""),
            taxon.and_then(|t| t.ncbi.as_deref()).unwrap_or(""),
            taxon.and_then(|t| t.ott.as_deref()).unwrap_or(""),
            taxon.and_then(|t| t.gbif.as_deref()).unwrap_or(""),
            taxon.and_then(|t| t.parent.as_deref()).unwrap_or(""),
            taxon.and_then(|t| t.rank.as_deref()).unwrap_or(""),
            taxon.and_then(|t| t.rank_label.as_deref()).unwrap_or(""),
            reference_qid,
            reference.and_then(|r| r.title.as_deref()).unwrap_or(""),
            reference.and_then(|r| r.doi.as_deref()).unwrap_or(""),
            reference.and_then(|r| r.pmid.as_deref()).unwrap_or(""),
            reference.and_then(|r| r.pmcid.as_deref()).unwrap_or(""),
            reference.and_then(|r| r.date.as_deref()).unwrap_or(""),
            reference.and_then(|r| r.journal.as_deref()).unwrap_or(""),
            reference
                .and_then(|r| r.journal_label.as_deref())
                .unwrap_or(""),
        ];
        writer.write_record(record)?;
        count += 1;
    }
    writer.flush()?;
    Ok(count)
}
