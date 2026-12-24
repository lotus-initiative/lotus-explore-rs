// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![expect(
    clippy::future_not_send,
    reason = "the resolver runs inside the search future, which holds a Dioxus Signal"
)]
//! Reference resolution — turns a QID or a DOI into the Wikidata item to constrain
//! the search by.
//!
//! The third and smallest of the three resolutions. A reference's only usable
//! field is its title, which is prose — and matching prose against several hundred
//! thousand references has no useful answer, since a great many titles are the same
//! three words.
//!
//! What it does have is two identifiers that each name exactly one item, both
//! recognised by shape before any request is made:
//!
//! | Typed | Lookup |
//! | --- | --- |
//! | `Q23118` | [`reference_by_qid_query`] — a `VALUES`, nothing to match |
//! | `10.1002/andp.18280880206` | [`reference_by_doi_query`] — `P356`, uppercased |
//!
//! Anything else is refused rather than guessed at. There is no third route to
//! try, and a search silently ignoring a mistyped reference is the failure this
//! avoids.
//!
//! [`reference_by_qid_query`]: lotus_query::reference_by_qid_query
//! [`reference_by_doi_query`]: lotus_query::reference_by_doi_query

use lotus_explore_core::explore::error::{
    DomainError, LookupNotice, ParseFault, QueryStage, ValidationFault,
};
use lotus_explore_core::explore::search_metrics::SearchMetrics;
use lotus_explore_core::ports::LotusRepository;
use lotus_model::{looks_like_doi, looks_like_reference_qid};
use lotus_query::ReferenceMatch;

/// A resolved reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceResolution {
    /// The Wikidata item, or `None` when the field was left empty.
    ///
    /// `None` means "no constraint", not "not found": a reference matching nothing
    /// is an error, not an absent filter.
    pub qid: Option<String>,
    /// Said when several items carry the DOI.
    pub notice: Option<LookupNotice>,
}

/// Whether this field is worth a round trip at all.
///
/// False for an empty field, so a search not mentioning a reference does not pay
/// for one. Both recognised shapes do pay: a QID is confirmed to exist, and a DOI
/// is a lookup in its own right.
#[must_use]
pub fn requires_remote_lookup(reference: &str) -> bool {
    let trimmed = reference.trim();
    !trimmed.is_empty() && (looks_like_reference_qid(trimmed) || looks_like_doi(trimmed))
}

/// Resolve the reference field.
///
/// # Errors
/// Returns [`DomainError::Validation`] with
/// [`ValidationFault::ReferenceNotAnIdentifier`] for input that is neither a QID
/// nor a DOI, and [`ValidationFault::ReferenceNotFound`] for one that is and that
/// Wikidata does not have. A transport failure is a [`DomainError::Transport`],
/// reported rather than swallowed.
pub async fn resolve<R: LotusRepository>(
    reference: &str,
    repo: &R,
    metrics: &mut SearchMetrics,
) -> Result<ReferenceResolution, DomainError> {
    let trimmed = reference.trim();
    if trimmed.is_empty() {
        return Ok(ReferenceResolution {
            qid: None,
            notice: None,
        });
    }

    let query = if looks_like_reference_qid(trimmed) {
        lotus_query::reference_by_qid_query(trimmed)
    } else if looks_like_doi(trimmed) {
        lotus_query::reference_by_doi_query(trimmed)
    } else {
        // Nothing else identifies a reference, so there is nothing to look up.
        // Saying so beats quietly dropping the constraint.
        return Err(DomainError::Validation(
            ValidationFault::ReferenceNotAnIdentifier {
                input: reference.to_owned(),
            },
        ));
    };

    // The lowest QID, so the choice does not depend on the order of the rows.
    let mut candidates: Vec<String> = run(&query, repo, metrics)
        .await?
        .into_iter()
        .map(|found| found.qid)
        .collect();
    candidates.sort_by_key(|qid| lotus_model::qid_number(qid));
    candidates.dedup();
    let Some(qid) = candidates.first().cloned() else {
        return Err(DomainError::Validation(
            ValidationFault::ReferenceNotFound {
                input: reference.to_owned(),
            },
        ));
    };
    Ok(ReferenceResolution {
        notice: (candidates.len() > 1).then(|| LookupNotice::AmbiguousReference {
            chosen_qid: qid.clone(),
            candidates,
        }),
        qid: Some(qid),
    })
}

async fn run<R: LotusRepository>(
    query: &str,
    repo: &R,
    metrics: &mut SearchMetrics,
) -> Result<Vec<ReferenceMatch>, DomainError> {
    let timer = crate::perf::Timer::start("LOTUS:reference_resolution");
    let result = repo.sparql_body(query).await;
    let elapsed = timer.end();
    metrics.add_network(elapsed);
    let csv = result.map_err(|source| DomainError::Transport {
        stage: QueryStage::ReferenceSearch,
        source,
    })?;
    let parsed = lotus_query::parse_reference_lookup_csv(&csv).map_err(|error| {
        DomainError::Parse(ParseFault::ReferenceCsv {
            details: error.to_string(),
        })
    })?;

    // An empty result is a legitimate answer and `resolve` turns it into "not
    // found"; reading it as a transport failure would tell the reader to retry
    // instead of correcting the DOI.
    Ok(parsed)
}

#[cfg(test)]
#[path = "resolve_reference/tests.rs"]
mod tests;
