// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
// Generic `R: LotusRepository` trait futures and `on_phase: impl Fn` lack `Send`/`Sync` bounds.
#![expect(
    clippy::future_not_send,
    reason = "generic R: LotusRepository trait futures and on_phase callback are not Send/Sync across .await"
)]

use super::SearchOutcome;
use crate::features::explore::service::{
    fetch_results::FetchResult,
    resolve_reference,
    resolve_structure::{self, StructureResolution},
    resolve_taxon::{self, TaxonResolution},
};
use crate::repositories::hybrid::is_wdqs_fallback_used;
use lotus_explore_core::explore::error::{DomainError, LookupNotice, QueryPhase};
use lotus_explore_core::explore::request::SearchRequest;
use lotus_explore_core::explore::search_metrics::SearchMetrics;
use lotus_explore_core::explore::service::build_query::{
    ResolvedStructure, apply_server_filters, build_sparql_query,
};
use lotus_explore_core::ports::LotusRepository;
use lotus_model::SparqlEndpoint;

pub(super) struct ResultsExecutionPlan {
    taxon_resolution: TaxonResolution,
    structure_resolution: StructureResolution,
    reference_notice: Option<LookupNotice>,
    execution_query: String,
}

impl ResultsExecutionPlan {
    pub(super) fn execution_query(&self) -> &str {
        &self.execution_query
    }

    fn display_query(&self) -> String {
        if is_wdqs_fallback_used() {
            crate::sparql::wdqs_download_query(&self.execution_query).1
        } else {
            self.execution_query.clone()
        }
    }

    pub(super) fn into_download_only_outcome(self) -> SearchOutcome {
        let query = self.display_query();
        self.into_outcome(FetchResult::empty(), query)
    }

    pub(super) fn into_interactive_outcome(self, fetch_result: FetchResult) -> SearchOutcome {
        let query = self.display_query();
        self.into_outcome(fetch_result, query)
    }

    /// The endpoint, warnings and display query are a function of the fallback state
    /// alone, so the two outcomes differ only in what was fetched and which query was
    /// executed: a download-only search must never return an earlier lookup query from
    /// taxon/structure/reference resolution.
    fn into_outcome(self, fetch_result: FetchResult, query: String) -> SearchOutcome {
        let endpoint = if is_wdqs_fallback_used() {
            SparqlEndpoint::Wdqs
        } else {
            SparqlEndpoint::Qlever
        };
        // Preserve taxon and structure notices when WDQS fallback is also active.
        let mut warnings = self.taxon_resolution.warnings;
        warnings.extend(self.structure_resolution.notices);
        warnings.extend(self.reference_notice);
        if is_wdqs_fallback_used() {
            warnings.push(LookupNotice::WdqsFallback);
        }

        SearchOutcome {
            set: fetch_result.set,
            qid: self.taxon_resolution.qid,
            warnings,
            query,
            endpoint,
        }
    }
}

pub(super) async fn build_execution_plan<R: LotusRepository>(
    request: &SearchRequest,
    normalized_smiles: &str,
    repo: &R,
    metrics: &mut SearchMetrics,
    on_phase: &impl Fn(QueryPhase),
) -> Result<ResultsExecutionPlan, DomainError> {
    let taxon = request.criteria().taxon.trim();
    if resolve_taxon::requires_remote_lookup(taxon) {
        on_phase(QueryPhase::ResolvingTaxon);
    }

    let taxon_resolution = resolve_taxon::resolve(taxon, repo, metrics).await?;

    // Names, QIDs, and InChIKeys resolve in every mode so substructure and
    // similarity searches can hand the compound's canonical SMILES to IDSM.
    // Raw SMILES/Molfiles in Exact mode also resolve so an indexed compound can
    // take the fast `VALUES ?c` route; in Substructure/Similarity mode a raw
    // structure goes straight to IDSM without an extra identity round trip or
    // misleading exact-compound notices.
    let structure_resolution = if normalized_smiles.trim().is_empty() {
        StructureResolution {
            resolved: ResolvedStructure::unresolved(""),
            notices: Vec::new(),
        }
    } else if request.criteria().structure_search != lotus_model::SmilesSearchType::Exact
        && !lotus_model::names_a_compound(normalized_smiles.trim())
    {
        resolve_structure::passthrough_structure(normalized_smiles)
    } else {
        on_phase(QueryPhase::ResolvingStructure);
        let resolution = resolve_structure::resolve(normalized_smiles, repo, metrics).await?;
        let trimmed = normalized_smiles.trim();
        if request.criteria().structure_search != lotus_model::SmilesSearchType::Exact
            && (lotus_model::looks_like_reference_qid(trimmed)
                || lotus_model::looks_like_inchikey(trimmed)
                || lotus_model::looks_like_inchikey_skeleton(trimmed))
            && resolution.resolved.structure.eq_ignore_ascii_case(trimmed)
        {
            return Err(DomainError::Validation(
                lotus_explore_core::explore::error::ValidationFault::StructureNotAMolecule,
            ));
        }
        resolution
    };

    // The reference resolves like the taxon, then is written back into a copy of the
    // criteria as the QID it resolved to. The seed binds `?r`, so it must be the
    // item: a DOI is not a QID and `VALUES ?r { wd:10.1002/… }` matches nothing.
    //
    // A copy, because the form renders from the criteria and the field must keep
    // showing the DOI that was typed.
    //
    // `resolve` runs for every non-blank input, the same shape the taxon field uses
    // above. It has to: `resolve` is what refuses input that is neither a QID nor a
    // DOI, and guarding the call with `requires_remote_lookup` skipped the validator
    // for exactly that input, so the constraint was blanked and the reader got an
    // unfiltered result set with nothing saying the reference had been ignored. The
    // guard now only decides whether the phase is worth showing.
    let reference = request.criteria().reference.trim();
    let reference_resolution = if reference.is_empty() {
        resolve_reference::ReferenceResolution {
            qid: None,
            notice: None,
        }
    } else {
        if resolve_reference::requires_remote_lookup(reference) {
            on_phase(QueryPhase::ResolvingReference);
        }
        resolve_reference::resolve(reference, repo, metrics).await?
    };
    let mut criteria = request.criteria().clone();
    criteria
        .reference
        .clone_from(&reference_resolution.qid.unwrap_or_default());

    let sparql_query = build_sparql_query(
        &structure_resolution.resolved,
        &criteria,
        taxon_resolution.qid.as_deref(),
    );
    let execution_query =
        apply_server_filters(&sparql_query, &criteria, crate::clock::current_year());

    Ok(ResultsExecutionPlan {
        taxon_resolution,
        structure_resolution,
        reference_notice: reference_resolution.notice,
        execution_query,
    })
}
