// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `GET /v1/export-file/{cache_key}/{format}` streaming handler and chunk pump.

use std::sync::{Arc, atomic::Ordering};

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::Response,
};
use flate2::{Compression, write::GzEncoder};
use lotus_query::{
    CsvColumnarReader, ExportFormat, RowExporter, TRUNCATION_TAIL_WINDOW, truncation_notice,
};
use lotus_search::HttpResponse as _;
use tokio::time::timeout;

use super::super::prepare::{
    UPSTREAM_RETRY_AFTER_SECS, acquire_upstream_permit, reject_overloaded,
};
use crate::{
    dto::ExportFileQuery,
    errors::{ApiError, ErrorResponse},
    state::{AppState, export_cache_get},
};

// 64 MiB expressed directly in bytes so constant arithmetic cannot drift under mutation tests.
const MAX_BUFFERED_EXPORT_BYTES: usize = 67_108_864;

/// The longest one export may stream for, start to end.
///
/// The per-chunk timeout only catches an upstream that stops; one that drips a
/// byte every few seconds would otherwise hold a connection, an upstream permit
/// and a share of `QLever`'s per-client budget for as long as it liked. The
/// whole graph as CSV takes well under this on a working connection.
const MAX_EXPORT_DURATION: std::time::Duration = std::time::Duration::from_secs(600);

/// Stream a cached query export in CSV, JSON, or RDF/Turtle (`GET /v1/export-file/{cache_key}/{format}`).
///
/// # Errors
/// Returns [`ApiError`] on unknown key, invalid format, concurrency shedding, or upstream error.
#[utoipa::path(
    get,
    path = "/v1/export-file/{cache_key}/{format}",
    params(
        ("cache_key" = String, Path, description = "Export cache key returned by /v1/export-url"),
        ("format" = String, Path, description = "Export format: csv|json|ttl (rdf accepted for older links)"),
        ("filename" = Option<String>, Query, description = "Optional direct filename (disables gzip wrapping)")
    ),
    responses(
        (status = 200, description = "Export file bytes"),
        (status = 400, description = "Invalid request", body = ErrorResponse),
        (status = 502, description = "Upstream export failure", body = ErrorResponse),
        (status = 503, description = "Server overloaded", body = ErrorResponse),
        (status = 504, description = "Export fetch timeout", body = ErrorResponse)
    )
)]
pub async fn export_file(
    State(state): State<AppState>,
    Path((cache_key, format_raw)): Path<(String, String)>,
    Query(params): Query<ExportFileQuery>,
) -> Result<Response, ApiError> {
    export_file_with(
        state.clone(),
        cache_key,
        format_raw,
        params,
        move || Ok(state.http),
        |permit, upstream_permit, response, tx, format, compress, chunk_timeout| {
            tokio::spawn(async move {
                let _held = (permit, upstream_permit);
                pump_export(response, tx, format, compress, chunk_timeout).await;
            });
        },
    )
    .await
}

#[expect(
    clippy::significant_drop_tightening,
    reason = "permits are transferred into the spawned stream pump after upstream headers arrive"
)]
async fn export_file_with<H, F, S>(
    state: AppState,
    cache_key: String,
    format_raw: String,
    params: ExportFileQuery,
    open_http: F,
    spawn_pump: S,
) -> Result<Response, ApiError>
where
    H: lotus_search::Http,
    F: FnOnce() -> Result<H, lotus_search::FetchError>,
    S: FnOnce(
        tokio::sync::OwnedSemaphorePermit,
        tokio::sync::OwnedSemaphorePermit,
        H::Response,
        tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
        ExportFormat,
        bool,
        std::time::Duration,
    ),
{
    let permit = Arc::clone(&state.request_permits)
        .try_acquire_owned()
        .map_err(|_| reject_overloaded(&state, "export_file"))?;

    let format = ExportFormat::parse(&format_raw)
        .ok_or_else(|| ApiError::bad_request("Unsupported export format"))?;
    let cached = export_cache_get(&state, &cache_key).ok_or_else(|| {
        ApiError::bad_request("Export link expired or is unknown. Regenerate the export URL.")
    })?;

    let upstream_permit = acquire_upstream_permit(
        &state.upstream_permits,
        state.upstream_queue_wait,
        &state.metrics,
    )
    .await?;
    let endpoint = lotus_search::Endpoint::new(lotus_search::Service::Qlever);
    let http = open_http()
        .map_err(|e| ApiError::upstream(format!("could not open the export client: {e}")))?;
    state
        .metrics
        .export_upstream_hits
        .fetch_add(1, Ordering::Relaxed);
    // The request goes through the transport policy every other query uses:
    // the endpoint's time budget, `api-user-agent`, the operator's bearer token
    // (the export is the one workload that needs it), and the shared cooldown.
    let response = timeout(
        state.request_timeout,
        lotus_search::open_response(
            &http,
            endpoint,
            &cached.query,
            lotus_search::ResponseFormat::Csv,
        ),
    )
    .await
    .map_err(|_| {
        state
            .metrics
            .request_timeouts
            .fetch_add(1, Ordering::Relaxed);
        log::warn!("event=export_file state=timeout");
        ApiError::timed_out("export fetch timed out")
    })?
    .map_err(|e| ApiError::from_fetch("export fetch failed", e))?;
    let status = response.status();
    check_upstream_status(status)?;

    let requested_filename = sanitized_attachment(params.filename.as_deref());
    let compress = requested_filename.is_none();
    let content_type = if compress {
        "application/gzip".to_string()
    } else {
        format.content_type().to_string()
    };
    let attachment_name =
        requested_filename.unwrap_or_else(|| format!("{cache_key}.{}.gz", format.extension()));

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(8);
    let chunk_timeout = state.request_timeout;
    spawn_pump(
        permit,
        upstream_permit,
        response,
        tx,
        format,
        compress,
        chunk_timeout,
    );

    let stream = futures::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    log::info!(
        "event=export_file state=started format={} compressed={compress} parsed={}",
        format.extension(),
        format != ExportFormat::Csv,
    );

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{attachment_name}\""),
        )
        .header(header::CACHE_CONTROL, "private, max-age=600")
        .body(axum::body::Body::from_stream(stream))
        .map_err(ApiError::from)
}

/// Flush threshold for compressed export buffers so gzip avoids per-chunk sync flushes.
const GZIP_FLUSH_THRESHOLD_BYTES: usize = 32 * 1024;

enum PushStatus {
    Sent,
    ClientDisconnected,
    CompressionError(std::io::Error),
}

enum PumpOutcome {
    Continue,
    Aborted,
    Failed,
}

enum StreamOutcome {
    Finished,
    Aborted,
    Failed,
}

async fn push_and_handle(
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    encoder: &mut Option<GzEncoder<Vec<u8>>>,
    data: &[u8],
    format: ExportFormat,
) -> PumpOutcome {
    match push_chunk(tx, encoder, data).await {
        PushStatus::Sent => PumpOutcome::Continue,
        PushStatus::ClientDisconnected => PumpOutcome::Aborted,
        PushStatus::CompressionError(err) => {
            log_pump_warn(format, "gzip_write_failed", &err);
            PumpOutcome::Failed
        }
    }
}

async fn push_owned_and_handle(
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    encoder: &mut Option<GzEncoder<Vec<u8>>>,
    data: Bytes,
    format: ExportFormat,
) -> PumpOutcome {
    if data.is_empty() {
        return PumpOutcome::Continue;
    }
    match encoder {
        Some(_) => push_and_handle(tx, encoder, &data, format).await,
        None => {
            if tx.send(Ok(data)).await.is_ok() {
                PumpOutcome::Continue
            } else {
                PumpOutcome::Aborted
            }
        }
    }
}

fn format_pump_warn(format: ExportFormat, state: &str, detail: &dyn std::fmt::Display) -> String {
    format!(
        "event=export_file state={state} format={} detail={detail}",
        format.log_name()
    )
}

fn log_pump_warn(format: ExportFormat, state: &str, detail: &dyn std::fmt::Display) {
    log::warn!("{}", format_pump_warn(format, state, detail));
}

async fn finish_pump(
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    encoder: Option<GzEncoder<Vec<u8>>>,
    format: ExportFormat,
    failed: bool,
) {
    if failed {
        let _ = tx
            .send(Err(std::io::Error::other(
                "the export stopped before the endpoint finished sending it",
            )))
            .await;
        return;
    }

    if let Some(encoder) = encoder {
        match encoder.finish() {
            Ok(finished) => {
                if !finished.is_empty() {
                    let _ = tx.send(Ok(Bytes::from(finished))).await;
                }
            }
            Err(err) => {
                log_pump_warn(format, "gzip_finish_failed", &err);
                let _ = tx.send(Err(err)).await;
            }
        }
    }
}

/// Pump one export from the upstream response to the client.
async fn pump_export<H>(
    response: H,
    tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    format: ExportFormat,
    compress: bool,
    chunk_timeout: std::time::Duration,
) where
    H: lotus_search::HttpResponse + Send + 'static,
{
    pump_export_with_limit(
        response,
        tx,
        format,
        compress,
        chunk_timeout,
        MAX_EXPORT_DURATION,
        MAX_BUFFERED_EXPORT_BYTES,
    )
    .await;
}

async fn pump_export_with_limit<H>(
    response: H,
    tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    format: ExportFormat,
    compress: bool,
    chunk_timeout: std::time::Duration,
    max_duration: std::time::Duration,
    max_buffered_bytes: usize,
) where
    H: lotus_search::HttpResponse + Send + 'static,
{
    let mut encoder = compress.then(|| GzEncoder::new(Vec::new(), Compression::default()));
    let deadline = tokio::time::sleep(max_duration);
    tokio::pin!(deadline);

    let outcome = if format == ExportFormat::Csv {
        pump_csv_passthrough(
            response,
            &tx,
            &mut encoder,
            format,
            chunk_timeout,
            max_duration,
            &mut deadline,
        )
        .await
    } else {
        pump_buffered_export(
            response,
            &tx,
            &mut encoder,
            format,
            chunk_timeout,
            max_duration,
            max_buffered_bytes,
            &mut deadline,
        )
        .await
    };

    match outcome {
        StreamOutcome::Aborted => {}
        StreamOutcome::Failed => finish_pump(&tx, encoder, format, true).await,
        StreamOutcome::Finished => finish_pump(&tx, encoder, format, false).await,
    }
}

async fn next_chunk_bounded<H: lotus_search::HttpResponse>(
    response: &mut H,
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    deadline: &mut std::pin::Pin<&mut tokio::time::Sleep>,
    chunk_timeout: std::time::Duration,
    max_duration: std::time::Duration,
    format: ExportFormat,
) -> Result<Option<Bytes>, StreamOutcome> {
    tokio::select! {
        biased;
        () = tx.closed() => Err(StreamOutcome::Aborted),
        () = &mut *deadline => {
            log_pump_warn(
                format,
                "export_deadline_exceeded",
                &format!("export ran past {}s", max_duration.as_secs()),
            );
            Err(StreamOutcome::Failed)
        }
        chunk = timeout(chunk_timeout, response.chunk()) => match chunk {
            Ok(Ok(next)) => Ok(next),
            Ok(Err(e)) => {
                log_pump_warn(format, "upstream_truncated", &e);
                Err(StreamOutcome::Failed)
            }
            Err(_) => {
                log_pump_warn(
                    format,
                    "upstream_chunk_timeout",
                    &format!("chunk timed out after {}ms", chunk_timeout.as_millis()),
                );
                Err(StreamOutcome::Failed)
            }
        }
    }
}

async fn pump_csv_passthrough<H: lotus_search::HttpResponse>(
    mut response: H,
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    encoder: &mut Option<GzEncoder<Vec<u8>>>,
    format: ExportFormat,
    chunk_timeout: std::time::Duration,
    max_duration: std::time::Duration,
    deadline: &mut std::pin::Pin<&mut tokio::time::Sleep>,
) -> StreamOutcome {
    let mut held_tail: Vec<u8> = Vec::new();
    loop {
        match next_chunk_bounded(
            &mut response,
            tx,
            deadline,
            chunk_timeout,
            max_duration,
            format,
        )
        .await
        {
            Ok(Some(chunk)) => {
                match forward_holding_tail(tx, encoder, &mut held_tail, chunk, format).await {
                    PumpOutcome::Continue => {}
                    PumpOutcome::Aborted => return StreamOutcome::Aborted,
                    PumpOutcome::Failed => return StreamOutcome::Failed,
                }
            }
            Ok(None) => break,
            Err(outcome) => return outcome,
        }
    }
    match release_held_tail(tx, encoder, &held_tail, format).await {
        PumpOutcome::Continue => StreamOutcome::Finished,
        PumpOutcome::Aborted => StreamOutcome::Aborted,
        PumpOutcome::Failed => StreamOutcome::Failed,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "stream loop passes bounded timing, limit, and output channel explicitly"
)]
async fn pump_buffered_export<H: lotus_search::HttpResponse>(
    mut response: H,
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    encoder: &mut Option<GzEncoder<Vec<u8>>>,
    format: ExportFormat,
    chunk_timeout: std::time::Duration,
    max_duration: std::time::Duration,
    max_buffered_bytes: usize,
    deadline: &mut std::pin::Pin<&mut tokio::time::Sleep>,
) -> StreamOutcome {
    let mut reader = CsvColumnarReader::new();
    let mut buffered_bytes = 0usize;
    loop {
        match next_chunk_bounded(
            &mut response,
            tx,
            deadline,
            chunk_timeout,
            max_duration,
            format,
        )
        .await
        {
            Ok(Some(chunk)) => {
                let Some(next_total) = buffered_bytes
                    .checked_add(chunk.len())
                    .filter(|&total| total <= max_buffered_bytes)
                else {
                    log_pump_warn(
                        format,
                        "buffered_export_limit_exceeded",
                        &format!("raw export exceeded {max_buffered_bytes} bytes"),
                    );
                    return StreamOutcome::Failed;
                };
                buffered_bytes = next_total;
                if let Err(e) = reader.feed(&chunk) {
                    log_pump_warn(format, "parse_failed", &e);
                    return StreamOutcome::Failed;
                }
            }
            Ok(None) => break,
            Err(outcome) => return outcome,
        }
    }
    match emit_buffered(reader, tx, encoder, format).await {
        PumpOutcome::Continue => StreamOutcome::Finished,
        PumpOutcome::Aborted => StreamOutcome::Aborted,
        PumpOutcome::Failed => StreamOutcome::Failed,
    }
}

/// Render a buffered (JSON or Turtle) export from the rows read, and send it.
async fn emit_buffered(
    reader: CsvColumnarReader,
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    encoder: &mut Option<GzEncoder<Vec<u8>>>,
    format: ExportFormat,
) -> PumpOutcome {
    let set = match reader.finish() {
        Ok(set) => set,
        Err(e) => {
            log_pump_warn(format, "parse_failed", &e);
            return PumpOutcome::Failed;
        }
    };
    let mut exporter = RowExporter::new(format, &set);
    while let Some(chunk) = exporter.next_chunk() {
        match push_and_handle(tx, encoder, chunk.as_bytes(), format).await {
            PumpOutcome::Continue => {}
            other => return other,
        }
    }
    PumpOutcome::Continue
}

/// Forwards `chunk` of an unparsed CSV export, holding back the last
/// [`TRUNCATION_TAIL_WINDOW`] bytes so the end of the body can be checked.
async fn forward_holding_tail(
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    encoder: &mut Option<GzEncoder<Vec<u8>>>,
    held_tail: &mut Vec<u8>,
    chunk: Bytes,
    format: ExportFormat,
) -> PumpOutcome {
    if chunk.len() >= TRUNCATION_TAIL_WINDOW {
        if !held_tail.is_empty() {
            let previous = std::mem::take(held_tail);
            match push_owned_and_handle(tx, encoder, Bytes::from(previous), format).await {
                PumpOutcome::Continue => {}
                other => return other,
            }
        }
        let split_at = chunk.len() - TRUNCATION_TAIL_WINDOW;
        let head = chunk.slice(..split_at);
        if let Some(tail) = chunk.get(split_at..) {
            held_tail.extend_from_slice(tail);
        }
        return push_owned_and_handle(tx, encoder, head, format).await;
    }
    held_tail.extend_from_slice(&chunk);
    let releasable = held_tail.len().saturating_sub(TRUNCATION_TAIL_WINDOW);
    if releasable == 0 {
        return PumpOutcome::Continue;
    }
    let release: Vec<u8> = held_tail.drain(..releasable).collect();
    push_owned_and_handle(tx, encoder, Bytes::from(release), format).await
}

/// Releases the held-back end of an unparsed CSV export, or fails the export
/// when it carries the endpoint's truncation notice.
async fn release_held_tail(
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    encoder: &mut Option<GzEncoder<Vec<u8>>>,
    held_tail: &[u8],
    format: ExportFormat,
) -> PumpOutcome {
    if let Some(reason) = truncation_notice(held_tail) {
        log_pump_warn(format, "upstream_truncated", &reason);
        return PumpOutcome::Failed;
    }
    push_and_handle(tx, encoder, held_tail, format).await
}

async fn push_chunk(
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    encoder: &mut Option<GzEncoder<Vec<u8>>>,
    data: &[u8],
) -> PushStatus {
    if data.is_empty() {
        return PushStatus::Sent;
    }
    if tx.is_closed() {
        return PushStatus::ClientDisconnected;
    }
    match encoder {
        Some(encoder) => {
            use std::io::Write as _;
            if let Err(err) = encoder.write_all(data) {
                return PushStatus::CompressionError(err);
            }
            if encoder.get_ref().len() < GZIP_FLUSH_THRESHOLD_BYTES {
                return PushStatus::Sent;
            }
            if let Err(err) = encoder.flush() {
                return PushStatus::CompressionError(err);
            }
            let ready = Bytes::copy_from_slice(encoder.get_ref());
            encoder.get_mut().clear();
            if tx.send(Ok(ready)).await.is_ok() {
                PushStatus::Sent
            } else {
                PushStatus::ClientDisconnected
            }
        }
        None => {
            if tx.send(Ok(Bytes::copy_from_slice(data))).await.is_ok() {
                PushStatus::Sent
            } else {
                PushStatus::ClientDisconnected
            }
        }
    }
}

fn check_upstream_status(status: u16) -> Result<(), ApiError> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    if matches!(status, 408 | 504) {
        return Err(ApiError::timed_out(format!(
            "export upstream timed out with HTTP {status}"
        )));
    }
    if matches!(status, 429 | 503) {
        return Err(ApiError::upstream_overloaded(
            format!("export upstream rate-limited or unavailable (HTTP {status})"),
            UPSTREAM_RETRY_AFTER_SECS,
        ));
    }
    Err(ApiError::upstream(format!(
        "export upstream returned HTTP {status}"
    )))
}

fn sanitized_attachment(filename: Option<&str>) -> Option<String> {
    filename
        .map(lotus_query::sanitize_download_filename)
        .map(|name| {
            name.chars()
                .filter(|c| c.is_ascii() && !c.is_ascii_control())
                .collect::<String>()
                .trim_matches(|c: char| c.is_ascii_whitespace() || c == '.')
                .to_owned()
        })
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
#[path = "stream/tests.rs"]
mod tests;
