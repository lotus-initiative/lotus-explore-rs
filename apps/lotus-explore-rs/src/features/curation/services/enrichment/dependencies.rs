// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Taxon and scholarly-article dependency resolution for curation rows.

use super::super::{
    curation_pending_reference, curation_pending_taxon, fetch_reference_quickstatements,
};
use crate::features::curation::repositories::CurationKnowledgeRepository;
use crate::i18n::Locale;
use lotus_curation::{
    CurationError, CurationInputRow, DependencyResolution, escape_quickstatements,
    normalize_taxon_lookup,
};
use std::collections::HashMap;

const REFERENCE_STEP_HEADER: &str = "## -- Step: create missing reference --";

/// Resolve taxon and literature DOI dependencies for a single curation row.
pub async fn resolve_row_dependencies(
    locale: Locale,
    input: &CurationInputRow,
    normalized_doi: Option<&str>,
    repository: &dyn CurationKnowledgeRepository,
    prefetched_taxa: &HashMap<String, String>,
    prefetched_references: &HashMap<String, String>,
) -> Result<Option<DependencyResolution>, CurationError> {
    let taxon_name = input
        .taxon
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    if taxon_name.is_none() && normalized_doi.is_none() {
        return Ok(None);
    }

    let mut live = lotus_curation::LiveCheck::default();
    let (taxon_qid_opt, taxon_new_qs) = if let Some(taxon_name) = taxon_name {
        let prefetched_taxon_qid = normalize_taxon_lookup(taxon_name)
            .and_then(|lookup| prefetched_taxa.get(&lookup))
            .map(String::as_str);
        let (mut taxon_qid_opt, mut taxon_new_qs) = repository
            .resolve_or_create_taxon(taxon_name, prefetched_taxon_qid)
            .await?;
        // The index trails Wikidata: a taxon created by the previous batch is
        // linked, not created again.
        if taxon_qid_opt.is_none()
            && let Some(canonical) = lotus_curation::extract_canonical_taxon_name(taxon_name)
        {
            let answer = repository
                .live_items(lotus_curation::property::SCIENTIFIC_NAME, &canonical)
                .await;
            if let Some(qid) = live.record(answer, "taxon name") {
                taxon_qid_opt = Some(qid);
                taxon_new_qs.clear();
            }
        }
        (taxon_qid_opt, taxon_new_qs)
    } else {
        (None, Vec::new())
    };
    let (ref_qid_opt, ref_new_qs) = match normalized_doi {
        Some(doi) => {
            // The index trails Wikidata: a reference created by the previous
            // batch is linked, not created again.
            let prefetched_ref_qid =
                resolve_reference_qid(repository, prefetched_references, doi, &mut live).await;
            resolve_or_create_reference(doi, prefetched_ref_qid.as_deref()).await
        }
        None => (None, Vec::new()),
    };

    let mut resolution = DependencyResolution {
        taxon_qid: taxon_qid_opt,
        reference_qid: ref_qid_opt,
        notes: live.notes,
        ..DependencyResolution::default()
    };

    if !taxon_new_qs.is_empty() {
        resolution.dependency_blocks.push(taxon_new_qs.join("\n"));
    }
    if !ref_new_qs.is_empty() {
        resolution.dependency_blocks.push(ref_new_qs.join("\n"));
    }

    if let Some(taxon_name) = taxon_name
        && resolution.taxon_qid.is_none()
    {
        resolution
            .pending_messages
            .push(curation_pending_taxon(locale, taxon_name));
    }
    if let Some(doi) = normalized_doi.filter(|_| resolution.reference_qid.is_none()) {
        resolution
            .pending_messages
            .push(curation_pending_reference(locale, doi));
    }

    Ok(Some(resolution))
}

/// Check prefetched references first, falling back to live Wikidata for `doi`.
pub(super) async fn resolve_reference_qid(
    repository: &dyn CurationKnowledgeRepository,
    prefetched_references: &HashMap<String, String>,
    doi: &str,
    live: &mut lotus_curation::LiveCheck,
) -> Option<String> {
    if let Some(qid) = prefetched_references.get(doi) {
        return Some(qid.clone());
    }
    let answer = repository
        .live_items(lotus_curation::property::DOI, doi)
        .await;
    live.record(answer, "DOI")
}

/// Resolve a reference QID from batch prefetch or emit `CREATE` `QuickStatements` for it.
pub async fn resolve_or_create_reference(
    doi: &str,
    pre_resolved_qid: Option<&str>,
) -> (Option<String>, Vec<String>) {
    if let Some(qid) = pre_resolved_qid {
        return (Some(qid.into()), Vec::new());
    }

    let mut lines = vec![REFERENCE_STEP_HEADER.to_owned()];
    if let Some(fetched) = fetch_reference_quickstatements(doi).await {
        lines.extend(fetched);
    } else {
        lines.push("CREATE".to_owned());
        lines.push("LAST|P31|Q13442814".to_owned());
        lines.push(format!("LAST|P356|\"{}\"", escape_quickstatements(doi)));
    }
    (None, lines)
}
