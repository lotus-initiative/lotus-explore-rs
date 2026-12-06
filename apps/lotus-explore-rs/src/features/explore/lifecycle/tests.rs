// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `lifecycle`, in their own file.

use super::*;

#[test]
fn stale_token_detection_requires_exact_match() {
    assert!(!is_stale_token(4, 4));
    assert!(is_stale_token(4, 5));
}

#[test]
fn success_actions_emit_rendering_before_result_commit() {
    let actions = success_transition_actions(ExploreAction::ErrorDismissed);
    assert!(matches!(
        actions[0],
        ExploreAction::SearchPhaseChanged(QueryPhase::Rendering)
    ));
    assert!(matches!(actions[1], ExploreAction::ErrorDismissed));
}

#[test]
fn stale_token_is_ignored_on_phase_and_progress() {
    let mut dom = VirtualDom::new(|| rsx! {});
    dom.rebuild_in_place();
    dom.in_scope(ScopeId::ROOT, || {
        let mut explore = Signal::new(ExploreState::default());
        explore.write().lifecycle.search_request_token = 5;
        explore.write().lifecycle.loading = true;
        explore.write().lifecycle.query_phase = QueryPhase::ResolvingTaxon;
        let coordinator = SearchLifecycleCoordinator::new(explore);

        coordinator.on_phase(4, QueryPhase::FetchingResults);
        coordinator.on_progress(4, 123);
        assert_eq!(
            explore.read().lifecycle.query_phase,
            QueryPhase::ResolvingTaxon
        );
        assert_eq!(explore.read().lifecycle.rows_so_far, None);

        coordinator.on_phase(5, QueryPhase::FetchingResults);
        coordinator.on_progress(5, 123);
        assert_eq!(
            explore.read().lifecycle.query_phase,
            QueryPhase::FetchingResults
        );
        assert_eq!(explore.read().lifecycle.rows_so_far, Some(123));
    });
}
