// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! What an export stream does when its upstream body stops part way.
#![expect(
    clippy::unused_async_trait_impl,
    reason = "`HttpResponse` is an AFIT: the `async fn` spelling is fixed by the trait"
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
        Some("rsum; evil.csv"),
        "non-ASCII bytes and control chars must be stripped from attachment filenames"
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
fn log_pump_warn_emits_warning_log_record() {
    use std::sync::atomic::{AtomicBool, Ordering};

    struct WarnSpy;
    static WARNED: AtomicBool = AtomicBool::new(false);

    impl log::Log for WarnSpy {
        fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
            metadata.level() <= log::Level::Warn
        }

        fn log(&self, record: &log::Record<'_>) {
            if record.level() == log::Level::Warn
                && record.args().to_string().contains("state=parse_failed")
            {
                WARNED.store(true, Ordering::SeqCst);
            }
        }

        fn flush(&self) {}
    }

    static SPY: WarnSpy = WarnSpy;
    if log::set_logger(&SPY).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    WARNED.store(false, Ordering::SeqCst);
    log_pump_warn(ExportFormat::Csv, "parse_failed", &"bad row");
    assert!(
        WARNED.load(Ordering::SeqCst),
        "log_pump_warn must emit a Warn log record containing the failure state"
    );
}
