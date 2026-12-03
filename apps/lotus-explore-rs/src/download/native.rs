// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use super::DownloadError;
use crate::download::{export_timer_label, export_trigger_timer_label, log_download_timing};
use crate::perf;
use crate::sparql;
use crate::sparql::wdqs_download_query;
use lotus_model::{ColumnarResultSet, WDQS_SCHOLARLY};
use lotus_query::ExportFormat;
use lotus_search::ResponseFormat;
use std::sync::Arc;

pub(super) fn execute_download_from_rows(
    format: ExportFormat,
    set: &ColumnarResultSet,
    filename: &str,
    dl_timer: perf::TimerHandle,
) -> Result<String, DownloadError> {
    execute_download_from_rows_with(
        format,
        set,
        filename,
        dl_timer,
        super::local_file::write_rows_export,
    )
}

fn execute_download_from_rows_with(
    format: ExportFormat,
    set: &ColumnarResultSet,
    filename: &str,
    dl_timer: perf::TimerHandle,
    write_rows: impl FnOnce(
        ExportFormat,
        &ColumnarResultSet,
        &str,
    ) -> Result<std::path::PathBuf, DownloadError>,
) -> Result<String, DownloadError> {
    let rows = set.row_count();
    let trigger_timer = perf::start_timer(&export_trigger_timer_label(format));
    let written = write_rows(format, set, filename);
    let fetch_elapsed = perf::end_timer(export_timer_label(format), dl_timer);
    let trigger_elapsed = perf::end_timer(&export_trigger_timer_label(format), trigger_timer);

    match written {
        Ok(path) => {
            let message = path.display().to_string();
            log_download_timing(
                format,
                "rows",
                "success",
                "local_rows",
                &format!("rows={rows}"),
                fetch_elapsed,
            );
            log_download_timing(
                format,
                "trigger",
                "success",
                "local_rows",
                &format!("path={message}"),
                trigger_elapsed,
            );
            Ok(message)
        }
        Err(error) => {
            log_download_timing(
                format,
                "rows",
                "error",
                "local_rows",
                &format!("reason={error}"),
                trigger_elapsed,
            );
            Err(error)
        }
    }
}

pub(super) async fn execute_download_with_fallback(
    format: ExportFormat,
    query: Arc<str>,
    filename: String,
    dl_timer: perf::TimerHandle,
) -> Result<String, DownloadError> {
    execute_download_with_fallback_using(
        format,
        query,
        filename,
        dl_timer,
        |fmt, sparql, wdqs| async move {
            match wdqs {
                None => execute_download_direct(fmt, &sparql).await,
                Some((endpoint, response_format)) => {
                    crate::sparql::execute_sparql_format_at(&sparql, endpoint, response_format)
                        .await
                        .map_err(|e| DownloadError::Network(e.to_string()))
                }
            }
        },
        trigger_download,
    )
    .await
}

async fn execute_download_with_fallback_using<FFetch, FutFetch, FTrig>(
    format: ExportFormat,
    query: Arc<str>,
    filename: String,
    dl_timer: perf::TimerHandle,
    mut fetch_fn: FFetch,
    trigger_fn: FTrig,
) -> Result<String, DownloadError>
where
    FFetch: FnMut(ExportFormat, String, Option<(&'static str, ResponseFormat)>) -> FutFetch,
    FutFetch: std::future::Future<Output = Result<String, DownloadError>>,
    FTrig: FnOnce(&str, &str, &str) -> Result<String, DownloadError>,
{
    // First try QLever, fallback to WDQS on 502
    let prepared_direct = format.prepared_query(query.as_ref());
    let result = fetch_fn(format, prepared_direct, None).await;

    match result {
        Ok(body) => {
            finalize_download_with(format, "direct", &body, dl_timer, &filename, trigger_fn)
        }
        Err(e) => {
            if e.is_gateway_error() {
                log::warn!(
                    "event=download format={} phase=fetch state=fallback reason=qlever_502",
                    format.log_name()
                );
                // Retry with WDQS using scholarly subgraph query
                let (endpoint, wdqs_query) = wdqs_download_query(&query);
                if endpoint == WDQS_SCHOLARLY {
                    log::warn!(
                        "event=download format={} phase=fetch state=wdqs_scholarly_endpoint",
                        format.log_name()
                    );
                }
                let prepared_wdqs = format.prepared_query(&wdqs_query);
                let body = fetch_fn(
                    format,
                    prepared_wdqs,
                    Some((endpoint, super::wdqs_response_format(format))),
                )
                .await?;
                finalize_download_with(format, "wdqs", &body, dl_timer, &filename, trigger_fn)
            } else {
                handle_download_error(format, e, dl_timer)
            }
        }
    }
}

/// Logs fetch timing, triggers the browser download, and logs trigger timing.
/// Shared between the `QLever` and WDQS download paths.
fn finalize_download_with(
    format: ExportFormat,
    source: &str,
    body: &str,
    dl_timer: perf::TimerHandle,
    filename: &str,
    trigger_fn: impl FnOnce(&str, &str, &str) -> Result<String, DownloadError>,
) -> Result<String, DownloadError> {
    let fetch_elapsed = perf::end_timer(export_timer_label(format), dl_timer);
    log_download_timing(
        format,
        "fetch",
        "success",
        source,
        &format!("body_bytes={}", body.len()),
        fetch_elapsed,
    );

    let trigger_timer = perf::start_timer(&export_trigger_timer_label(format));
    let written = trigger_fn(filename, format.content_type(), body);
    let trigger_elapsed = perf::end_timer(&export_trigger_timer_label(format), trigger_timer);
    match &written {
        Ok(_) => log_download_timing(format, "trigger", "success", source, "", trigger_elapsed),
        Err(e) => log_download_timing(
            format,
            "trigger",
            "error",
            source,
            &format!("reason={e}"),
            trigger_elapsed,
        ),
    }
    written
}

fn handle_download_error(
    format: ExportFormat,
    error: DownloadError,
    dl_timer: perf::TimerHandle,
) -> Result<String, DownloadError> {
    let elapsed = perf::end_timer(export_timer_label(format), dl_timer);
    log_download_timing(
        format,
        "fetch",
        "error",
        "direct",
        &format!("reason={error}"),
        elapsed,
    );
    log::warn!(
        "event=download format={} phase=fetch state=error source=direct reason={}",
        format.log_name(),
        error
    );
    Err(error)
}

async fn execute_download_direct(
    format: ExportFormat,
    prepared_query: &str,
) -> Result<String, DownloadError> {
    match format {
        ExportFormat::Csv => sparql::execute_query(prepared_query)
            .await
            .map_err(|e| DownloadError::Network(e.to_string())),
        ExportFormat::Json => {
            sparql::execute_sparql_format(prepared_query, ResponseFormat::SparqlJson)
                .await
                .map_err(|e| DownloadError::Network(e.to_string()))
        }
        ExportFormat::Rdf => sparql::execute_sparql_format(prepared_query, ResponseFormat::Turtle)
            .await
            .map_err(|e| DownloadError::Network(e.to_string())),
    }
}

/// Returns a message naming the file that was written, for display to the user.
pub(super) fn trigger_download(
    filename: &str,
    mime: &str,
    content: &str,
) -> Result<String, DownloadError> {
    trigger_download_with(filename, mime, content, super::local_file::download_text)
}

fn trigger_download_with(
    filename: &str,
    mime: &str,
    content: &str,
    write_text: impl FnOnce(&str, &str) -> Result<std::path::PathBuf, DownloadError>,
) -> Result<String, DownloadError> {
    let _ = mime;
    // The result used to be dropped here, which turned a failed export into a
    // silent no-op: the user clicked download, nothing appeared, and no error
    // was ever logged.
    match write_text(content, filename) {
        Ok(path) => {
            let message = path.display().to_string();
            log::info!("event=download phase=trigger state=success path={message}");
            Ok(message)
        }
        Err(e) => {
            log::error!("event=download phase=trigger state=error source=native reason={e}");
            Err(e)
        }
    }
}

#[cfg(test)]
#[path = "native/tests.rs"]
mod tests;
