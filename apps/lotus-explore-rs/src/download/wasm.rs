// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use super::DownloadError;
use super::SinkPreference;
use super::file_sink::{FileSink, OpfsSink, opfs_available, take_file_sink};
use crate::api;
use crate::download::{
    api_export_url, append_filename_query, export_trigger_timer_label, log_download_timing,
};
use crate::perf;
use crate::repositories::hybrid::is_wdqs_fallback_used;
use crate::sparql::wdqs_download_query;
use lotus_model::ColumnarResultSet;
use lotus_model::{QLEVER_WIKIDATA, SearchCriteria};
use lotus_query::ExportFormat;
use lotus_query::RowExporter;
use std::sync::Arc;

/// Build the file from the rows in memory, without asking a service for it.
///
/// This is the route a result download takes. The rows are already here -- they are
/// what the table is drawn from -- so the file is written out of them rather than by
/// re-running the query against a SPARQL endpoint.
///
/// Two things follow, and both are the point:
///
/// - **The filename is the one that was shown.** No other service names the file, so
///   there is no second opinion to reconcile with. This is what the toolbar's name
///   turned out not to be when `QLever` produced the file.
/// - **The query is not run twice.** The export is not a second execution of the
///   search; it is a walk over the answer to it.
///
/// Streamed through [`RowExporter`] (reusing internal scratch buffers) and handed to the browser a chunk at a time, so a
/// three-million-row export does not need three million rows' worth of CSV in memory
/// on top of the rows themselves. Each chunk is copied into JavaScript-owned storage
/// and the Rust buffer dropped before the next is produced, which is the same
/// discipline the WDQS path uses for the same reason.
pub(super) async fn execute_download_from_rows(
    format: ExportFormat,
    set: &ColumnarResultSet,
    filename: &str,
    dl_timer: perf::Timer,
) -> Result<(), DownloadError> {
    let safe = super::browser_trigger::sanitize_filename(filename);
    let rows = set.row_count();
    log::info!(
        "event=download format={} phase=rows state=started rows={rows} source=local_rows",
        format.log_name()
    );

    let mut exporter = RowExporter::new(format, set);
    let mut bytes = 0usize;

    let mut sink = open_sink(&safe, rows, format).await?;

    while let Some(chunk) = exporter.next_chunk() {
        bytes += chunk.len();
        if let Err(err) = sink.write(chunk.as_bytes()).await {
            sink.abort().await;
            return Err(err);
        }
    }

    let elapsed = dl_timer.end();
    log_download_timing(
        format,
        "rows",
        "success",
        "local_rows",
        &format!("rows={rows} bytes={bytes} sink={}", sink.name()),
        elapsed,
    );

    if rows == 0 {
        log::warn!(
            "event=download format={} phase=rows state=empty",
            format.log_name()
        );
    }

    let trigger_timer = perf::Timer::start(&export_trigger_timer_label(format));
    let outcome = sink.finish(&safe, format.content_type()).await;
    let trigger_elapsed = trigger_timer.end();
    if let Err(error) = outcome {
        log::error!(
            "event=download format={} phase=rows state=error error={error}",
            format.log_name()
        );
        return Err(error);
    }
    log_download_timing(
        format,
        "trigger",
        "success",
        "local_rows",
        &format!("filename={safe}"),
        trigger_elapsed,
    );
    Ok(())
}

/// Choose where export bytes go, preferring disk-backed sinks:
/// 1. User-chosen file (`showSaveFilePicker`, Chromium)
/// 2. Origin Private File System (Safari/Firefox)
/// 3. In-memory `Blob` (only within [`super::blob_path_ceiling`])
async fn open_sink(
    filename: &str,
    rows: usize,
    format: ExportFormat,
) -> Result<Sink, DownloadError> {
    debug_assert_eq!(
        super::SINK_PREFERENCE[0],
        SinkPreference::UserChosenFile,
        "the reader-chosen file must be tried first"
    );

    if let Some(picker) = take_file_sink() {
        match FileSink::open(picker).await {
            Ok(sink) => return Ok(Sink::File(sink)),
            Err(DownloadError::Cancelled) => {
                log::info!("event=download sink=file state=cancelled");
                return Err(DownloadError::Cancelled);
            }
            Err(reason) => {
                log::warn!("event=download sink=file state=fallback reason={reason}");
            }
        }
    }

    if opfs_available() {
        match OpfsSink::open(filename).await {
            Ok(sink) => {
                log::info!("event=download sink=opfs state=selected");
                return Ok(Sink::Opfs(sink));
            }
            Err(reason) => {
                log::warn!("event=download sink=opfs state=fallback reason={reason}");
            }
        }
    }

    if !super::blob_path_can_carry(rows, format) {
        let limit = super::blob_path_ceiling(format);
        log::warn!("event=download sink=blob state=refused rows={rows} limit={limit}");
        return Err(DownloadError::InMemoryLimit { rows, limit });
    }
    log::warn!(
        "event=download sink=blob state=selected rows={rows} detail=\"assembled in memory; \
         only safe because the result is small enough\""
    );
    Ok(Sink::Blob(Vec::new()))
}

enum Sink {
    File(FileSink),
    Opfs(OpfsSink),
    Blob(Vec<js_sys::Uint8Array>),
}

impl Sink {
    const fn name(&self) -> &'static str {
        match self {
            Self::File(_) => "file",
            Self::Opfs(_) => "opfs",
            Self::Blob(_) => "blob",
        }
    }

    async fn write(&mut self, chunk: &[u8]) -> Result<(), DownloadError> {
        match self {
            Self::File(file) => file.write(chunk).await,
            Self::Opfs(file) => file.write(chunk).await,
            Self::Blob(chunks) => {
                chunks.push(js_sys::Uint8Array::from(chunk));
                Ok(())
            }
        }
    }

    async fn abort(self) {
        match self {
            Self::File(file) => file.abort().await,
            Self::Opfs(file) => file.abort().await,
            Self::Blob(_) => {}
        }
    }

    async fn finish(self, filename: &str, mime: &str) -> Result<(), DownloadError> {
        match self {
            Self::File(file) => file.close().await,
            Self::Opfs(file) => {
                file.close().await?;
                file.hand_to_browser(filename).await
            }
            Self::Blob(chunks) => {
                super::browser_trigger::download_byte_chunks_as_blob(&chunks, filename, "", mime)
            }
        }
    }
}

pub(super) async fn execute_download_wasm(
    format: ExportFormat,
    criteria: Arc<SearchCriteria>,
    query: Arc<str>,
    filename: String,
    dl_timer: perf::Timer,
) -> Result<(), DownloadError> {
    // Try the API export URL first, falling back to QLever/WDQS if unavailable.
    if api::config::api_base_url().is_none() {
        return qlever_route(format, query, filename, dl_timer).await;
    }
    match api::client::export_urls(&criteria).await {
        Ok(urls) => {
            let Some(url) = api_export_url(format, &urls) else {
                log::warn!(
                    "event=download format={} phase=fetch state=no_api_url detail=\"the API \
                     returned no URL for this format\"",
                    format.log_name()
                );
                return qlever_route(format, query, filename, dl_timer).await;
            };
            let url = append_filename_query(url, &filename);
            let fetch_elapsed = dl_timer.end();
            log_download_timing(format, "fetch", "success", "api_url", "", fetch_elapsed);

            let trigger_timer = perf::Timer::start(&export_trigger_timer_label(format));
            if !super::browser_trigger::download_url(&url, &filename) {
                return Err(DownloadError::Browser(
                    "the browser refused to start the download".into(),
                ));
            }
            let trigger_elapsed = trigger_timer.end();
            log_download_timing(format, "trigger", "success", "api_url", "", trigger_elapsed);
            Ok(())
        }
        Err(err) => {
            log::warn!(
                "event=download format={} phase=fetch state=fallback reason=api_export_urls_failed detail={err}",
                format.log_name()
            );
            qlever_route(format, query, filename, dl_timer).await
        }
    }
}

/// Serve the download from `QLever`, which is what the API route falls back to.
///
/// WDQS when the interactive query already fell back, because that endpoint is then
/// known to answer; a form POST to `QLever` otherwise, which needs no fetch from here.
async fn qlever_route(
    format: ExportFormat,
    query: Arc<str>,
    filename: String,
    dl_timer: perf::Timer,
) -> Result<(), DownloadError> {
    if is_wdqs_fallback_used() {
        log::warn!(
            "event=download format={} phase=fetch state=wdqs_fallback fallback=true",
            format.log_name()
        );
        return execute_download_wasm_wdqs(format, query, filename, dl_timer).await;
    }
    execute_download_wasm_browser_post(format, query, filename, dl_timer).await
}

/// Fetch an export from WDQS in chunks, enforcing [`super::IN_MEMORY_BUDGET_BYTES`]
/// before assembling a `Blob` (WDQS returns `text/csv` without `Content-Disposition`).
async fn execute_download_wasm_wdqs(
    format: ExportFormat,
    query: Arc<str>,
    filename: String,
    dl_timer: perf::Timer,
) -> Result<(), DownloadError> {
    let (endpoint, wdqs_query) = wdqs_download_query(&query);
    let prepared_query = format.prepared_query(&wdqs_query);
    let response_format = super::wdqs_response_format(format);

    let mut body =
        crate::sparql::execute_sparql_chunks_at(&prepared_query, endpoint, response_format)
            .await
            .map_err(|e| DownloadError::Network(e.to_string()))?;

    let mut chunks: Vec<js_sys::Uint8Array> = Vec::with_capacity(64);
    let mut bytes = 0usize;
    loop {
        let chunk = body.next_chunk().await.map_err(|e| {
            log::error!(
                "event=download format={} phase=stream state=failed collected_bytes={bytes} error={e}",
                format.log_name()
            );
            DownloadError::Network(e.to_string())
        })?;

        let Some(chunk) = chunk else { break };
        if chunk.is_empty() {
            continue;
        }

        bytes = bytes.saturating_add(chunk.len());
        if bytes > super::IN_MEMORY_BUDGET_BYTES {
            log::warn!(
                "event=download format={} phase=stream state=refused bytes={bytes} budget={}",
                format.log_name(),
                super::IN_MEMORY_BUDGET_BYTES
            );
            return Err(DownloadError::InMemoryLimit {
                rows: 0,
                limit: super::blob_path_ceiling(format),
            });
        }
        chunks.push(js_sys::Uint8Array::from(&chunk[..]));
    }

    let fetch_elapsed = dl_timer.end();
    log_download_timing(
        format,
        "fetch",
        "success",
        "wdqs",
        &format!("body_bytes={bytes} chunks={}", chunks.len()),
        fetch_elapsed,
    );

    if chunks.is_empty() {
        log::warn!(
            "event=download format={} phase=stream state=empty",
            format.log_name()
        );
    }

    let mime = format.content_type();

    let trigger_timer = perf::Timer::start(&export_trigger_timer_label(format));
    if let Err(e) =
        super::browser_trigger::download_byte_chunks_as_blob(&chunks, &filename, "", mime)
    {
        log::error!("download failed: filename={filename} mime={mime} error={e}");
        return Err(e);
    }
    let trigger_elapsed = trigger_timer.end();
    log_download_timing(format, "trigger", "success", "wdqs", "", trigger_elapsed);
    Ok(())
}

async fn execute_download_wasm_browser_post(
    format: ExportFormat,
    query: Arc<str>,
    filename: String,
    dl_timer: perf::Timer,
) -> Result<(), DownloadError> {
    let prepared_query = format.prepared_query(query.as_ref());
    let action = format.qlever_action().to_string();

    let fetch_elapsed = dl_timer.end();
    log_download_timing(
        format,
        "fetch",
        "delegated",
        "browser_post",
        "",
        fetch_elapsed,
    );

    let trigger_timer = perf::Timer::start(&export_trigger_timer_label(format));
    super::browser_trigger::submit_download_form(
        QLEVER_WIKIDATA,
        &[
            ("query", &prepared_query),
            ("action", &action),
            ("filename", &filename),
        ],
    )
    .await?;
    let trigger_elapsed = trigger_timer.end();
    log_download_timing(
        format,
        "trigger",
        "success",
        "browser_post",
        "",
        trigger_elapsed,
    );
    Ok(())
}

pub(super) fn trigger_download(
    filename: &str,
    mime: &str,
    content_or_url: &str,
) -> Result<(), DownloadError> {
    if content_or_url.starts_with("http://") || content_or_url.starts_with("https://") {
        let _ = mime;
        if !super::browser_trigger::download_url(content_or_url, filename) {
            return Err(DownloadError::Browser(
                "the browser refused to start the download".into(),
            ));
        }
        return Ok(());
    }

    log::debug!(
        "download_text_as_blob filename={filename} mime={mime} content_len={}",
        content_or_url.len()
    );
    super::browser_trigger::download_text_as_blob(content_or_url, filename, "", mime).inspect_err(
        |e| {
            log::error!("download failed: filename={filename} mime={mime} error={e}");
        },
    )
}
