// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Upstream SPARQL execution and capped/counted response assembly.

use lotus_model::DatasetStats;
use lotus_search::{ResponseFormat, execute_with_fallback};

use crate::{
    dto::{SearchResponse, SearchStats},
    errors::ApiError,
    handlers::acquire_upstream_permit,
    state::AppState,
};
use lotus_explore_core::api::dto::RowDto;

async fn execute_qlever_csv_bytes_with_permit(
    state: &AppState,
    sparql: &str,
) -> Result<Vec<u8>, ApiError> {
    let _permit = acquire_upstream_permit(
        &state.upstream_permits,
        state.upstream_queue_wait,
        &state.metrics,
    )
    .await?;
    // The same fallback the CLI and the browser take: a QLever that is down,
    // behind a restarting proxy, or refusing this client's spent budget is
    // answered by WDQS instead of failing the request.
    let answer = execute_with_fallback(&state.http, sparql, ResponseFormat::Csv)
        .await
        .map_err(|e| ApiError::from_fetch("upstream query failed", e))?;
    Ok(answer.body)
}

/// Choose between the count query's totals and the exact totals computed from
/// the displayed rows.
pub fn resolve_count_stats(
    capped: bool,
    fallback_stats: DatasetStats,
    stats_result: Result<DatasetStats, ApiError>,
) -> Result<DatasetStats, ApiError> {
    match stats_result {
        Ok(stats) => Ok(stats),
        Err(err) if !capped => {
            log::warn!(
                "event=search state=count_fallback reason={} include_counts=true capped=false",
                err.message
            );
            Ok(fallback_stats)
        }
        Err(err) => Err(err),
    }
}

pub async fn build_search_response(
    state: &AppState,
    execution_query: &str,
    limit: usize,
    include_counts: bool,
    resolved_taxon_qid: Option<String>,
    warning: Option<String>,
) -> Result<SearchResponse, ApiError> {
    build_search_response_with(
        execution_query,
        limit,
        include_counts,
        resolved_taxon_qid,
        warning,
        |sparql| async move { execute_qlever_csv_bytes_with_permit(state, &sparql).await },
    )
    .await
}

async fn build_search_response_with<F, Fut>(
    execution_query: &str,
    limit: usize,
    include_counts: bool,
    resolved_taxon_qid: Option<String>,
    warning: Option<String>,
    fetch_csv: F,
) -> Result<SearchResponse, ApiError>
where
    F: Fn(String) -> Fut + Send + Sync,
    Fut: std::future::Future<Output = Result<Vec<u8>, ApiError>> + Send,
{
    let fetch_limit = if include_counts {
        limit.saturating_add(1)
    } else {
        limit
    };
    let display_query = lotus_query::limit_query(execution_query, fetch_limit);
    let rows_future = async {
        let rows_bytes = fetch_csv(display_query).await?;
        lotus_query::parse_compounds_csv_capped(&rows_bytes, limit)
            .map_err(|e| ApiError::upstream(format!("display parse failed: {e}")))
    };

    let (rows, stats) = if include_counts {
        let count_query = lotus_query::counts_query(execution_query);

        let stats_future = async {
            let count_bytes = fetch_csv(count_query).await?;
            lotus_query::parse_counts_csv(&count_bytes)
                .map_err(|e| ApiError::upstream(format!("count parse failed: {e}")))
        };

        let (rows_result, stats_result) = tokio::join!(rows_future, stats_future);
        let (rows, fallback_stats, capped) = rows_result?;
        let stats = resolve_count_stats(capped, fallback_stats, stats_result)?;
        (rows, stats)
    } else {
        let (rows, stats, _) = rows_future.await?;
        (rows, stats)
    };

    Ok(SearchResponse {
        resolved_taxon_qid,
        warning,
        query: execution_query.to_string(),
        total_matches: stats.n_entries,
        stats: SearchStats::from(stats),
        rows: rows.into_iter().map(RowDto::from).collect(),
    })
}

#[cfg(test)]
#[path = "services/tests.rs"]
mod tests;
