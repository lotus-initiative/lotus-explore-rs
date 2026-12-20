// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
// `do_search` captures Dioxus `Signal`s, `SearchTaskController` (`Rc<RefCell<..>>`),
// and `LotusRepository` futures across `.await`, which are not `Send`.
#![expect(
    clippy::future_not_send,
    reason = "orchestrates SearchTaskController (Rc<RefCell<..>>), Dioxus Signals, and !Send LotusRepository futures across .await"
)]

use super::controller::SearchTaskController;
use crate::features::explore::executor::do_search;
use crate::features::explore::lifecycle::{ErrorHandlingOutcome, SearchLifecycleCoordinator};
use crate::features::explore::search_state::dispatch_explore_action;
use crate::repositories::hybrid::reset_wdqs_fallback_flag;
use crate::services::search_telemetry as telemetry;
use dioxus::prelude::*;
use lotus_explore_core::explore::actions::ExploreAction;
use lotus_explore_core::explore::command::SearchCommand;
use lotus_explore_core::explore::error::DomainError;
use lotus_explore_core::explore::outcome::SearchOutcome;
use lotus_explore_core::explore::request::SearchRequest;
use lotus_explore_core::explore::search_state::ExploreState;
use lotus_explore_core::explore::service::finalize;
use lotus_explore_core::ports::LotusRepository;
use lotus_model::SearchCriteria;
use std::time::Duration;

const MAX_RETRIES: u32 = 3;

#[cfg(not(test))]
struct RunFinishGuard {
    controller: SearchTaskController,
    run_id: u64,
}

#[cfg(test)]
pub(super) struct RunFinishGuard {
    pub(super) controller: SearchTaskController,
    pub(super) run_id: u64,
}

impl Drop for RunFinishGuard {
    fn drop(&mut self) {
        self.controller.finish(self.run_id);
    }
}

/// Validate input, dispatch `SearchRequested`, then spawn `do_search`.
// `task_controller` is a cheap `Rc<RefCell<…>>` handle consumed as part of
// the argument bundle (callers hold it by `Clone` and pass it down, matching
// the responder-store style); `replace_in_flight` needs only `&self` but the
// callee does not outlive the caller's borrow, so by-value is the fit here.
#[expect(
    clippy::needless_pass_by_value,
    reason = "task_controller is a cheap Rc handle passed by value across callers"
)]
pub fn start_search<R: LotusRepository>(
    criteria: Signal<SearchCriteria>,
    command: SearchCommand,
    explore: Signal<ExploreState>,
    task_controller: SearchTaskController,
    repo: R,
) {
    let request = match prepare_search_request(criteria, command) {
        Ok(request) => request,
        Err(error) => {
            task_controller.cancel_in_flight();
            dispatch_explore_action(explore, ExploreAction::SearchFailed { error, query: None });
            return;
        }
    };

    let Some(run_id) = task_controller.try_begin(request.criteria(), request.command()) else {
        telemetry::search_duplicate_suppressed();
        return;
    };
    reset_wdqs_fallback_flag();
    let request = dispatch_search_request(explore, request);
    let coordinator = SearchLifecycleCoordinator::new(explore);
    let completion_controller = task_controller.clone();
    // Spawn on `ScopeId::ROOT` so navigating between `/search` and `/network`
    // while a query is in flight never silently cancels the task and strands
    // `loading == true` / `active == Some(...)`.
    let task = dioxus_core::spawn_forever(async move {
        let _finish_guard = RunFinishGuard {
            controller: completion_controller,
            run_id,
        };
        execute_search_with_retries(request, repo, coordinator).await;
    });
    task_controller.replace_in_flight(task);
}

fn prepare_search_request(
    criteria: Signal<SearchCriteria>,
    command: SearchCommand,
) -> Result<SearchRequest, DomainError> {
    let request = SearchRequest::new(criteria.peek().clone(), command);
    validate_search_criteria(request.criteria())?;
    Ok(request)
}

fn dispatch_search_request(explore: Signal<ExploreState>, request: SearchRequest) -> SearchRequest {
    dispatch_explore_action(explore, request.as_action());
    request.with_request_token(explore.peek().lifecycle.search_request_token)
}

async fn execute_search_with_retries<R: LotusRepository>(
    request: SearchRequest,
    repo: R,
    coordinator: SearchLifecycleCoordinator,
) {
    let mut attempt_count = 0u32;
    let request_token = request.request_token();
    loop {
        match do_search(
            &request,
            repo.clone(),
            |phase| coordinator.on_phase(request_token, phase),
            |rows| coordinator.on_progress(request_token, rows),
        )
        .await
        {
            Ok(outcome) => {
                handle_search_success(&request, outcome, attempt_count, &coordinator);
                break;
            }
            Err(error) => {
                if !handle_search_error(&request, error, attempt_count, &coordinator).await {
                    break;
                }
                attempt_count = attempt_count.saturating_add(1);
            }
        }
    }
}

fn handle_search_success(
    request: &SearchRequest,
    outcome: SearchOutcome,
    attempt_count: u32,
    coordinator: &SearchLifecycleCoordinator,
) {
    if attempt_count > 0 {
        telemetry::search_success_after_retries(attempt_count);
    }
    coordinator.on_success(request, build_search_succeeded_action(request, outcome));
}

async fn handle_search_error(
    request: &SearchRequest,
    error: DomainError,
    attempt_count: u32,
    coordinator: &SearchLifecycleCoordinator,
) -> bool {
    match coordinator.on_error(request, error, attempt_count, MAX_RETRIES) {
        ErrorHandlingOutcome::RetryScheduled { backoff } => {
            delay_for(backoff).await;
            true
        }
        ErrorHandlingOutcome::Finalized => false,
    }
}

#[cfg(not(test))]
fn validate_search_criteria(criteria: &SearchCriteria) -> Result<(), DomainError> {
    lotus_explore_core::explore::form_validation::validate_dispatch_criteria(
        criteria,
        crate::clock::current_year(),
    )
    .map_err(DomainError::Validation)
}

#[cfg(test)]
pub(super) fn validate_search_criteria(criteria: &SearchCriteria) -> Result<(), DomainError> {
    lotus_explore_core::explore::form_validation::validate_dispatch_criteria(
        criteria,
        crate::clock::current_year(),
    )
    .map_err(DomainError::Validation)
}

#[cfg(not(test))]
fn build_search_succeeded_action(request: &SearchRequest, outcome: SearchOutcome) -> ExploreAction {
    build_search_succeeded_action_inner(request, outcome)
}

#[cfg(test)]
pub(super) fn build_search_succeeded_action(
    request: &SearchRequest,
    outcome: SearchOutcome,
) -> ExploreAction {
    build_search_succeeded_action_inner(request, outcome)
}

fn build_search_succeeded_action_inner(
    request: &SearchRequest,
    outcome: SearchOutcome,
) -> ExploreAction {
    let SearchOutcome {
        set,
        qid,
        warnings,
        query,
        endpoint,
    } = outcome;

    let now = crate::clock::now_iso8601();
    let meta = finalize::finalize(finalize::FinalizeInputs {
        criteria: request.criteria(),
        qid: qid.as_deref(),
        set: &set,
        direct_download_mode: request.direct_download(),
        endpoint,
        sparql_query: (!query.trim().is_empty()).then_some(query.as_str()),
        year: crate::clock::current_year(),
        now: &now,
    });

    ExploreAction::SearchSucceeded {
        set,
        qid,
        warnings,
        query,
        query_hash: meta.query_hash,
        result_hash: meta.result_hash,
        metadata_json: meta.metadata_json,
        endpoint,
    }
}

async fn delay_for(backoff: Duration) {
    if backoff.is_zero() {
        return;
    }

    lotus_search::reqwest_client::sleep_wall_clock(backoff).await;
}
