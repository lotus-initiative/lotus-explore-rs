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
    let rows = set.row_count();
    let trigger_timer = perf::start_timer(&export_trigger_timer_label(format));
    let written = super::local_file::write_rows_export(format, set, filename);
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
    // First try QLever, fallback to WDQS on 502
    let result = execute_download_direct(format, query.as_ref()).await;

    match result {
        Ok(body) => finalize_download(format, "direct", &body, dl_timer, &filename),
        Err(e) => {
            if e.is_gateway_error() {
                log::warn!(
                    "event=download format={} phase=fetch state=fallback reason=qlever_502",
                    format.log_name()
                );
                // Retry with WDQS using scholarly subgraph query
                execute_download_wdqs(format, query, filename, dl_timer).await
            } else {
                handle_download_error(format, e, dl_timer)
            }
        }
    }
}

/// Execute a download against a WDQS endpoint with the given query and endpoint.
async fn execute_download_wdqs_endpoint(
    format: ExportFormat,
    query: &str,
    endpoint: &str,
    filename: &str,
    dl_timer: perf::TimerHandle,
) -> Result<String, DownloadError> {
    let prepared = format.prepared_query(query);
    execute_sparql_with_format_download(
        format,
        &prepared,
        endpoint,
        super::wdqs_response_format(format),
        filename,
        dl_timer,
    )
    .await
}

async fn execute_download_wdqs(
    format: ExportFormat,
    query: Arc<str>,
    filename: String,
    dl_timer: perf::TimerHandle,
) -> Result<String, DownloadError> {
    let (endpoint, wdqs_query) = wdqs_download_query(&query);
    if endpoint == WDQS_SCHOLARLY {
        log::warn!(
            "event=download format={} phase=fetch state=wdqs_scholarly_endpoint",
            format.log_name()
        );
    }
    execute_download_wdqs_endpoint(format, &wdqs_query, endpoint, &filename, dl_timer).await
}

/// Logs fetch timing, triggers the browser download, and logs trigger timing.
/// Shared between the `QLever` and WDQS download paths.
fn finalize_download(
    format: ExportFormat,
    source: &str,
    body: &str,
    dl_timer: perf::TimerHandle,
    filename: &str,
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
    let written = trigger_download(filename, format.content_type(), body);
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
    query: &str,
) -> Result<String, DownloadError> {
    let prepared_query = format.prepared_query(query);
    match format {
        ExportFormat::Csv => sparql::execute_query(&prepared_query)
            .await
            .map_err(|e| DownloadError::Network(e.to_string())),
        ExportFormat::Json => {
            sparql::execute_sparql_format(&prepared_query, ResponseFormat::SparqlJson)
                .await
                .map_err(|e| DownloadError::Network(e.to_string()))
        }
        ExportFormat::Rdf => sparql::execute_sparql_format(&prepared_query, ResponseFormat::Turtle)
            .await
            .map_err(|e| DownloadError::Network(e.to_string())),
    }
}

async fn execute_sparql_with_format_download(
    format: ExportFormat,
    query: &str,
    endpoint: &str,
    response_format: ResponseFormat,
    filename: &str,
    dl_timer: perf::TimerHandle,
) -> Result<String, DownloadError> {
    use crate::sparql::execute_sparql_format_at as shared_execute;

    let body = shared_execute(query, endpoint, response_format)
        .await
        .map_err(|e| DownloadError::Network(e.to_string()))?;

    finalize_download(format, "wdqs", &body, dl_timer, filename)
}

/// Returns a message naming the file that was written, for display to the user.
pub(super) fn trigger_download(
    filename: &str,
    mime: &str,
    content: &str,
) -> Result<String, DownloadError> {
    let _ = mime;
    // The result used to be dropped here, which turned a failed export into a
    // silent no-op: the user clicked download, nothing appeared, and no error
    // was ever logged.
    match super::local_file::download_text(content, filename) {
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
