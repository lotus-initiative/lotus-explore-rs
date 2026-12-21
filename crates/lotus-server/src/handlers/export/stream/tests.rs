// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! What an export stream does when its upstream body stops part way.
#![expect(
    clippy::unused_async_trait_impl,
    reason = "`HttpResponse` is an AFIT: the `async fn` spelling is fixed by the trait"
)]
#![expect(
    clippy::expect_used,
    reason = "test fixtures and body decoding use expect for concise failure context"
)]

use super::*;
use lotus_search::{FetchError, HttpResponse, ResponseBody};

struct CutShort {
    pieces: std::collections::VecDeque<&'static str>,
}

impl HttpResponse for CutShort {
    fn status(&self) -> u16 {
        200
    }

    async fn bytes(self) -> Result<ResponseBody, FetchError> {
        Err(FetchError::Network("read through chunk".into()))
    }

    async fn text(self) -> Result<String, FetchError> {
        Err(FetchError::Network("read through chunk".into()))
    }

    async fn chunk(&mut self) -> Result<Option<ResponseBody>, FetchError> {
        self.pieces.pop_front().map_or_else(
            || Err(FetchError::Network("connection reset".into())),
            |piece| Ok(Some(ResponseBody::copy_from_slice(piece.as_bytes()))),
        )
    }
}

async fn run(format: ExportFormat, compress: bool) -> Vec<Result<Bytes, std::io::Error>> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let upstream = CutShort {
        pieces: ["compound,taxon\n", "Q1,Q2\n"].into(),
    };
    pump_export(
        upstream,
        tx,
        format,
        compress,
        std::time::Duration::from_secs(5),
    )
    .await;
    let mut sent = Vec::new();
    while let Some(item) = rx.recv().await {
        sent.push(item);
    }
    sent
}

#[tokio::test]
async fn an_upstream_that_stops_part_way_fails_the_download() {
    for (format, compress) in [
        (ExportFormat::Csv, true),
        (ExportFormat::Csv, false),
        (ExportFormat::Json, true),
        (ExportFormat::Rdf, false),
    ] {
        let sent = run(format, compress).await;
        assert!(
            sent.last().is_some_and(Result::is_err),
            "{format:?} compress={compress}: the stream ends in an error, got {} items, last ok={:?}",
            sent.len(),
            sent.last().map(Result::is_ok)
        );
    }
}

struct CompleteUpstream {
    pieces: std::collections::VecDeque<&'static str>,
}

impl HttpResponse for CompleteUpstream {
    fn status(&self) -> u16 {
        200
    }

    async fn bytes(self) -> Result<ResponseBody, FetchError> {
        Ok(ResponseBody::new())
    }

    async fn text(self) -> Result<String, FetchError> {
        Ok(String::new())
    }

    async fn chunk(&mut self) -> Result<Option<ResponseBody>, FetchError> {
        Ok(self
            .pieces
            .pop_front()
            .map(|piece| ResponseBody::copy_from_slice(piece.as_bytes())))
    }
}

#[tokio::test]
async fn a_csv_export_that_qlever_truncated_ends_in_an_error() {
    // QLever answers `200`, sends part of the rows, then appends its notice.
    // Forwarded unparsed, that used to arrive as a complete-looking file.
    let header_and_rows: &'static str = Box::leak(
        std::iter::once("compound,taxon\n".to_owned())
            .chain((0..400).map(|i| format!("Q{i},Q{}\n", i + 1)))
            .collect::<String>()
            .into_boxed_str(),
    );
    for compress in [false, true] {
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        let upstream = CompleteUpstream {
            pieces: [
                header_and_rows,
                "Q9,Q1",
                "\n!!!!>>#\nOperation timed out.\n",
            ]
            .into(),
        };
        pump_export(
            upstream,
            tx,
            ExportFormat::Csv,
            compress,
            std::time::Duration::from_secs(5),
        )
        .await;
        let mut sent = Vec::new();
        while let Some(item) = rx.recv().await {
            sent.push(item);
        }
        assert!(
            sent.last().is_some_and(Result::is_err),
            "compress={compress}: a truncated CSV export must end in a stream error"
        );
        let forwarded: Vec<u8> = sent
            .iter()
            .filter_map(|item| item.as_ref().ok())
            .flat_map(|chunk| chunk.iter().copied())
            .collect();
        if !compress {
            assert!(
                !forwarded.windows(7).any(|w| w == b"!!!!>>#"),
                "the truncation notice must not be forwarded as data"
            );
        }
    }
}

#[tokio::test]
async fn complete_upstream_flushes_csv_json_and_gzip_trailers() {
    for (format, compress) in [
        (ExportFormat::Csv, false),
        (ExportFormat::Csv, true),
        (ExportFormat::Json, false),
        (ExportFormat::Json, true),
    ] {
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        let upstream = CompleteUpstream {
            pieces: ["compound,taxon\n", "Q1,Q2\n"].into(),
        };
        pump_export(
            upstream,
            tx,
            format,
            compress,
            std::time::Duration::from_secs(5),
        )
        .await;
        let mut bytes = Vec::new();
        while let Some(item) = rx.recv().await {
            assert!(item.is_ok(), "unexpected stream error");
            if let Ok(chunk) = item {
                bytes.extend_from_slice(&chunk);
            }
        }
        assert!(!bytes.is_empty(), "streamed output must be non-empty");
        if compress {
            use std::io::Read as _;
            assert_eq!(bytes.get(..2), Some(&[0x1f, 0x8b][..]));
            let mut plain_text = String::new();
            let mut decoder = flate2::read::GzDecoder::new(bytes.as_slice());
            assert!(
                decoder.read_to_string(&mut plain_text).is_ok(),
                "compressed export must carry a valid complete gzip trailer"
            );
            assert_ne!(plain_text, "");
        } else if format == ExportFormat::Csv {
            assert_eq!(bytes, b"compound,taxon\nQ1,Q2\n");
        } else {
            assert!(
                String::from_utf8(bytes).is_ok_and(|text| text.contains("\"Q1\"")),
                "expected valid UTF-8 JSON containing Q1"
            );
        }
    }
}

#[tokio::test]
async fn push_chunk_and_stream_helpers_handle_closed_channels_and_status() {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(1);
    drop(rx);
    let mut encoder = Some(GzEncoder::new(Vec::new(), Compression::default()));
    assert!(matches!(
        push_chunk(&tx, &mut encoder, b"data").await,
        PushStatus::ClientDisconnected
    ));

    let (tx_open, rx_open) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(4);
    let mut empty_encoder = Some(GzEncoder::new(Vec::new(), Compression::default()));
    assert!(matches!(
        push_chunk(&tx_open, &mut empty_encoder, b"data").await,
        PushStatus::Sent
    ));

    // After flushing header+data on an open channel, an empty write leaves `ready` empty,
    // which must return `Sent` even after the receiver closes.
    drop(rx_open);
    assert!(matches!(
        push_chunk(&tx_open, &mut empty_encoder, b"").await,
        PushStatus::Sent
    ));

    assert!(check_upstream_status(200).is_ok());
    assert_eq!(
        check_upstream_status(502).err().map(|e| e.status),
        Some(StatusCode::BAD_GATEWAY)
    );
    assert_eq!(
        check_upstream_status(504).err().map(|e| e.status),
        Some(StatusCode::GATEWAY_TIMEOUT)
    );
    let err_429 = check_upstream_status(429).err();
    assert_eq!(
        err_429.as_ref().map(|e| e.status),
        Some(StatusCode::SERVICE_UNAVAILABLE)
    );
    assert!(err_429.and_then(|e| e.retry_after).is_some());
    assert_eq!(sanitized_attachment(Some("  ")), None);
    assert_eq!(
        sanitized_attachment(Some("export.csv")).as_deref(),
        Some("export.csv"),
        "ASCII filename should remain intact"
    );
    assert_eq!(
        sanitized_attachment(Some("résumé; evil\n.csv")).as_deref(),
        Some("rsum_ evil.csv"),
        "non-ASCII bytes, control chars, and `;` must be stripped/replaced from attachment filenames"
    );
    assert_eq!(
        sanitized_attachment(Some("é..lotus.csv.é")).as_deref(),
        Some("lotus.csv"),
        "dots exposed after stripping non-ASCII edges must be trimmed"
    );
    assert_eq!(
        sanitized_attachment(Some("é lotus.csv é")).as_deref(),
        Some("lotus.csv"),
        "spaces exposed after stripping non-ASCII edges must be trimmed"
    );
}

#[test]
fn format_pump_warn_formats_state_format_and_detail() {
    let record = format_pump_warn(ExportFormat::Csv, "parse_failed", &"bad row");
    assert_eq!(
        record, "event=export_file state=parse_failed format=csv detail=bad row",
        "pump warning must carry event, state, format, and detail"
    );
    // Still exercise the logging wrapper without racing on global `log::set_logger`.
    log_pump_warn(ExportFormat::Csv, "parse_failed", &"bad row");
}

#[derive(Clone)]
struct HangingHttp;

impl lotus_search::Http for HangingHttp {
    type Response = CompleteUpstream;

    async fn post(
        &self,
        _endpoint: &str,
        _accept: &str,
        _body: String,
    ) -> Result<Self::Response, FetchError> {
        std::future::pending().await
    }

    async fn get(&self, _url: &str, _accept: &str) -> Result<Self::Response, FetchError> {
        std::future::pending().await
    }
}

/// An upstream that never stops and never stalls: one row every `every`.
struct DrippingUpstream {
    every: std::time::Duration,
    sent_header: bool,
}

impl HttpResponse for DrippingUpstream {
    fn status(&self) -> u16 {
        200
    }

    async fn bytes(self) -> Result<ResponseBody, FetchError> {
        Ok(ResponseBody::new())
    }

    async fn text(self) -> Result<String, FetchError> {
        Ok(String::new())
    }

    async fn chunk(&mut self) -> Result<Option<ResponseBody>, FetchError> {
        tokio::time::sleep(self.every).await;
        let piece: &[u8] = if self.sent_header {
            b"Q1,Q2\n"
        } else {
            self.sent_header = true;
            b"compound,taxon\n"
        };
        Ok(Some(ResponseBody::from(piece.to_vec())))
    }
}

#[tokio::test]
async fn an_export_that_never_finishes_ends_in_an_error_at_its_deadline() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(1024);
    let pump = pump_export_with_limit(
        DrippingUpstream {
            every: std::time::Duration::from_millis(5),
            sent_header: false,
        },
        tx,
        ExportFormat::Csv,
        false,
        // Each chunk arrives well inside this, so only the deadline can stop it.
        std::time::Duration::from_secs(5),
        std::time::Duration::from_millis(150),
        MAX_BUFFERED_EXPORT_BYTES,
    );
    let drain = async {
        let mut items = Vec::new();
        while let Some(item) = rx.recv().await {
            items.push(item);
        }
        items
    };
    let ((), items) = Box::pin(tokio::time::timeout(
        std::time::Duration::from_secs(10),
        async { tokio::join!(pump, drain) },
    ))
    .await
    .expect("the deadline, not this guard, must end the export");
    assert!(
        items.last().is_some_and(Result::is_err),
        "a stream cut off by the deadline must end in an error, got {} items",
        items.len()
    );
}

struct SlowChunkUpstream {
    delay: std::time::Duration,
}

impl HttpResponse for SlowChunkUpstream {
    fn status(&self) -> u16 {
        200
    }

    async fn bytes(self) -> Result<ResponseBody, FetchError> {
        Ok(ResponseBody::new())
    }

    async fn text(self) -> Result<String, FetchError> {
        Ok(String::new())
    }

    async fn chunk(&mut self) -> Result<Option<ResponseBody>, FetchError> {
        tokio::time::sleep(self.delay).await;
        Ok(None)
    }
}

fn test_state() -> AppState {
    let config = crate::config::AppConfig::from_provider(|name| match name {
        "REQUEST_TIMEOUT_MS" => Some("500".to_string()),
        _ => None,
    })
    .expect("test config");
    AppState::new(&config)
}

fn seed_export_key(state: &AppState, key: &str) {
    crate::state::export_cache_put(
        state,
        key.to_string(),
        crate::dto::ExportUrlResponse {
            query: "SELECT * WHERE { ?c ?p ?o }".into(),
            csv_url: String::new(),
            json_url: String::new(),
            rdf_url: String::new(),
            csv_gz_url: String::new(),
            json_gz_url: String::new(),
            rdf_gz_url: String::new(),
        },
    );
}

fn spawn_scripted_pump(
    permit: tokio::sync::OwnedSemaphorePermit,
    upstream_permit: tokio::sync::OwnedSemaphorePermit,
    response: lotus_search::testing::ScriptedResponse,
    tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    format: ExportFormat,
    compress: bool,
    chunk_timeout: std::time::Duration,
) {
    tokio::spawn(async move {
        let _held = (permit, upstream_permit);
        pump_export(response, tx, format, compress, chunk_timeout).await;
    });
}

#[tokio::test]
async fn export_file_with_sets_headers_for_gzip_and_plain_filename() {
    let state = test_state();
    seed_export_key(&state, "k1");

    // 1. Default compressed CSV export sets gzip headers and streams valid gzipped bytes.
    let script = lotus_search::testing::Scripted::new(vec![(200, "compound,taxon\nQ1,Q2\n")]);
    let resp = export_file_with(
        state.clone(),
        "k1".into(),
        "csv".into(),
        ExportFileQuery { filename: None },
        || Ok(script),
        spawn_scripted_pump,
    )
    .await
    .expect("compressed export failed");
    assert_eq!(resp.status(), StatusCode::OK, "expected 200 OK");
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/gzip"),
        "default export must advertise application/gzip"
    );
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok()),
        Some("attachment; filename=\"k1.csv.gz\""),
        "default export must name <key>.<ext>.gz"
    );
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("private, max-age=600"),
        "export must set Cache-Control"
    );
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("read compressed body");
    let mut plain = String::new();
    let mut decoder = flate2::read::GzDecoder::new(&body[..]);
    std::io::Read::read_to_string(&mut decoder, &mut plain).expect("valid gzip payload");
    assert_eq!(
        plain, "compound,taxon\nQ1,Q2\n",
        "decompressed CSV must match upstream body"
    );

    // 2. Explicit ?filename= disables gzip and sets the format's content-type.
    let script = lotus_search::testing::Scripted::new(vec![(200, "compound,taxon\nQ1,Q2\n")]);
    let resp = export_file_with(
        state,
        "k1".into(),
        "csv".into(),
        ExportFileQuery {
            filename: Some("custom.csv".into()),
        },
        || Ok(script),
        spawn_scripted_pump,
    )
    .await
    .expect("uncompressed export failed");
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some(ExportFormat::Csv.content_type()),
        "explicit filename must use format content type"
    );
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok()),
        Some("attachment; filename=\"custom.csv\""),
        "explicit filename must appear in Content-Disposition"
    );
    let plain_bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("read plain body");
    assert_eq!(
        plain_bytes.as_ref(),
        b"compound,taxon\nQ1,Q2\n",
        "uncompressed export must stream raw CSV bytes"
    );
}

#[tokio::test]
async fn export_file_with_maps_upstream_errors() {
    let state = test_state();
    seed_export_key(&state, "k1");

    // Client initialization error -> 502.
    let err = export_file_with(
        state.clone(),
        "k1".into(),
        "csv".into(),
        ExportFileQuery { filename: None },
        || -> Result<lotus_search::testing::Scripted, FetchError> {
            Err(FetchError::Network("tls init failed".into()))
        },
        spawn_scripted_pump,
    )
    .await
    .err();
    assert_eq!(
        err.map(|e| e.status),
        Some(StatusCode::BAD_GATEWAY),
        "HTTP client init failure must return 502"
    );

    // Upstream FetchError -> 502; upstream 503 -> 503.
    let err_net = export_file_with(
        state.clone(),
        "k1".into(),
        "csv".into(),
        ExportFileQuery { filename: None },
        // Twice: a network error is retried once under the transport policy.
        || Ok(lotus_search::testing::Scripted::new(vec![(0, ""), (0, "")])),
        spawn_scripted_pump,
    )
    .await
    .err();
    assert_eq!(
        err_net.map(|e| e.status),
        Some(StatusCode::BAD_GATEWAY),
        "network error must return 502"
    );
    let err_503 = export_file_with(
        state.clone(),
        "k1".into(),
        "csv".into(),
        ExportFileQuery { filename: None },
        // Twice: a 503 is retried once under the transport policy.
        || {
            Ok(lotus_search::testing::Scripted::new(vec![
                (503, "busy"),
                (503, "busy"),
            ]))
        },
        spawn_scripted_pump,
    )
    .await
    .err();
    assert_eq!(
        err_503.map(|e| e.status),
        Some(StatusCode::SERVICE_UNAVAILABLE),
        "upstream 503 must return 503"
    );

    // Request timeout during post -> 504 + metrics increment.
    let mut short_state = state;
    short_state.request_timeout = std::time::Duration::from_millis(10);
    let err_timeout = export_file_with(
        short_state.clone(),
        "k1".into(),
        "csv".into(),
        ExportFileQuery { filename: None },
        || Ok(HangingHttp),
        |_, _, _, _, _, _, _| {},
    )
    .await
    .err();
    assert_eq!(
        err_timeout.map(|e| e.status),
        Some(StatusCode::GATEWAY_TIMEOUT),
        "export post timeout must return 504"
    );
    assert_eq!(
        short_state.metrics.request_timeouts.load(Ordering::Relaxed),
        1,
        "export post timeout must increment request_timeouts"
    );
}

#[tokio::test]
async fn export_file_with_sheds_when_request_or_upstream_permits_exhausted() {
    let state = test_state();
    seed_export_key(&state, "k1");

    let req_permits = state.request_permits.available_permits();
    let held_reqs = state
        .request_permits
        .acquire_many(u32::try_from(req_permits).unwrap_or(u32::MAX))
        .await
        .expect("acquire request permits");
    let err_overloaded = export_file_with(
        state.clone(),
        "k1".into(),
        "csv".into(),
        ExportFileQuery { filename: None },
        || Ok(lotus_search::testing::Scripted::new(vec![])),
        spawn_scripted_pump,
    )
    .await
    .err();
    assert_eq!(
        err_overloaded.map(|e| e.status),
        Some(StatusCode::SERVICE_UNAVAILABLE),
        "saturated request permits must shed with 503"
    );
    drop(held_reqs);

    let mut shed_state = state;
    shed_state.upstream_queue_wait = std::time::Duration::from_millis(5);
    let up_permits = shed_state.upstream_permits.available_permits();
    let held_up = shed_state
        .upstream_permits
        .clone()
        .acquire_many_owned(u32::try_from(up_permits).unwrap_or(u32::MAX))
        .await
        .expect("acquire upstream permits");
    let err_up_shed = export_file_with(
        shed_state,
        "k1".into(),
        "csv".into(),
        ExportFileQuery { filename: None },
        || Ok(lotus_search::testing::Scripted::new(vec![])),
        spawn_scripted_pump,
    )
    .await
    .err();
    assert_eq!(
        err_up_shed.map(|e| e.status),
        Some(StatusCode::SERVICE_UNAVAILABLE),
        "saturated upstream permits must shed with 503"
    );
    drop(held_up);
}

#[tokio::test]
async fn pump_export_covers_disconnect_timeout_parse_failure_and_rdf() {
    // Client disconnects immediately -> pump aborts without sending an error.
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    drop(rx);
    pump_export(
        CompleteUpstream {
            pieces: ["compound,taxon\n", "Q1,Q2\n"].into(),
        },
        tx,
        ExportFormat::Csv,
        false,
        std::time::Duration::from_secs(1),
    )
    .await;

    // Upstream chunk timeout -> emits terminal error item.
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    pump_export(
        SlowChunkUpstream {
            delay: std::time::Duration::from_millis(50),
        },
        tx,
        ExportFormat::Csv,
        false,
        std::time::Duration::from_millis(5),
    )
    .await;
    let first = rx.recv().await;
    assert!(
        first.is_some_and(|res| res.is_err()),
        "chunk timeout must emit an error item on the stream"
    );

    // Unrecognized header during reader.finish -> emits terminal error item.
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    pump_export(
        CompleteUpstream {
            pieces: ["foo,bar\n", "1,2\n"].into(),
        },
        tx,
        ExportFormat::Json,
        false,
        std::time::Duration::from_secs(1),
    )
    .await;
    assert!(
        rx.recv().await.is_some_and(|res| res.is_err()),
        "parse failure during reader.finish must emit an error item"
    );

    // Complete RDF stream (uncompressed and compressed) + empty chunk + plain push_chunk disconnect.
    for compress in [false, true] {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        pump_export(
            CompleteUpstream {
                pieces: ["compound,taxon\n", "", "Q1,Q2\n"].into(),
            },
            tx,
            ExportFormat::Rdf,
            compress,
            std::time::Duration::from_secs(1),
        )
        .await;
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            let chunk = item.expect("unexpected RDF error");
            out.extend_from_slice(&chunk);
        }
        assert!(
            !out.is_empty(),
            "RDF export (compress={compress}) must emit non-empty bytes"
        );
    }

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(1);
    drop(rx);
    let mut none_encoder = None;
    assert!(
        matches!(
            push_chunk(&tx, &mut none_encoder, b"hello").await,
            PushStatus::ClientDisconnected
        ),
        "push_chunk without encoder on closed channel must return ClientDisconnected"
    );
    assert!(
        matches!(
            push_chunk(&tx, &mut none_encoder, b"").await,
            PushStatus::Sent
        ),
        "push_chunk with empty data must short-circuit to Sent"
    );
    assert_eq!(
        check_upstream_status(408).err().map(|e| e.status),
        Some(StatusCode::GATEWAY_TIMEOUT),
        "408 must map to GATEWAY_TIMEOUT"
    );
    assert_eq!(
        check_upstream_status(204).ok(),
        Some(()),
        "204 must be accepted as 2xx"
    );
    assert_eq!(
        sanitized_attachment(None),
        None,
        "missing filename must return None"
    );
}

#[tokio::test]
async fn buffered_export_aborts_when_raw_csv_exceeds_limit() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let pump = pump_export_with_limit(
        CompleteUpstream {
            pieces: [
                "compound,taxon\n",
                "Q1,Q2\n",
                "Q3,Q4\n",
                "Q5,Q6\n",
                "Q7,Q8\n",
            ]
            .into(),
        },
        tx,
        ExportFormat::Json,
        false,
        std::time::Duration::from_secs(5),
        std::time::Duration::from_secs(60),
        32,
    );
    let drain = async {
        let mut items = Vec::new();
        while let Some(item) = rx.recv().await {
            items.push(item);
        }
        items
    };
    let ((), items) = tokio::join!(pump, drain);
    assert!(
        items.last().is_some_and(Result::is_err),
        "oversized buffered export must terminate with error, got {} items",
        items.len()
    );
}

/// A failed CSV export keeps its held-back end: the client gets the error,
/// not the last bytes of a body that never completed.
#[tokio::test]
async fn a_failed_csv_export_does_not_release_its_held_tail() {
    let sent = run(ExportFormat::Csv, false).await;
    let delivered: usize = sent
        .iter()
        .filter_map(|item| item.as_ref().ok())
        .map(Bytes::len)
        .sum();
    assert_eq!(delivered, 0, "{sent:?}");
}

/// Only what lies before the last window is forwarded; the window waits.
#[tokio::test]
async fn forwarding_holds_back_exactly_the_tail_window() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let mut encoder = None;
    let mut held = Vec::new();

    let small = Bytes::from(vec![b'a'; 5]);
    let outcome =
        forward_holding_tail(&tx, &mut encoder, &mut held, small, ExportFormat::Csv).await;
    assert!(matches!(outcome, PumpOutcome::Continue));
    assert!(
        rx.try_recv().is_err(),
        "nothing leaves while it all fits the window"
    );

    let big = Bytes::from(vec![b'b'; TRUNCATION_TAIL_WINDOW + 10]);
    let outcome = forward_holding_tail(&tx, &mut encoder, &mut held, big, ExportFormat::Csv).await;
    assert!(matches!(outcome, PumpOutcome::Continue));
    let mut released = Vec::new();
    while let Ok(item) = rx.try_recv() {
        released.extend_from_slice(&item.expect("not an error"));
    }
    assert_eq!(released.len(), 15);
    assert_eq!(held.len(), TRUNCATION_TAIL_WINDOW);
}

#[tokio::test]
async fn push_chunk_gzip_buffers_below_threshold_and_flushes_at_exact_threshold() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    // Pre-seed the backing Vec so after the 10-byte gzip header is emitted, length lands in
    // (1056, 32768) — defeating 32+1024, 32/1024, `==`, and `>` without waiting for a deflate block.
    let mut enc = Some(GzEncoder::new(vec![0u8; 4096], Compression::fast()));
    assert!(matches!(
        push_chunk(&tx, &mut enc, b"a").await,
        PushStatus::Sent
    ));
    let buffered_len = enc.as_ref().expect("encoder").get_ref().len();
    assert!(
        buffered_len > 32 + 1024 && buffered_len < GZIP_FLUSH_THRESHOLD_BYTES,
        "expected compressed buffer in (1056, 32768), got {buffered_len}"
    );
    assert!(
        rx.try_recv().is_err(),
        "gzip buffer below 32 KiB must not flush early"
    );

    // Exact boundary: after the 10-byte gzip header, `get_ref().len() == GZIP_FLUSH_THRESHOLD_BYTES`
    // must flush (kills `< -> <=`).
    let mut exact = Some(GzEncoder::new(
        vec![0u8; GZIP_FLUSH_THRESHOLD_BYTES - 10],
        Compression::fast(),
    ));
    assert!(matches!(
        push_chunk(&tx, &mut exact, b"a").await,
        PushStatus::Sent
    ));
    assert!(
        rx.try_recv().is_ok(),
        "gzip buffer at exact 32 KiB threshold must flush"
    );
}
