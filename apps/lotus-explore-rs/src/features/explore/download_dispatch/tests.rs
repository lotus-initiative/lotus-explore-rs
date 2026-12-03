// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `VirtualDom` integration tests for `use_startup_effect` and `use_download_dispatch_effect`.

use super::*;
use crate::app_state::{AppState, DownloadState, MetricsState};
use crate::download::DownloadError;
use crate::features::explore::orchestrator::SearchTaskController;
use lotus_explore_core::explore::error::{DomainError, ValidationFault};
use lotus_explore_core::explore::search_state::ExploreState;
use lotus_model::SearchCriteria;
use lotus_query::ExportFormat;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

type BodyResult = Result<lotus_search::ResponseBody, lotus_explore_core::ports::RepositoryError>;

#[derive(Clone)]
struct ScriptedRepo {
    body: Arc<Mutex<Option<BodyResult>>>,
}

impl PartialEq for ScriptedRepo {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.body, &other.body)
    }
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "LotusRepository is an AFIT: the `async fn` spelling is fixed by the trait"
)]
impl lotus_explore_core::ports::LotusRepository for ScriptedRepo {
    async fn api_search(
        &self,
        _criteria: &SearchCriteria,
        _limit: usize,
        _include_counts: bool,
    ) -> Option<
        Result<
            lotus_explore_core::api::dto::SearchResponse,
            lotus_explore_core::ports::RepositoryError,
        >,
    > {
        None
    }

    async fn sparql_body(
        &self,
        _query: &str,
    ) -> Result<lotus_search::ResponseBody, lotus_explore_core::ports::RepositoryError> {
        self.body
            .lock()
            .ok()
            .and_then(|mut guard| guard.take())
            .unwrap_or_else(|| {
                Ok(lotus_search::ResponseBody::from_static(
                    b"compound,taxon\nQ1,Q2\n",
                ))
            })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl crate::repositories::AppRepository for ScriptedRepo {}

type CapturedSignals = (Signal<AppState>, Signal<ExploreState>);

#[derive(Clone)]
struct HarnessProps {
    initial_app: AppState,
    initial_explore: ExploreState,
    download_should_fail: bool,
    download_calls: Arc<AtomicUsize>,
    captured: Rc<RefCell<Option<CapturedSignals>>>,
}

impl PartialEq for HarnessProps {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.captured, &other.captured)
    }
}

#[component]
fn DispatchHarness(props: HarnessProps) -> Element {
    let app_state = use_signal(|| props.initial_app.clone());
    let explore = use_signal(|| props.initial_explore.clone());
    let criteria = use_signal(|| {
        let mut c = SearchCriteria::up_to_year(crate::clock::current_year());
        c.taxon = "Q158572".to_string();
        c
    });
    let controller = use_context_provider(SearchTaskController::new);

    let repo = ScriptedRepo {
        body: Arc::new(Mutex::new(Some(Ok(
            lotus_search::ResponseBody::from_static(b"compound,taxon\nQ1,Q2\n"),
        )))),
    };
    use_startup_effect(app_state, explore, criteria, controller, repo);

    let fail = props.download_should_fail;
    let calls = Arc::clone(&props.download_calls);
    use_download_dispatch_effect_with(app_state, explore, move |_fmt, _browser, _q, name| {
        let calls = Arc::clone(&calls);
        async move {
            calls.fetch_add(1, Ordering::SeqCst);
            if fail {
                Err(DownloadError::Io("simulated failure".into()))
            } else {
                Ok(name)
            }
        }
    });

    let captured = props.captured;
    use_hook(move || {
        *captured.borrow_mut() = Some((app_state, explore));
    });

    rsx! { div { "dispatch-harness" } }
}

fn pump_dom(dom: &mut VirtualDom, ticks: usize) {
    dom.rebuild_in_place();
    for _ in 0..ticks {
        dom.process_events();
        let _ = dom.render_immediate_to_vec();
    }
}

fn step_dom(dom: &mut VirtualDom, ticks: usize) {
    for _ in 0..ticks {
        dom.process_events();
        let _ = dom.render_immediate_to_vec();
    }
}

#[test]
fn startup_effect_handles_invalid_format_and_direct_execute() {
    let calls = Arc::new(AtomicUsize::new(0));
    let captured = Rc::new(RefCell::new(None));
    let mut dom = VirtualDom::new_with_props(
        DispatchHarness,
        HarnessProps {
            initial_app: AppState {
                download: DownloadState {
                    pending_format: None,
                    pending_invalid_format: Some("xlsx".to_string()),
                    direct_execute: false,
                },
                ..AppState::default()
            },
            initial_explore: ExploreState::default(),
            download_should_fail: false,
            download_calls: Arc::clone(&calls),
            captured: captured.clone(),
        },
    );
    pump_dom(&mut dom, 4);

    let (mut app_state, mut explore) = captured.borrow().expect("harness must capture signals");
    dom.in_scope(ScopeId::ROOT, || {
        assert!(
            app_state.read().download.pending_invalid_format.is_none(),
            "pending_invalid_format must be cleared after reporting error"
        );
        assert_eq!(
            explore.read().lifecycle.error,
            Some(DomainError::Validation(
                ValidationFault::UnsupportedFormat {
                    format: "xlsx".to_string(),
                }
            )),
            "invalid format must dispatch UnsupportedFormat error"
        );
        // Trigger direct_execute flow.
        explore.write().lifecycle.error = None;
        app_state.write().download.direct_execute = true;
    });
    step_dom(&mut dom, 8);
    dom.in_scope(ScopeId::ROOT, || {
        assert!(
            !app_state.read().download.direct_execute,
            "direct_execute must reset after triggering startup search"
        );
        assert!(
            explore.read().lifecycle.searched_once,
            "direct_execute must complete startup search"
        );
    });
}

#[test]
fn download_dispatch_effect_walks_waiting_phases_and_ready_dispatch() {
    let calls = Arc::new(AtomicUsize::new(0));
    let captured = Rc::new(RefCell::new(None));
    let mut explore_init = ExploreState::default();
    explore_init.lifecycle.loading = true;
    explore_init.lifecycle.searched_once = true;

    let mut dom = VirtualDom::new_with_props(
        DispatchHarness,
        HarnessProps {
            initial_app: AppState {
                download: DownloadState {
                    pending_format: Some(ExportFormat::Csv),
                    pending_invalid_format: None,
                    direct_execute: false,
                },
                metrics: MetricsState {
                    waiting_loading_logged: false,
                    waiting_query_logged: true,
                },
                dark_mode: false,
            },
            initial_explore: explore_init,
            download_should_fail: false,
            download_calls: Arc::clone(&calls),
            captured: captured.clone(),
        },
    );
    pump_dom(&mut dom, 4);

    let (app_state, mut explore) = captured.borrow().expect("harness must capture signals");
    dom.in_scope(ScopeId::ROOT, || {
        assert!(
            app_state.read().metrics.waiting_loading_logged,
            "WaitingForLoading must set waiting_loading_logged"
        );
        assert!(
            !app_state.read().metrics.waiting_query_logged,
            "WaitingForLoading must clear waiting_query_logged"
        );
        explore.write().lifecycle.loading = false;
    });
    step_dom(&mut dom, 4);

    dom.in_scope(ScopeId::ROOT, || {
        assert!(
            app_state.read().metrics.waiting_query_logged,
            "WaitingForQuery must set waiting_query_logged when sparql_query is absent"
        );
        explore.write().result.sparql_query = Some(Arc::from("SELECT * WHERE {}"));
    });
    step_dom(&mut dom, 6);

    dom.in_scope(ScopeId::ROOT, || {
        assert!(
            app_state.read().download.pending_format.is_none(),
            "Ready phase must clear pending_format"
        );
    });
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "Ready phase must invoke run_download once"
    );

    // Clearing pending_format must also reset metrics in Inactive phase.
    dom.in_scope(ScopeId::ROOT, || {
        assert_eq!(
            app_state.read().metrics,
            MetricsState::default(),
            "Inactive phase must reset MetricsState"
        );
    });
}

#[test]
fn download_dispatch_effect_handles_startup_download_and_dispatch_error() {
    let calls = Arc::new(AtomicUsize::new(0));
    let captured = Rc::new(RefCell::new(None));
    let mut dom = VirtualDom::new_with_props(
        DispatchHarness,
        HarnessProps {
            initial_app: AppState {
                download: DownloadState {
                    pending_format: Some(ExportFormat::Json),
                    pending_invalid_format: None,
                    direct_execute: false,
                },
                ..AppState::default()
            },
            initial_explore: ExploreState::default(),
            download_should_fail: true,
            download_calls: Arc::clone(&calls),
            captured: captured.clone(),
        },
    );
    pump_dom(&mut dom, 12);

    let (app_state, explore) = captured.borrow().expect("harness must capture signals");
    dom.in_scope(ScopeId::ROOT, || {
        assert!(
            explore.read().lifecycle.searched_once,
            "pending_format on fresh ExploreState must trigger startup search"
        );
        assert!(
            app_state.read().download.pending_format.is_none(),
            "pending_format must be consumed after search completes"
        );
    });
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "failing run_download branch must still execute once"
    );
}
