// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
// Generic `R: LotusRepository` trait futures and phase callbacks lack `Send`/`Sync` bounds.
#![expect(
    clippy::future_not_send,
    reason = "generic R: LotusRepository trait futures and phase callbacks are not Send/Sync across .await"
)]
//! Structure resolution — maps whatever is in the structure field to the
//! compound it names and the structure the search service will be given.
//!
//! The counterpart to [`super::resolve_taxon`]: inputs such as
//! `amarogentina` resolve through compound lookup just as taxon names do.
//!
//! ## Everything is resolved, then the mode decides
//!
//! Resolution runs first, for **every** input kind, because the exact mode needs a
//! QID and a structure is not one.
//!
//! | Typed | Resolved by | Round trips |
//! | --- | --- | --- |
//! | a QID, `Q23118` | [`compound_by_qid_query`] | 1 — a `VALUES`, nothing to match |
//! | an `InChIKey` | [`compound_inchikey_query`] (`P235`) | 1 |
//! | its first block, `BSYNRYMUTXBXSQ` | [`compound_inchikey_skeleton_query`] — every stereoisomer | 1 |
//! | a name | [`compound_label_query`], then [`compound_alias_query`] | 1 or 2 |
//! | a SMILES or molfile | [`structure_compound_lookup_query`] | 1 — the service, at a cutoff of 1 |
//!
//! This module hands back a [`ResolvedStructure`] and stops; `crate::explore::service::build_query`
//! picks the route from the mode. A compound the reader named is searched by
//! identity — no service, no index load — and the two broader modes go to the
//! service with that compound's own canonical SMILES.
//!
//! ## The guard
//!
//! A SMILES must never be silently replaced by a same-spelled Wikidata item, so
//! [`lotus_model::could_be_a_compound_name`] decides what may be sent to the name
//! lookup at all. It is the reason `CC` and `CCC` stay structures, and where the
//! cost of that decision is written down: `ATP`, `GDP` and `NAD` are real compound
//! names it refuses.
//!
//! ## Why a name that misses is an error, and a structure is not
//!
//! A name, an `InChIKey` or a QID is a claim about *which* compound is meant, and
//! there is nothing to guess at when it matches nothing. Searching for a structure
//! literally spelled `aspirin` would return a confusingly empty result instead of
//! saying the name is unknown. A structure is not a claim at all, so a structure
//! Wikidata has no compound for is not a miss: it is a good structure absent from
//! the database, and searching it is what the reader asked for.
//!
//! [`compound_by_qid_query`]: lotus_query::compound_by_qid_query
//! [`compound_inchikey_query`]: lotus_query::compound_inchikey_query
//! [`compound_inchikey_skeleton_query`]: lotus_query::compound_inchikey_skeleton_query
//! [`compound_label_query`]: lotus_query::compound_label_query
//! [`compound_alias_query`]: lotus_query::compound_alias_query
//! [`structure_compound_lookup_query`]: lotus_query::structure_compound_lookup_query

use crate::features::explore::structure_cache::{self, CachedCompound};
use crate::perf;
use lotus_explore_core::explore::error::{
    DomainError, LookupNotice, ParseFault, QueryStage, ValidationFault,
};
use lotus_explore_core::explore::search_metrics::SearchMetrics;
use lotus_explore_core::explore::service::build_query::ResolvedStructure;
use lotus_explore_core::ports::LotusRepository;
use lotus_model::{
    looks_like_inchikey, looks_like_inchikey_skeleton, looks_like_reference_qid, names_a_compound,
};
use lotus_query::STRUCTURE_LOOKUP_LIMIT;

/// What the structure field resolved to, plus whatever is worth telling the
/// reader about how it got there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureResolution {
    pub resolved: ResolvedStructure,
    pub notices: Vec<LookupNotice>,
}

/// Normalize a raw structure (SMILES or Molfile) without hitting the endpoint for
/// compound-identity lookup, preserving local notices such as [`LookupNotice::SaltOrMixture`].
///
/// Used when the search mode is `Substructure` or `Similarity` and the input
/// is already a structure (`!names_a_compound`), where an extra cutoff-1.0
/// identity query adds an unnecessary IDSM round trip and emits misleading
/// exact-compound notices.
#[must_use]
pub fn passthrough_structure(input: &str) -> StructureResolution {
    let normalized = lotus_model::normalize_structure(input);
    if normalized.trim().is_empty() {
        return StructureResolution {
            resolved: ResolvedStructure::unresolved(""),
            notices: Vec::new(),
        };
    }
    StructureResolution {
        resolved: ResolvedStructure::unresolved(&normalized),
        notices: structure_notices(None, &normalized, false),
    }
}

/// Resolve the structure field.
///
/// Everything is resolved to a Wikidata compound first, including a structure,
/// because the exact route needs a QID and a structure is not one.
///
/// Fails only on input *claiming* to name a compound and matching nothing: a QID,
/// an `InChIKey` or a plausible name. A structure with no Wikidata compound is not
/// a failure, so no search that worked before can stop working.
pub async fn resolve<R: LotusRepository>(
    input: &str,
    repo: &R,
    metrics: &mut SearchMetrics,
) -> Result<StructureResolution, DomainError> {
    let normalized = lotus_model::normalize_structure(input);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return Ok(StructureResolution {
            resolved: ResolvedStructure::unresolved(""),
            notices: Vec::new(),
        });
    }

    // Both remembered outcomes short-circuit: a hit from the cache, a miss from it
    // too. Only `Unknown` means "ask the endpoint".
    let claims_a_compound = names_a_compound(trimmed);
    let canonical_input = if claims_a_compound {
        trimmed
    } else {
        normalized.as_str()
    };
    match structure_cache::lookup(canonical_input) {
        structure_cache::Cached::Unknown => {}
        cached => return from_cached(canonical_input, cached, claims_a_compound),
    }

    let found = lookup(canonical_input, claims_a_compound, repo, metrics).await?;
    // Remembered either way, so a repeat search does not repeat the lookup; the
    // miss is the one worth remembering, being the one a reader most likely
    // retypes.
    structure_cache::store(canonical_input, found.clone());

    match found {
        Some(cached) => Ok(StructureResolution {
            resolved: to_resolved(canonical_input, &cached, claims_a_compound),
            notices: structure_notices(Some(&cached), canonical_input, claims_a_compound),
        }),
        // A name, an `InChIKey` or a QID matching nothing: a claim about a
        // compound that does not exist. Refused like an unknown taxon name.
        None if claims_a_compound => {
            Err(DomainError::Validation(ValidationFault::CompoundNotFound {
                input: canonical_input.to_owned(),
            }))
        }
        // A structure with no Wikidata compound. Not a miss: a good structure
        // absent from the database. Nothing in a structure is a claim that
        // can turn out wrong.
        None => Ok(StructureResolution {
            resolved: ResolvedStructure::unresolved(canonical_input),
            notices: structure_notices(None, canonical_input, claims_a_compound),
        }),
    }
}

/// The compound and the structure to search, given what was matched.
fn to_resolved(input: &str, cached: &CachedCompound, claims_a_compound: bool) -> ResolvedStructure {
    let kept = if claims_a_compound {
        cached.all_qids.len()
    } else {
        STRUCTURE_LOOKUP_LIMIT
    };
    ResolvedStructure {
        compound: Some(cached.qid.clone()),
        // Every match, not just the one named above. See `ResolvedStructure`.
        compounds: if cached.all_qids.is_empty() {
            vec![cached.qid.clone()]
        } else {
            cached.all_qids.iter().take(kept).cloned().collect()
        },
        // When the reader typed a compound name, QID, or InChIKey, use its
        // canonical SMILES for substructure/similarity searches. When the
        // reader supplied a SMILES/Molfile directly, keep their exact input so
        // an ambiguous cutoff-1 lookup never substitutes another isomer's SMILES.
        structure: if claims_a_compound && !cached.canonical_smiles.is_empty() {
            cached.canonical_smiles.clone()
        } else {
            input.to_owned()
        },
    }
}

/// Rebuild a resolution from the cache.
///
/// A remembered miss raises the same error a first-time miss does; handing the
/// input back as a structure instead would make the second search of a typo
/// return something while the first refused it -- the "notice changes when you
/// search again" failure the taxon cache was written to avoid.
fn from_cached(
    input: &str,
    entry: structure_cache::Cached,
    claims_a_compound: bool,
) -> Result<StructureResolution, DomainError> {
    match entry {
        structure_cache::Cached::Resolved(cached) => Ok(StructureResolution {
            resolved: to_resolved(input, &cached, claims_a_compound),
            notices: structure_notices(Some(&cached), input, claims_a_compound),
        }),
        structure_cache::Cached::Unresolved | structure_cache::Cached::Unknown => {
            if claims_a_compound {
                Err(DomainError::Validation(ValidationFault::CompoundNotFound {
                    input: input.to_owned(),
                }))
            } else {
                Ok(StructureResolution {
                    resolved: ResolvedStructure::unresolved(input),
                    notices: structure_notices(None, input, claims_a_compound),
                })
            }
        }
    }
}

fn structure_notices(
    cached: Option<&CachedCompound>,
    input: &str,
    claims_a_compound: bool,
) -> Vec<LookupNotice> {
    let mut notices = match cached {
        // A structure names no one compound, so every match is searched.
        Some(cached) if !claims_a_compound && cached.all_qids.len() > 1 => {
            vec![LookupNotice::StructureMatches {
                searched: cached.all_qids.len().min(STRUCTURE_LOOKUP_LIMIT),
                capped: cached.all_qids.len() > STRUCTURE_LOOKUP_LIMIT,
                candidates: cached.candidates.clone(),
            }]
        }
        Some(cached) => to_notices(cached),
        None => Vec::new(),
    };
    if !claims_a_compound
        && !lotus_model::classify_structure(input).is_molfile()
        && input.contains('.')
    {
        notices.push(LookupNotice::SaltOrMixture);
    }
    notices
}

fn to_notices(cached: &CachedCompound) -> Vec<LookupNotice> {
    cached
        .notices()
        .into_iter()
        .map(|notice| match notice {
            structure_cache::CompoundNotice::Resolved {
                chosen_label,
                chosen_qid,
            } => LookupNotice::CompoundResolved {
                chosen_label,
                chosen_qid,
            },
            structure_cache::CompoundNotice::Ambiguous {
                chosen_name,
                chosen_qid,
                candidates,
            } => LookupNotice::AmbiguousCompound {
                chosen_name,
                chosen_qid,
                candidates,
            },
        })
        .collect()
}

/// Run the lookup this input calls for.
///
/// One route per input kind. An `InChIKey` names one compound by construction and
/// a QID names one outright, so if neither is known a name lookup will not find
/// what the reader meant. A name is the only kind that can be wrong in a way
/// another kind would catch, so it is the only one that falls through — label
/// first, then alias, because a label is the item's preferred name and so the
/// one a reader meant.
///
/// A structure is asked of the structure service instead: "is this a compound
/// you have?" is the one question that identifies it, and at a cutoff of 1.0 the
/// narrowest one with an answer.
async fn lookup<R: LotusRepository>(
    input: &str,
    names_a_compound: bool,
    repo: &R,
    metrics: &mut SearchMetrics,
) -> Result<Option<CachedCompound>, DomainError> {
    let queries = if !names_a_compound {
        vec![lotus_query::structure_compound_lookup_query(input)]
    } else if looks_like_reference_qid(input) {
        vec![lotus_query::compound_by_qid_query(input)]
    } else if looks_like_inchikey(input) {
        vec![lotus_query::compound_inchikey_query(input)]
    } else if looks_like_inchikey_skeleton(input) {
        vec![lotus_query::compound_inchikey_skeleton_query(input)]
    } else {
        vec![
            lotus_query::compound_label_query(input),
            lotus_query::compound_alias_query(input),
        ]
    };

    for query in queries {
        let matches = run(&query, repo, metrics).await?;
        if !matches.is_empty() {
            return Ok(structure_cache::pick(&matches));
        }
    }
    Ok(None)
}

async fn run<R: LotusRepository>(
    query: &str,
    repo: &R,
    metrics: &mut SearchMetrics,
) -> Result<Vec<lotus_query::CompoundMatch>, DomainError> {
    let timer = perf::Timer::start("LOTUS:structure_resolution");
    let csv = repo
        .sparql_body(query)
        .await
        .map_err(|error| DomainError::Transport {
            stage: QueryStage::StructureSearch,
            source: error,
        })?;

    let elapsed = timer.end();
    metrics.add_network(elapsed);

    lotus_query::parse_compound_lookup_csv(csv.as_ref()).map_err(|e| {
        DomainError::Parse(ParseFault::CompoundCsv {
            details: e.to_string(),
        })
    })
}

#[cfg(test)]
#[path = "resolve_structure/tests.rs"]
mod tests;
