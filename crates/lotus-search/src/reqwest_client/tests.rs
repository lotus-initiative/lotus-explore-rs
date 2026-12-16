// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `reqwest_client` stream metering and idle-timeout behavior.

#![allow(clippy::expect_used)]

use super::*;
#[cfg(not(target_arch = "wasm32"))]
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
#[cfg(not(target_arch = "wasm32"))]
use tokio::net::{TcpListener, TcpStream};

#[test]
fn stream_meter_distinguishes_zero_byte_network_error_from_truncation() {
    let zero = StreamMeter::default().transport_failed("connection reset".into());
    assert_eq!(zero, FetchError::Network("connection reset".into()));
    assert!(zero.is_retryable());

    let one = StreamMeter { received: 1 }.transport_failed("x".into());
    assert!(one.is_truncated());
    assert!(!one.is_retryable());

    let partial = StreamMeter { received: 4096 }.transport_failed("connection reset".into());
    assert_eq!(
        partial,
        FetchError::Truncated {
            bytes_read: 4096,
            reason: TruncationReason::ClosedEarly,
        }
    );
}

#[test]
fn stream_meter_counts_arrived_chunks_and_reports_stall_progress() {
    let mut meter = StreamMeter::default();
    assert_eq!(
        meter
            .note_chunk(Some(ResponseBody::from_static(b"abc")))
            .as_deref(),
        Some(&b"abc"[..])
    );
    assert_eq!(
        meter
            .note_chunk(Some(ResponseBody::from_static(b"de")))
            .as_deref(),
        Some(&b"de"[..])
    );
    assert_eq!(meter.note_chunk(None), None);
    assert_eq!(meter.received, 5);
    assert_eq!(
        meter.stalled(),
        FetchError::Truncated {
            bytes_read: 5,
            reason: TruncationReason::Stalled,
        }
    );
}

#[test]
fn connection_idle_timeout_outlasts_wdqs_query_limit() {
    assert!(CONNECTION_IDLE_TIMEOUT > Duration::from_secs(60));
}

#[cfg(not(target_arch = "wasm32"))]
const TRICKLE: &[&str] = &[
    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
    "1\r\na\r\n",
    "1\r\nb\r\n",
    "1\r\nc\r\n",
    "1\r\nd\r\n",
    "1\r\ne\r\n",
    "0\r\n\r\n",
];

#[cfg(not(target_arch = "wasm32"))]
fn idle_bounded_client(idle: Duration) -> ReqwestClient {
    let client = reqwest::Client::builder()
        .user_agent(crate::CLIENT_ID)
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(idle)
        .build()
        .expect("a client");
    ReqwestClient(Box::leak(Box::new(client)))
}

#[cfg(not(target_arch = "wasm32"))]
async fn read_request(stream: &mut TcpStream) {
    let mut received = Vec::new();
    let mut buf = [0_u8; 1024];
    loop {
        if let Some(head_end) = received.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(received.get(..head_end).unwrap_or_default());
            let length = head
                .to_ascii_lowercase()
                .lines()
                .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok())
                .unwrap_or(0_usize);
            if received.len() >= head_end + 4 + length {
                break;
            }
        }
        let n = stream.read(&mut buf).await.expect("a read");
        if n == 0 {
            break;
        }
        received.extend(buf.iter().take(n));
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn serve_paced(
    parts: &'static [&'static str],
    pause: Duration,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free loopback port");
    let url = format!(
        "http://{}/sparql",
        listener.local_addr().expect("bound addr")
    );
    let server = tokio::spawn(async move {
        let (mut stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .expect("accept within timeout")
            .expect("accepted connection");
        read_request(&mut stream).await;
        for part in parts {
            stream.write_all(part.as_bytes()).await.expect("write");
            stream.flush().await.expect("flush");
            tokio::time::sleep(pause).await;
        }
    });
    (url, server)
}

#[cfg(not(target_arch = "wasm32"))]
#[tokio::test]
async fn a_slow_body_that_keeps_moving_is_read_whole() {
    let (url, server) = serve_paced(TRICKLE, Duration::from_millis(120)).await;
    let client = idle_bounded_client(Duration::from_millis(400));

    let response = client
        .post(&url, "text/csv", "query=ASK%7B%7D".to_owned())
        .await
        .expect("a response");
    let mut chunks = response.into_chunks().expect("native responses stream");
    let mut body = Vec::new();
    while let Some(piece) = chunks.next_chunk().await.expect("chunk") {
        body.extend_from_slice(&piece);
    }
    assert_eq!(body, b"abcde");
    server.await.expect("server finished");
}

#[cfg(not(target_arch = "wasm32"))]
#[tokio::test]
async fn a_body_that_goes_quiet_past_the_idle_deadline_fails() {
    let (url, server) = serve_paced(TRICKLE, Duration::from_millis(500)).await;
    let client = idle_bounded_client(Duration::from_millis(150));

    let outcome = match client
        .post(&url, "text/csv", "query=ASK%7B%7D".to_owned())
        .await
    {
        Ok(response) => {
            let mut chunks = response.into_chunks().expect("native responses stream");
            let mut res = Ok(());
            for _ in 0..16 {
                match chunks.next_chunk().await {
                    Ok(Some(_)) => {}
                    Ok(None) => break,
                    Err(err) => {
                        res = Err(err);
                        break;
                    }
                }
            }
            res
        }
        Err(err) => Err(err),
    };
    assert!(outcome.is_err());
    server.abort();
}

#[cfg(not(target_arch = "wasm32"))]
const REFUSED_WITH_HINT: &[&str] =
    &["HTTP/1.1 429 Too Many Requests\r\nRetry-After: 7\r\nContent-Length: 0\r\n\r\n"];

#[cfg(not(target_arch = "wasm32"))]
const REFUSED_WITHOUT_HINT: &[&str] =
    &["HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\n\r\n"];

#[cfg(not(target_arch = "wasm32"))]
async fn retry_after_of(parts: &'static [&'static str]) -> Option<Duration> {
    let (url, server) = serve_paced(parts, Duration::ZERO).await;
    let client = idle_bounded_client(Duration::from_secs(5));
    let response = client
        .post(&url, "text/csv", "query=ASK%7B%7D".to_owned())
        .await
        .expect("a response");
    assert_eq!(HttpResponse::status(&response), 429);
    let hint = HttpResponse::retry_after(&response);
    drop(response);
    server.await.expect("server finished");
    hint
}

#[cfg(not(target_arch = "wasm32"))]
#[tokio::test]
async fn a_retry_after_header_in_seconds_is_read_and_its_absence_is_none() {
    assert_eq!(
        retry_after_of(REFUSED_WITH_HINT).await,
        Some(Duration::from_secs(7))
    );
    assert_eq!(retry_after_of(REFUSED_WITHOUT_HINT).await, None);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_real_client_shares_the_process_wide_cooldowns() {
    let client = idle_bounded_client(Duration::from_secs(5));
    let shared: &'static crate::Cooldowns = &crate::SHARED_COOLDOWNS;
    assert!(client.cooldowns().is_some_and(|c| std::ptr::eq(c, shared)));
}
