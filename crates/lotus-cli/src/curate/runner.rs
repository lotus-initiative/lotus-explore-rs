// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Curation execution, offline fallback rows, and statement aggregation.

// The escaper lives in the curation crate because the web client builds the same
// statements, and two escapers is one duplicated bug waiting to happen.
use lotus_curation::CurationInputRow;
use lotus_curation::escape_quickstatements;

use super::CuratedReport;

/// Curate one row against Wikidata.
///
/// The structure arrives already converted, because the `InChIKey` is the only
/// thing Wikidata can be asked about: a `SMILES` is not an identity, and
/// matching on one would report a compound as new whenever the row happened to
/// write it in a different valid order.
#[cfg(test)]
pub(super) async fn curate_row<H: lotus_search::Http>(
    http: &H,
    finding: &CurationInputRow,
    converted: &lotus_curation::ConvertedStructure,
) -> lotus_curation::CurationResultRow {
    let mut doi_cache = lotus_curation::DoiReferenceCache::default();
    curate_row_with_doi_cache(http, finding, converted, &mut doi_cache).await
}

pub(super) async fn curate_row_with_doi_cache<H: lotus_search::Http>(
    http: &H,
    finding: &CurationInputRow,
    converted: &lotus_curation::ConvertedStructure,
    doi_cache: &mut lotus_curation::DoiReferenceCache,
) -> lotus_curation::CurationResultRow {
    match lotus_curation::look_up(http, finding, converted).await {
        Ok(lookup) if lotus_curation::is_revised_row(finding) => {
            lotus_curation::to_result_row(finding, converted, &lookup)
        }
        Ok(mut lookup) => {
            // The lookups read a query index that trails Wikidata, so anything
            // they did not find is asked of live Wikidata before it is created.
            let live = lotus_curation::check_live(http, finding, converted, &mut lookup).await;
            let mut result = lotus_curation::to_result_row(finding, converted, &lookup);
            live.apply(&mut result);
            lotus_curation::enrich_reference_dependencies_with_cache(
                http,
                std::slice::from_mut(&mut result),
                doi_cache,
            )
            .await;
            result
        }
        Err(err) => {
            let mut result = lotus_curation::to_result_row(
                finding,
                converted,
                &lotus_curation::WikidataLookup::default(),
            );
            // A lookup that failed is not a compound that is absent, so the row is
            // an error and not a new item, and must carry no creation statements.
            result.status = lotus_curation::CurationStatus::Error;
            result.note = format!("Wikidata could not be reached: {err}");
            result.dependency_blocks.clear();
            result.quickstatements.clear();
            result
        }
    }
}

/// Report a row that was never looked up.
///
/// The compound statement is still generated, because a curator offline still
/// wants something to read, but the status says the row is unchecked so the
/// bundle is not mistaken for a finished curation. The occurrence and the
/// reference are not: `P703` and `P248` take items, and offline the taxon and
/// the DOI were never resolved to one. The note says so.
pub(super) fn not_checked_row(finding: &CurationInputRow) -> lotus_curation::CurationResultRow {
    let raw_smiles = finding.smiles.trim();
    let canonical = lotus_curation::strip_stereo_marks(raw_smiles);
    let isomeric_smiles =
        lotus_curation::has_stereo_marks(raw_smiles).then(|| raw_smiles.to_string());
    if lotus_curation::is_revised_row(finding) {
        return lotus_curation::CurationResultRow {
            input: finding.clone(),
            canonical_smiles: (!canonical.is_empty()).then_some(canonical),
            isomeric_smiles,
            inchikey: None,
            inchi: None,
            formula: None,
            exact_mass: None,
            mass_warning: None,
            wikidata_qid: None,
            status: lotus_curation::CurationStatus::ExistingNeedsUpdates,
            note: lotus_curation::REVISED_ROW_NOTE.to_string(),
            dependency_blocks: Vec::new(),
            quickstatements: vec![lotus_curation::revised_row_statement(finding)],
        };
    }

    let name = escape_quickstatements(finding.name.trim());
    let statements = if canonical.trim().is_empty() && isomeric_smiles.is_none() {
        vec![format!(
            "## {name}\n# no SMILES provided; cannot build compound creation statements."
        )]
    } else {
        let block = lotus_curation::create_compound_statements(
            finding.name.trim(),
            &canonical,
            isomeric_smiles.as_deref().unwrap_or(""),
        );
        vec![format!("## {name}\n{block}")]
    };
    let named = |field: Option<&str>| field.map(str::trim).is_some_and(|v| !v.is_empty());
    let unresolved: Vec<&str> = [
        named(finding.taxon.as_deref()).then_some("taxon"),
        named(finding.doi.as_deref()).then_some("reference"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut note =
        String::from("not looked up: run without --offline to check this against Wikidata");
    if !unresolved.is_empty() {
        use std::fmt::Write as _;
        let _ = write!(
            note,
            "; no statement for the {} until it is resolved to an item",
            unresolved.join(" or ")
        );
    }

    lotus_curation::CurationResultRow {
        input: finding.clone(),
        canonical_smiles: (!canonical.is_empty()).then_some(canonical),
        isomeric_smiles,
        inchikey: None,
        inchi: None,
        formula: None,
        exact_mass: None,
        mass_warning: None,
        wikidata_qid: None,
        status: lotus_curation::CurationStatus::NotChecked,
        note,
        dependency_blocks: Vec::new(),
        quickstatements: statements,
    }
}

/// Whether to say how many rows were not looked up.
///
/// Both halves matter and neither implies the other: a run that checked
/// everything has nothing to report however loud it is, and a quiet run says
/// nothing however much it skipped.
pub(super) const fn should_warn_about_unchecked(unchecked: usize, quiet: bool) -> bool {
    unchecked > 0 && !quiet
}

/// How many rows were never looked up.
///
/// A row ends up `NotChecked` when it was never looked up, which is every row
/// under `--offline`. (A row whose structure could not be read is looked up and
/// reported as an `error` instead.) The count is printed rather than folded into
/// an error: the rows that *were* looked up are still correct, and the ones that
/// were not are still a valid batch to paste into a spreadsheet. A zero is not
/// worth a line on stderr.
pub(super) fn unchecked_count(report: &CuratedReport) -> usize {
    report
        .rows
        .iter()
        .filter(|row| row.status == lotus_curation::CurationStatus::NotChecked)
        .count()
}

/// The SMILES worth sending to the conversion service.
///
/// Trimmed, and blank ones dropped: an empty structure is what the service
/// cannot read, so asking it to convert one spends a request to be told the
/// thing that was already obvious here.
pub(super) fn convertible_smiles(findings: &[CurationInputRow]) -> Vec<&str> {
    let mut seen = std::collections::HashSet::new();
    findings
        .iter()
        .map(|finding| finding.smiles.trim())
        .filter(|smiles| !smiles.is_empty() && seen.insert(*smiles))
        .collect()
}

/// Curate every row, in order.
///
/// Structures convert for the whole file in one batch; converting a row at a time
/// is three requests per row and the public service rate-limits that. Wikidata
/// lookups stay per row: a different service, and a `VALUES` query over a whole
/// file is one enormous answer that loses everything if one row in it is wrong.
pub(super) async fn curate_findings(
    findings: &[CurationInputRow],
    offline: bool,
) -> anyhow::Result<CuratedReport> {
    let mut rows = Vec::with_capacity(findings.len());

    if offline {
        rows.extend(findings.iter().map(not_checked_row));
    } else {
        let http = lotus_search::reqwest_client::ReqwestClient::new()?;
        rows = curate_findings_online(&http, findings).await?;
    }

    Ok(CuratedReport {
        rows,
        statements: Vec::new(),
        citation: lotus_jsonld::LOTUS_PAPER_URL,
    })
}

pub(super) async fn curate_findings_online(
    http: &impl lotus_search::Http,
    findings: &[CurationInputRow],
) -> anyhow::Result<Vec<lotus_curation::CurationResultRow>> {
    let mut rows = Vec::with_capacity(findings.len());
    let smiles = convertible_smiles(findings);
    let converted = lotus_curation::convert_structures(http, &smiles).await?;
    if converted.len() != smiles.len() {
        anyhow::bail!(
            "structure conversion returned {} result(s) for {} SMILES",
            converted.len(),
            smiles.len()
        );
    }

    let mut by_smiles: std::collections::HashMap<&str, &lotus_curation::ConvertedStructure> =
        std::collections::HashMap::new();
    for (smiles, structure) in smiles.iter().zip(&converted) {
        by_smiles.insert(smiles, structure);
    }

    let mut doi_cache = lotus_curation::DoiReferenceCache::default();
    for finding in findings {
        let key = finding.smiles.trim();
        match by_smiles.get(key) {
            Some(structure) => {
                rows.push(
                    curate_row_with_doi_cache(http, finding, structure, &mut doi_cache).await,
                );
            }
            // No entry means the file had no structure to convert, which
            // `parse_tabular` should have caught; a row that gets here has no
            // structure at all and is reported rather than skipped.
            None => {
                rows.push(
                    curate_row_with_doi_cache(
                        http,
                        finding,
                        &lotus_curation::ConvertedStructure::default(),
                        &mut doi_cache,
                    )
                    .await,
                );
            }
        }
    }

    Ok(rows)
}

/// Collect deduplicated statements across `rows`, emitting all dependency blocks
/// before all main statements so prerequisites are created first.
///
/// Each block is cleaned to plain `QuickStatements` V1 commands, so the output
/// pastes as-is: the `## name` headings the rows carry are not V1 syntax.
pub(super) fn collect_report_statements(rows: &[lotus_curation::CurationResultRow]) -> Vec<String> {
    let mut statements = Vec::new();
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let blocks = rows
        .iter()
        .flat_map(|row| &row.dependency_blocks)
        .chain(rows.iter().flat_map(|row| &row.quickstatements));
    for block in blocks {
        if seen.insert(block.as_str()) {
            let commands = lotus_curation::quickstatements_v1(block);
            if !commands.is_empty() {
                statements.push(commands);
            }
        }
    }
    statements
}
