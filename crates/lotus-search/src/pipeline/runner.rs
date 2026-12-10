// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Capped search, streaming columnar search, and count execution.

use lotus_model::{DatasetStats, SearchCriteria, normalize_structure, validate_criteria};
use lotus_query::{
    CsvColumnarReader, base_query_for_criteria, counts_query, limit_query, occurrences_query,
    parse_compounds_csv_capped, parse_counts_csv, plan_base_query, with_filters,
};

use crate::transport::{
    FetchError, Http, ResponseFormat, execute_streaming_with_fallback, execute_with_fallback,
};

use super::fold::{enrich_columnar_reader, feed_chunks_reporting};
use super::inputs::resolve_inputs;
use super::model::{
    ColumnarSearchResult, ResolvedInputs, SearchError, SearchRequest, SearchResult, StreamProgress,
    TaxonResolution, transport_err,
};
use super::taxon::resolve_taxon;

const DEFAULT_ROW_CAP: usize = 500;

/// Builds the base SPARQL query (before filters) for `criteria` and an already-resolved taxon QID.
#[must_use]
pub fn build_base_query(criteria: &SearchCriteria, qid: Option<&str>) -> String {
    let normalized = normalize_structure(&criteria.structure);
    base_query_for_criteria(criteria, &normalized, qid)
}

/// Builds the filtered execution query without prior compound/reference resolution.
#[must_use]
pub fn build_execution_query(request: &SearchRequest, qid: Option<&str>) -> String {
    build_execution_query_with(request, qid, &ResolvedInputs::default())
}

/// Builds the filtered execution query with resolved compound/reference substitutions applied.
#[must_use]
pub fn build_execution_query_with(
    request: &SearchRequest,
    qid: Option<&str>,
    resolved: &ResolvedInputs,
) -> String {
    let mut effective = request.criteria.clone();
    if let Some(ref_qid) = &resolved.reference_qid {
        effective.reference.clone_from(ref_qid);
    }
    if let Some(smiles) = &resolved.smiles
        && !smiles.is_empty()
    {
        effective.structure.clone_from(smiles);
    }

    let normalized = normalize_structure(&effective.structure);
    let base = plan_base_query(&effective, &normalized, &resolved.compounds, qid);
    with_filters(&base, &effective, request.year_max)
}

/// Executes a capped search and fetches aggregate result counts.
///
/// # Errors
/// Returns [`SearchError::Invalid`] for invalid criteria or [`SearchError::Transport`] on
/// lookup/result failures.
pub async fn search<H: Http>(
    http: &H,
    request: &SearchRequest,
) -> Result<SearchResult, SearchError> {
    let (query, taxon) = validate_and_plan(http, request).await?;
    let cap = request.limit.unwrap_or(DEFAULT_ROW_CAP);
    // Request cap + 1 rows so truncation is detectable without a separate probe.
    let bounded_query = limit_query(&query, cap.saturating_add(1));

    let csv = execute_with_fallback(http, &bounded_query, ResponseFormat::Csv)
        .await
        .map_err(|err| transport_err("results", err))?
        .text()
        .map_err(|err| transport_err("results", err))?;

    let (rows, page_stats, truncated) = parse_compounds_csv_capped(csv.as_bytes(), cap)
        .map_err(|err| transport_err("results", err.into()))?;

    let stats = match counts(http, &query).await {
        Ok(full) => Some(full),
        Err(_) if !truncated => Some(page_stats),
        Err(_) => None,
    };

    Ok(SearchResult {
        rows,
        stats,
        taxon: Some(taxon),
        query,
        truncated,
    })
}

/// Fetches endpoint-computed aggregate counts for a filtered SPARQL query.
///
/// # Errors
/// Returns [`FetchError`] if the count query fails or returns invalid CSV.
pub async fn counts<H: Http>(http: &H, query: &str) -> Result<DatasetStats, FetchError> {
    let csv = execute_with_fallback(http, &counts_query(query), ResponseFormat::Csv)
        .await?
        .text()?;
    Ok(parse_counts_csv(csv.as_bytes())?)
}

/// Executes an uncapped streaming search folded directly into a
/// [`ColumnarResultSet`](lotus_model::ColumnarResultSet).
///
/// # Errors
/// Returns [`SearchError::Invalid`] for invalid criteria or [`SearchError::Transport`] if
/// streaming or parsing fails.
pub async fn search_columnar<H: Http>(
    http: &H,
    request: &SearchRequest,
) -> Result<ColumnarSearchResult, SearchError> {
    let (query, taxon) = validate_and_plan(http, request).await?;
    let occ_query = occurrences_query(&query);
    let mut chunks = execute_streaming_with_fallback(http, &occ_query, ResponseFormat::Csv)
        .await
        .map_err(|err| transport_err("results", err))?
        .chunks;

    let mut reader = CsvColumnarReader::new();
    let mut ignore_progress = |_: StreamProgress| {};

    feed_chunks_reporting(&mut reader, &mut chunks, &mut ignore_progress)
        .await
        .map_err(|err| transport_err("results", err))?;

    enrich_columnar_reader(
        &mut reader,
        |dict_query| async move {
            let stream =
                execute_streaming_with_fallback(http, &dict_query, ResponseFormat::Csv).await?;
            Ok(stream.chunks)
        },
        &mut ignore_progress,
    )
    .await
    .map_err(|err| transport_err("results", err))?;

    let set = reader
        .finish()
        .map_err(|err| transport_err("results", err.into()))?;

    Ok(ColumnarSearchResult {
        set,
        taxon: Some(taxon),
        query,
    })
}

async fn validate_and_plan<H: Http>(
    http: &H,
    request: &SearchRequest,
) -> Result<(String, TaxonResolution), SearchError> {
    validate_criteria(&request.criteria, request.year_max).map_err(SearchError::Invalid)?;

    let taxon = resolve_taxon(http, &request.criteria.taxon)
        .await
        .map_err(|err| transport_err("taxon", err))?;

    let resolved = resolve_inputs(http, &request.criteria)
        .await
        .map_err(|err| transport_err("structure or reference", err))?;

    let query = build_execution_query_with(request, taxon.qid.as_deref(), &resolved);
    Ok((query, taxon))
}
