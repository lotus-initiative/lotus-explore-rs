// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
// Generic `R: LotusRepository` trait futures and progress callbacks lack `Send`/`Sync` bounds.
#![expect(
    clippy::future_not_send,
    reason = "generic R: LotusRepository trait futures and progress callbacks are not Send/Sync across .await"
)]
//! Full-results fetch service.
//! This module is **Dioxus-free**: the phase-change callback (`fetching`)
//! is a plain `Fn()` closure so that tests can supply a no-op.

use crate::services::search_telemetry as telemetry;
use lotus_explore_core::explore::error::DomainError;
#[cfg(not(target_arch = "wasm32"))]
use lotus_explore_core::explore::error::ParseFault;
use lotus_explore_core::explore::error::QueryStage;
use lotus_explore_core::explore::search_metrics::SearchMetrics;
use lotus_explore_core::ports::LotusRepository;
use lotus_model::ColumnarResultSet;
use std::sync::Arc;

#[cfg(target_arch = "wasm32")]
mod wasm;

/// Result of a successful full-results fetch.
///
/// Just the result set. No row limit anywhere on this path and no second query for
/// totals, so there is nothing else to carry: the set holds every row the endpoint
/// returned, deduplicates nothing, and [`ColumnarResultSet::stats`] *is* the answer
/// the `COUNT` query used to give.
///
/// A field here could disagree with the rows it describes — the bug this path
/// exists to fix, so the struct is not given the chance to reintroduce it.
pub struct FetchResult {
    /// Every row, stored by column.
    pub set: Arc<ColumnarResultSet>,
}

impl FetchResult {
    /// A search that was never sent, so nothing came back.
    ///
    /// Download-only searches resolve a taxon and build a query without fetching
    /// anything; their outcome differs from a real search only in this.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            set: Arc::new(ColumnarResultSet::default()),
        }
    }

    /// A set, and nothing else.
    #[must_use]
    pub const fn from_set(set: Arc<ColumnarResultSet>) -> Self {
        Self { set }
    }
}

/// Callbacks the fetch makes into the UI, as a type rather than as parameters.
///
/// Three positional closures would be three `impl Fn` bounds in a row, and the
/// order would be the only thing telling them apart.
mod progress;

#[cfg(target_arch = "wasm32")]
pub use progress::{PROGRESS_ROW_STEP, ProgressThrottle};

pub struct FetchHooks<OnFetching, OnProcessing, OnProgress> {
    fetching: OnFetching,
    processing: OnProcessing,
    /// Rows received so far, called while the body is still arriving.
    ///
    /// Already throttled by the fetcher: this is not called per chunk.
    progress: OnProgress,
}

impl<OnFetching, OnProcessing, OnProgress> FetchHooks<OnFetching, OnProcessing, OnProgress> {
    pub const fn new(fetching: OnFetching, processing: OnProcessing, progress: OnProgress) -> Self {
        Self {
            fetching,
            processing,
            progress,
        }
    }
}

struct PlannedResultsFetch<'a> {
    execution_query: &'a str,
}

/// Fetch the whole result set with a single query.
///
/// `fetching` is called before the network fetch begins and `on_processing`
/// before the body is folded into the set; in tests pass `|| ()`.
// `progress` is only called on the wasm path, so only there does it need to be
// mutable; otherwise the native build warns about a `mut` it cannot use.
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        unused_mut,
        reason = "the progress callback is only called on the wasm path"
    )
)]
pub(super) async fn fetch<
    R: LotusRepository,
    OnFetching: Fn(),
    OnProcessing: Fn(),
    OnProgress: FnMut(usize),
>(
    execution_query: &str,
    repo: &R,
    metrics: &mut SearchMetrics,
    hooks: FetchHooks<OnFetching, OnProcessing, OnProgress>,
) -> Result<FetchResult, DomainError> {
    // Clear any previous WDQS fallback state from taxon resolution or other operations
    crate::repositories::hybrid::reset_wdqs_fallback_flag();

    let plan = plan_full_results_fetch(execution_query);
    let FetchHooks {
        fetching,
        processing,
        mut progress,
    } = hooks;
    fetching();
    telemetry::results_fetch_started();

    #[cfg(target_arch = "wasm32")]
    let result = wasm::fetch_results(repo, &plan, metrics, &processing, &mut progress).await;

    // The native path buffers the body in memory for host tests without a chunked
    // progress stream. Dropped explicitly, because "no progress on this path" is
    // a decision rather than accidental silence.
    #[cfg(not(target_arch = "wasm32"))]
    let result = {
        drop(progress);
        fetch_native(repo, &plan, metrics, &processing).await
    };

    match result {
        Ok(v) => Ok(v),
        Err(err) => {
            #[cfg(target_arch = "wasm32")]
            {
                // Keep previous wasm classification semantics for memory pressure errors.
                if wasm::is_probable_memory_limit(&err) {
                    return Err(DomainError::memory_limit(QueryStage::ResultsQuery));
                }
                Err(err)
            }

            #[cfg(not(target_arch = "wasm32"))]
            {
                Err(err)
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn fetch_native<R: LotusRepository, OnProcessing: Fn()>(
    repo: &R,
    plan: &PlannedResultsFetch<'_>,
    metrics: &mut SearchMetrics,
    on_processing: &OnProcessing,
) -> Result<FetchResult, DomainError> {
    let fetch_timer = crate::perf::start_timer("LOTUS:results_fetch");
    let body = repo.sparql_body(plan.execution_query).await;
    metrics.add_network(crate::perf::end_timer("LOTUS:results_fetch", fetch_timer));
    let body = body.map_err(DomainError::transport_at(QueryStage::ResultsQuery))?;
    on_processing();
    let parse_timer = crate::perf::start_timer("LOTUS:results_parse");
    let parsed = lotus_query::parse_compounds_columnar(body.as_ref());
    metrics.add_parse(crate::perf::end_timer("LOTUS:results_parse", parse_timer));
    let set = parsed.map_err(|err| {
        DomainError::Parse(ParseFault::ResultsCsv {
            details: err.to_string(),
        })
    })?;
    Ok(FetchResult::from_set(Arc::new(set)))
}

const fn plan_full_results_fetch(execution_query: &str) -> PlannedResultsFetch<'_> {
    PlannedResultsFetch { execution_query }
}

#[cfg(test)]
mod no_limit_gate;
