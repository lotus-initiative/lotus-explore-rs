// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The LOTUS exporter pipeline: fetch Wikidata tables, join them, write the
//! export files.
//!
//! The pipeline runs the same queries as `lotus_exporter.py`, but through an
//! injected [`lotus_search::Http`] transport so a test can drive it against a scripted
//! double instead of the network. Every table is fetched once, indexed by QID,
//! and joined in memory into caller-supplied writers.
//!
//! No clock: the caller supplies `now` (the ISO-8601 stamp) and `year`. No
//! UI framework: this crate draws nothing. The CLI supplies its own runtime and
//! file writers.

mod index;
mod join;
mod snapshot;

pub use snapshot::{EXPORT_QUERIES, SnapshotFile, sha256_hex, sha256sums, snapshot_manifest};

use std::collections::HashMap;
use std::sync::Arc;

use lotus_query::{
    COMPOUND_TAXON_REFERENCE_QUERY, EXPORT_COMPOUNDS_QUERY, EXPORT_REFERENCES_QUERY,
    EXPORT_TAXA_QUERY, TRUNCATION_TAIL_WINDOW, truncation_notice,
};
use lotus_search::{
    Endpoint, FetchError, Http, ResponseFormat, TruncationReason, execute_streaming,
};
use thiserror::Error;

use self::index::{build_compound_index, build_reference_index, build_taxon_index, read_triplets};
use self::join::write_joined_rows;

/// One result row, as column name → cell value.
pub(crate) type Row = HashMap<Arc<str>, String>;

/// Number of sequential table requests in a full export.
pub const EXPORT_QUERY_COUNT: u64 = 4;

/// Parameters controlling a [`run_lotus_exporter`] run.
#[derive(Debug, Clone)]
pub struct PipelineOptions<'a> {
    /// SPARQL endpoint to query.
    pub endpoint: Endpoint,
    /// Caller-supplied ISO-8601 UTC timestamp recorded in `frozen_metadata.csv`.
    pub now: &'a str,
    /// Caller-supplied calendar year recorded in `frozen_metadata.csv`.
    pub year: u16,
}

/// One line of `frozen_metadata.csv`: a `key,value` pair.
#[derive(Clone)]
struct MetaLine {
    key: String,
    value: String,
}

/// The summary the pipeline returns: what it fetched and wrote.
#[derive(Debug, Default)]
pub struct ExportSummary {
    /// How many compound-taxon-reference triplet rows were fetched.
    pub triplets: usize,
    /// How many distinct compounds with referenced `P703` occurrences were indexed.
    pub compounds: usize,
    /// How many distinct taxa with referenced `P703` occurrences were indexed.
    pub taxa: usize,
    /// How many distinct references cited by `P703` occurrences were indexed.
    pub references: usize,
    /// How many joined rows were written to `frozen.csv`.
    pub rows_written: usize,
}

/// Errors the pipeline can report, never panic on.
#[derive(Debug, Error)]
pub enum ExportError {
    /// The endpoint or transport failed to answer.
    #[error("fetch failed: {0}")]
    Fetch(#[from] FetchError),
    /// The payload could not be read as CSV.
    #[error("CSV parse failed: {0}")]
    Csv(#[from] csv::Error),
    /// Writing a file failed.
    #[error("I/O failed: {0}")]
    Io(#[from] std::io::Error),
    /// A result set's header did not name a column the join needs.
    #[error("the `{table}` result lacks the `{column}` column")]
    MissingColumn {
        /// The result set that was missing the column.
        table: &'static str,
        /// The column the header did not name.
        column: &'static str,
    },
}

/// Read one SPARQL CSV payload into row maps.
pub(crate) fn read_csv_rows(bytes: &[u8]) -> Result<Vec<Row>, csv::Error> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(bytes);
    let headers: Vec<Arc<str>> = reader.headers()?.iter().map(Arc::from).collect();
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record?;
        let mut row = HashMap::with_capacity(headers.len());
        for (i, header) in headers.iter().enumerate() {
            row.insert(
                Arc::clone(header),
                record.get(i).map_or_else(String::new, str::to_string),
            );
        }
        rows.push(row);
    }
    Ok(rows)
}

/// POST one SPARQL query and collect its streamed CSV bytes.
///
/// A body ending in the endpoint's truncation notice is an error: `QLever`
/// answers `200` and appends the notice when a query runs out of time
/// mid-transfer, and the rows before it are only part of the table.
pub(crate) async fn fetch_csv_bytes<H: Http>(
    http: &H,
    endpoint: &Endpoint,
    query: &str,
) -> Result<Vec<u8>, ExportError> {
    let mut answer = execute_streaming(http, endpoint.clone(), query, ResponseFormat::Csv).await?;
    let mut body = Vec::new();
    while let Some(bytes) = answer.chunks.next_chunk().await? {
        body.extend_from_slice(&bytes);
    }
    let tail = body
        .len()
        .checked_sub(TRUNCATION_TAIL_WINDOW)
        .and_then(|start| body.get(start..))
        .unwrap_or(&body);
    if let Some(reason) = truncation_notice(tail) {
        return Err(FetchError::Truncated {
            bytes_read: body.len() as u64,
            reason: TruncationReason::EndpointNotice(reason),
        }
        .into());
    }
    Ok(body)
}

/// Notify the caller before a table fetch, leaving presentation to its adapter.
async fn fetch_export_bytes<H: Http>(
    http: &H,
    endpoint: &Endpoint,
    query: &str,
    table: &'static str,
    on_progress: &mut impl FnMut(&'static str),
) -> Result<Vec<u8>, ExportError> {
    on_progress(table);
    fetch_csv_bytes(http, endpoint, query).await
}

/// The value of one column, empty when absent.
pub(crate) fn cell<'a>(row: &'a Row, column: &str) -> &'a str {
    row.get(column).map_or("", String::as_str)
}

/// Keep the least non-empty value in `slot`. A property with several values
/// arrives as several rows, in no particular order.
pub(crate) fn set_least(slot: &mut Option<String>, value: &str) {
    if !value.is_empty()
        && slot
            .as_deref()
            .is_none_or(|current| value.cmp(current).is_lt())
    {
        *slot = Some(value.to_string());
    }
}

/// Serialize `frozen_metadata.csv` as `key,value` lines into a `String`.
fn serialize_metadata_csv(lines: &[MetaLine]) -> Result<String, ExportError> {
    let mut buffer = Vec::new();
    {
        let mut writer = csv::Writer::from_writer(&mut buffer);
        for line in lines {
            writer.write_record([&line.key, &line.value])?;
        }
        writer.flush()?;
    }
    String::from_utf8(buffer)
        .map_err(|e| ExportError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))
}

/// Notify the caller before a table fetch and parse its CSV bytes directly.
async fn fetch_and_parse<H: Http, T>(
    http: &H,
    options: &PipelineOptions<'_>,
    query: &str,
    table: &'static str,
    on_progress: &mut impl FnMut(&'static str),
    parse: impl FnOnce(&[u8]) -> Result<T, ExportError>,
) -> Result<T, ExportError> {
    let bytes = fetch_export_bytes(http, &options.endpoint, query, table, on_progress).await?;
    parse(&bytes)
}

/// Run the full LOTUS export and stream `frozen.csv` directly into
/// `frozen_out`, returning `(frozen_metadata.csv, summary)`.
///
/// `on_progress` is called before each of the [`EXPORT_QUERY_COUNT`] table
/// requests with its name.
///
/// The fetched tables and their indexes are still held in memory during the join
/// and dropped immediately afterward, while `frozen.csv` streams directly to
/// `frozen_out` without buffering the full output file in RAM. This crate
/// performs no file I/O, so it stays wasm-clean.
///
/// # Errors
/// Returns [`ExportError`] when a fetch, a parse, or writing to `frozen_out` fails.
pub async fn run_lotus_exporter_to_writer<H: Http, W: std::io::Write>(
    http: &H,
    options: &PipelineOptions<'_>,
    frozen_out: &mut W,
    mut on_progress: impl FnMut(&'static str),
) -> Result<(String, ExportSummary), ExportError> {
    let triplets = fetch_and_parse(
        http,
        options,
        COMPOUND_TAXON_REFERENCE_QUERY,
        "compound_taxon_reference",
        &mut on_progress,
        read_triplets,
    )
    .await?;
    let triplet_count = triplets.len();
    let compounds = fetch_and_parse(
        http,
        options,
        EXPORT_COMPOUNDS_QUERY,
        "compounds",
        &mut on_progress,
        build_compound_index,
    )
    .await?;
    let taxa = fetch_and_parse(
        http,
        options,
        EXPORT_TAXA_QUERY,
        "taxa",
        &mut on_progress,
        build_taxon_index,
    )
    .await?;
    let references = fetch_and_parse(
        http,
        options,
        EXPORT_REFERENCES_QUERY,
        "references",
        &mut on_progress,
        build_reference_index,
    )
    .await?;

    let rows_written = write_joined_rows(&triplets, &compounds, &taxa, &references, frozen_out)?;
    let summary = ExportSummary {
        triplets: triplet_count,
        compounds: compounds.len(),
        taxa: taxa.len(),
        references: references.len(),
        rows_written,
    };
    drop((triplets, compounds, taxa, references));

    let meta_lines = vec![
        MetaLine {
            key: "endpoint".into(),
            value: options.endpoint.url().to_string(),
        },
        MetaLine {
            key: "date_created".into(),
            value: options.now.to_string(),
        },
        MetaLine {
            key: "year".into(),
            value: options.year.to_string(),
        },
        MetaLine {
            key: "triplets".into(),
            value: triplet_count.to_string(),
        },
        MetaLine {
            key: "rows_written".into(),
            value: rows_written.to_string(),
        },
    ];
    let metadata_csv = serialize_metadata_csv(&meta_lines)?;

    Ok((metadata_csv, summary))
}

/// Run the full LOTUS export: fetch every table, index by QID, join, and
/// serialize `frozen.csv` plus `frozen_metadata.csv` in memory.
///
/// For large exports where buffering `frozen.csv` in RAM is undesirable, prefer
/// [`run_lotus_exporter_to_writer`].
///
/// # Errors
/// Returns [`ExportError`] when a fetch, a parse, or a serialization fails.
pub async fn run_lotus_exporter<H: Http>(
    http: &H,
    options: &PipelineOptions<'_>,
    on_progress: impl FnMut(&'static str),
) -> Result<(String, String, ExportSummary), ExportError> {
    let mut buffer = Vec::new();
    let (metadata_csv, summary) =
        run_lotus_exporter_to_writer(http, options, &mut buffer, on_progress).await?;
    let frozen_csv = String::from_utf8(buffer)
        .map_err(|e| ExportError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?;
    Ok((frozen_csv, metadata_csv, summary))
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
