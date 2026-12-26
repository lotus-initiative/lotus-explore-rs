// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `results_pipeline`, in their own file.

#![allow(clippy::expect_used)]

use super::*;
use crate::repositories::mock::MockRepository;
use lotus_explore_core::explore::command::SearchCommand;
use lotus_explore_core::explore::error::ValidationFault;
use lotus_explore_core::explore::request::SearchRequest;
use lotus_model::SearchCriteria;

#[test]
fn download_only_builds_query_without_fetching_results() {
    futures::executor::block_on(async {
        let request = SearchRequest::new(
            SearchCriteria {
                taxon: String::new(),
                structure: String::new(),
                ..SearchCriteria::up_to_year(crate::clock::current_year())
            },
            SearchCommand::StartupDownload,
        );
        let repo = MockRepository::sparql_error("should not fetch rows");
        let mut metrics = SearchMetrics::default();

        let outcome = execute(&request, "", &repo, &mut metrics, |_| {}, |_| {}, true)
            .await
            .expect("download-only should not hit results fetch");

        assert_eq!(outcome.set.row_count(), 0, "expected no entries");
        assert_eq!(outcome.set.row_count(), 0, "nothing was fetched");
        assert!(outcome.query.contains("SELECT"));
    });
}

#[test]
fn a_reference_that_is_not_an_identifier_is_refused_not_dropped() {
    // `resolve_reference::resolve` raises `ReferenceNotAnIdentifier` for input that is
    // neither a QID nor a DOI, and its own test says the point is "the reader is told
    // the accepted forms rather than having the constraint dropped in silence". The
    // pipeline did not do that: it wrapped the call in `requires_remote_lookup`, which
    // is false for exactly this input, so the validator never ran and the reference was
    // blanked. The reader got every compound that matched the rest of their search and
    // no indication the reference field had been ignored.
    //
    // The taxon field one function above has the right shape already -- `resolve` is
    // called unconditionally and the guard only decides whether to show a phase.
    for input in ["Gentiana lutea", "10.10/x", "Anti-inflammatory activity"] {
        futures::executor::block_on(async {
            let request = SearchRequest::new(
                SearchCriteria {
                    taxon: String::new(),
                    structure: String::new(),
                    reference: input.to_string(),
                    ..SearchCriteria::up_to_year(crate::clock::current_year())
                },
                SearchCommand::Interactive,
            );
            let repo = MockRepository::sparql_only(Vec::new());
            let mut metrics = SearchMetrics::default();

            let outcome = execute(&request, "", &repo, &mut metrics, |_| {}, |_| {}, false).await;

            assert!(
                matches!(
                    outcome,
                    Err(DomainError::Validation(
                        ValidationFault::ReferenceNotAnIdentifier { .. }
                    ))
                ),
                "{input:?} should be refused rather than silently dropped, got {outcome:?}"
            );
        });
    }
}

#[test]
fn an_empty_reference_stays_a_no_constraint_and_asks_nothing() {
    // The other half of the same guard: a blank field must not cost a query, which is
    // what `requires_remote_lookup` was there for.
    futures::executor::block_on(async {
        let request = SearchRequest::new(
            SearchCriteria {
                taxon: String::new(),
                structure: String::new(),
                reference: "   ".to_string(),
                ..SearchCriteria::up_to_year(crate::clock::current_year())
            },
            SearchCommand::Interactive,
        );
        let repo = MockRepository::sparql_only(
            b"compound,compoundLabel,taxon,ref_qid\nQ1,One,Q10,Q20\n".to_vec(),
        );
        let mut metrics = SearchMetrics::default();

        let outcome = execute(&request, "", &repo, &mut metrics, |_| {}, |_| {}, false)
            .await
            .expect("a blank reference is not a constraint");

        assert_eq!(outcome.set.row_count(), 1);
        assert!(
            !outcome.query.contains("VALUES ?r"),
            "a blank reference must bind nothing: {}",
            outcome.query
        );
    });
}

#[test]
fn interactive_pipeline_fetches_rows_and_counts() {
    futures::executor::block_on(async {
        let request = SearchRequest::new(
            SearchCriteria {
                taxon: String::new(),
                structure: String::new(),
                ..SearchCriteria::up_to_year(crate::clock::current_year())
            },
            SearchCommand::Interactive,
        );
        let repo = MockRepository::sparql_only(
            b"compound,compoundLabel,taxon,ref_qid\nQ1,One,Q10,Q20\nQ2,Two,Q11,Q21\n".to_vec(),
        );
        let mut metrics = SearchMetrics::default();

        let outcome = execute(&request, "", &repo, &mut metrics, |_| {}, |_| {}, false)
            .await
            .expect("interactive pipeline should fetch results");

        assert_eq!(outcome.set.row_count(), 2);
        assert_eq!(
            outcome.set.stats().n_entries,
            2,
            "the set carries the count"
        );
        assert_eq!(outcome.set.stats().n_entries_unique, 2);
    });
}

#[test]
fn substructure_smiles_with_wildcard_skips_identity_lookup_and_omits_biota_closure() {
    use lotus_explore_core::explore::error::LookupNotice;
    use lotus_explore_core::graph::NETWORK_STARTERS;
    use std::cell::RefCell;

    let indole = NETWORK_STARTERS
        .iter()
        .find(|s| s.id == "indole_substructure")
        .expect("indole_substructure starter");
    let criteria = indole.to_criteria(crate::clock::current_year());
    let normalized = criteria.structure.clone();

    futures::executor::block_on(async {
        let dl_request = SearchRequest::new(criteria.clone(), SearchCommand::StartupDownload);
        let dl_repo = MockRepository::sparql_error("identity lookup must not run");
        let mut dl_metrics = SearchMetrics::default();
        let dl_outcome = execute(
            &dl_request,
            &normalized,
            &dl_repo,
            &mut dl_metrics,
            |_| {},
            |_| {},
            true,
        )
        .await
        .expect("substructure raw SMILES must not hit network during planning");
        assert!(dl_outcome.query.contains("?c p:P703 ?statement_id ."));
        assert!(!dl_outcome.query.contains("OPTIONAL {\n    ?c p:P703"));
        assert!(!dl_outcome.query.contains("Q2382443") && !dl_outcome.query.contains("P171*"));

        let request = SearchRequest::new(criteria, SearchCommand::Interactive);
        let repo = MockRepository::sparql_only(
            b"compound,compoundLabel,taxon,ref_qid\nQ319541,1H-indole,Q158572,Q20\n".to_vec(),
        );
        let phases = RefCell::new(Vec::new());
        let mut metrics = SearchMetrics::default();

        let outcome = execute(
            &request,
            &normalized,
            &repo,
            &mut metrics,
            |phase| phases.borrow_mut().push(phase),
            |_| {},
            false,
        )
        .await
        .expect("interactive substructure search succeeds");

        assert!(
            !phases.borrow().contains(&QueryPhase::ResolvingStructure),
            "raw SMILES substructure search must skip ResolvingStructure phase: {:?}",
            phases.borrow()
        );
        assert!(
            !outcome.warnings.iter().any(|n| matches!(
                n,
                LookupNotice::CompoundResolved { .. } | LookupNotice::AmbiguousCompound { .. }
            )),
            "must not emit CompoundResolved/AmbiguousCompound notices: {:?}",
            outcome.warnings
        );
        assert!(outcome.query.contains("?c p:P703 ?statement_id ."));
        assert!(!outcome.query.contains("Q2382443") && !outcome.query.contains("P171*"));
    });
}

#[test]
fn download_only_ignores_lookup_wdqs_query_and_rewrites_results_query() {
    use crate::repositories::hybrid::{reset_wdqs_fallback_flag, seed_wdqs_fallback_for_test};

    reset_wdqs_fallback_flag();
    seed_wdqs_fallback_for_test(&lotus_query::taxon_lookup_query("Gentiana lutea"));

    futures::executor::block_on(async {
        let request = SearchRequest::new(
            SearchCriteria {
                taxon: "Q158572".to_string(),
                structure: String::new(),
                ..SearchCriteria::up_to_year(crate::clock::current_year())
            },
            SearchCommand::StartupDownload,
        );
        let repo = MockRepository::sparql_error("download-only must not execute results fetch");
        let mut metrics = SearchMetrics::default();

        let outcome = execute(&request, "", &repo, &mut metrics, |_| {}, |_| {}, true)
            .await
            .expect("download-only planning succeeds");
        assert!(
            outcome.query.contains("P703"),
            "download-only must never return a taxon lookup query: {}",
            outcome.query
        );
        assert!(
            !outcome.query.contains("?taxon ?taxon_name"),
            "download-only returned lookup query: {}",
            outcome.query
        );
    });
    reset_wdqs_fallback_flag();
}

#[test]
fn interactive_ignores_lookup_wdqs_query_and_rewrites_results_query() {
    use crate::repositories::hybrid::{reset_wdqs_fallback_flag, seed_wdqs_fallback_for_test};

    reset_wdqs_fallback_flag();

    futures::executor::block_on(async {
        let request = SearchRequest::new(
            SearchCriteria {
                taxon: "Q158572".to_string(),
                structure: String::new(),
                ..SearchCriteria::up_to_year(crate::clock::current_year())
            },
            SearchCommand::Interactive,
        );
        let repo = MockRepository::sparql_only(
            b"compound,compoundLabel,taxon,ref_qid\nQ1,Gentiopicroside,Q158572,Q20\n".to_vec(),
        );
        let mut metrics = SearchMetrics::default();

        let plan = plan::build_execution_plan(&request, "", &repo, &mut metrics, &|_| {})
            .await
            .expect("interactive planning succeeds");
        seed_wdqs_fallback_for_test(&lotus_query::taxon_lookup_query("Gentiana lutea"));
        let outcome = plan.into_interactive_outcome(fetch_results::FetchResult::empty());
        assert!(
            outcome.query.contains("P703"),
            "interactive outcome must never return a taxon lookup query: {}",
            outcome.query
        );
        assert!(
            outcome
                .query
                .contains("SERVICE <https://query-scholarly-next.wikidata.org/sparql>"),
            "interactive outcome must rewrite the results query for WDQS: {}",
            outcome.query
        );
        assert!(
            !outcome.query.contains("?taxon ?taxon_name"),
            "interactive outcome returned lookup query: {}",
            outcome.query
        );
    });
    reset_wdqs_fallback_flag();
}

#[test]
fn non_exact_structureless_qid_inchikey_or_skeleton_fails_instead_of_querying_sachem() {
    use crate::features::explore::structure_cache;

    let no_smiles = b"compound_qid,compound_label,canonical_smiles\n18216,aspirin,\n".to_vec();
    for input in [
        "Q18216",
        "BSYNRYMUTXBXSQ-UHFFFAOYSA-N",
        "BCNOPSFIHKUVWY",
        "Aspirin",
    ] {
        structure_cache::clear();
        futures::executor::block_on(async {
            let request = SearchRequest::new(
                SearchCriteria {
                    taxon: String::new(),
                    structure: input.to_string(),
                    structure_search: lotus_model::SmilesSearchType::Similarity,
                    ..SearchCriteria::up_to_year(crate::clock::current_year())
                },
                SearchCommand::Interactive,
            );
            let repo = MockRepository::sparql_only(no_smiles.clone());
            let mut metrics = SearchMetrics::default();
            let outcome =
                execute(&request, input, &repo, &mut metrics, |_| {}, |_| {}, false).await;
            assert!(
                matches!(
                    outcome,
                    Err(DomainError::Validation(
                        ValidationFault::StructureNotAMolecule
                    ))
                ),
                "input={input} must fail before Sachem, got {outcome:?}"
            );
        });
    }
}
