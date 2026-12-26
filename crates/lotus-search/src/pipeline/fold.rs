// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Chunked CSV stream folding and dictionary enrichment drivers.

use std::future::Future;

use lotus_model::ColumnarResultSet;
use lotus_query::{CsvColumnarReader, dictionary_queries_for_scope};

use crate::transport::{ChunkedBody, FetchError};

use super::model::StreamProgress;

pub(super) fn map_parse_err(err: &lotus_query::ParseError, bytes_read: u64) -> FetchError {
    err.truncation_reason().map_or_else(
        || FetchError::Parse(err.to_string()),
        |reason| FetchError::Truncated {
            bytes_read,
            reason: crate::transport::TruncationReason::EndpointNotice(reason),
        },
    )
}

/// Feeds every chunk of `body` into `reader`, invoking `on_progress` after each chunk.
///
/// # Errors
/// Returns [`FetchError`] on stream read failure or [`FetchError::Parse`] if CSV ingestion fails.
pub async fn feed_chunks_reporting<F>(
    reader: &mut CsvColumnarReader,
    body: &mut ChunkedBody,
    on_progress: &mut F,
) -> Result<(), FetchError>
where
    F: FnMut(StreamProgress) + ?Sized,
{
    while let Some(chunk) = body.next_chunk().await? {
        let bytes = reader.byte_count() as u64;
        reader
            .feed(&chunk)
            .map_err(|err| map_parse_err(&err, bytes))?;
        on_progress(StreamProgress {
            rows: reader.row_count(),
            bytes: reader.byte_count(),
        });
    }
    Ok(())
}

/// Runs compound and reference dictionary enrichment streams when `reader.needs_enrichment()` is
/// `true`.
///
/// # Errors
/// Returns [`FetchError`] if opening, streaming, or parsing any dictionary stream fails.
pub async fn enrich_columnar_reader<F, S, Fut>(
    reader: &mut CsvColumnarReader,
    mut open_stream: S,
    on_progress: &mut F,
) -> Result<(), FetchError>
where
    F: FnMut(StreamProgress) + ?Sized,
    S: FnMut(String) -> Fut,
    Fut: Future<Output = Result<ChunkedBody, FetchError>>,
{
    if !reader.needs_enrichment() {
        return Ok(());
    }
    let bytes = reader.byte_count() as u64;
    reader
        .flush_stream()
        .map_err(|err| map_parse_err(&err, bytes))?;

    let compound_qids: Vec<u32> = reader.compound_qids().collect();
    let reference_qids: Vec<u32> = reader.reference_qids().collect();

    for dict_query in dictionary_queries_for_scope(
        &compound_qids,
        &reference_qids,
        reader.has_untaxonomised_compounds(),
    ) {
        let bytes = reader.byte_count() as u64;
        reader
            .next_enrichment_stream()
            .map_err(|err| map_parse_err(&err, bytes))?;
        let mut stream = open_stream(dict_query).await?;
        feed_chunks_reporting(reader, &mut stream, on_progress).await?;
    }
    let bytes = reader.byte_count() as u64;
    reader
        .flush_stream()
        .map_err(|err| map_parse_err(&err, bytes))?;
    Ok(())
}

/// Folds a chunked CSV response stream into a [`ColumnarResultSet`].
///
/// # Errors
/// Returns [`FetchError`] on stream failure or [`FetchError::Parse`] if the CSV payload is invalid.
pub async fn columnar_from_chunks(body: ChunkedBody) -> Result<ColumnarResultSet, FetchError> {
    columnar_from_chunks_reporting(body, &mut |_| {}).await
}

/// Folds a chunked CSV response stream into a [`ColumnarResultSet`], reporting progress per chunk.
///
/// # Errors
/// Returns [`FetchError`] on stream failure or [`FetchError::Parse`] if the CSV payload is invalid.
pub async fn columnar_from_chunks_reporting<F>(
    mut body: ChunkedBody,
    on_progress: &mut F,
) -> Result<ColumnarResultSet, FetchError>
where
    F: FnMut(StreamProgress) + ?Sized,
{
    let mut reader = CsvColumnarReader::new();
    feed_chunks_reporting(&mut reader, &mut body, on_progress).await?;
    let bytes = reader.byte_count() as u64;
    reader.finish().map_err(|err| map_parse_err(&err, bytes))
}
