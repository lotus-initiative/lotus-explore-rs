// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The public-API loopback socket tests for `reqwest_client`, restored from
//! `src/reqwest_client/tests.rs`.

#![allow(clippy::expect_used)]

use lotus_search::reqwest_client::{ReqwestClient, sleep_wall_clock};
use lotus_search::{FetchError, Http, HttpResponse, ResponseBody, TruncationReason};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

#[test]
fn the_client_names_itself_and_not_its_internals() {
    let client = ReqwestClient::new().expect("a client builds without a network");
    assert_eq!(format!("{client:?}"), "ReqwestClient");
}

const ACCEPT_WITHIN: Duration = Duration::from_secs(5);

async fn serve_once(parts: &'static [&'static str]) -> (String, tokio::task::JoinHandle<String>) {
    serve_paced(parts, Duration::from_millis(20)).await
}

async fn serve_paced(
    parts: &'static [&'static str],
    pause: Duration,
) -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free loopback port");
    let url = format!(
        "http://{}/sparql",
        listener.local_addr().expect("the bound address")
    );
    let server = tokio::spawn(async move {
        let (mut stream, _) = tokio::time::timeout(ACCEPT_WITHIN, listener.accept())
            .await
            .expect("a connection within the accept timeout")
            .expect("an accepted connection");
        let request = read_request(&mut stream).await;
        for part in parts {
            stream.write_all(part.as_bytes()).await.expect("a write");
            stream.flush().await.expect("a flush");
            tokio::time::sleep(pause).await;
        }
        request
    });
    (url, server)
}

async fn read_request(stream: &mut TcpStream) -> String {
    let mut received = Vec::new();
    let mut buffer = [0_u8; 1024];
    while !is_complete(&received) {
        let n = stream.read(&mut buffer).await.expect("a read");
        if n == 0 {
            break;
        }
        received.extend(buffer.iter().take(n));
    }
    String::from_utf8_lossy(&received).into_owned()
}

fn is_complete(received: &[u8]) -> bool {
    let Some(head_end) = received.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(received.get(..head_end).unwrap_or_default());
    let length = head
        .to_ascii_lowercase()
        .lines()
        .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok())
        .unwrap_or(0_usize);
    received.len() >= head_end + 4 + length
}

#[derive(Debug, PartialEq)]
struct Drained {
    body: Vec<u8>,
    end: Result<(), FetchError>,
}

async fn drain(mut next: impl AsyncFnMut() -> Result<Option<ResponseBody>, FetchError>) -> Drained {
    let mut body = Vec::new();
    for _ in 0..16 {
        match next().await {
            Ok(Some(chunk)) => body.extend_from_slice(&chunk),
            Ok(None) => return Drained { body, end: Ok(()) },
            Err(e) => return Drained { body, end: Err(e) },
        }
    }
    Drained {
        body,
        end: Err(FetchError::Parse("no end of body after 16 chunks".into())),
    }
}

const IN_TWO_PIECES: &[&str] = &[
    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n",
    "2\r\nde\r\n0\r\n\r\n",
];

#[tokio::test]
async fn the_status_and_text_are_what_the_server_sent() {
    let (url, server) =
        serve_once(&["HTTP/1.1 418 I'm a teapot\r\nContent-Length: 5\r\n\r\nhello"]).await;
    let client = ReqwestClient::new().expect("a client");

    let response = client.get(&url, "text/csv").await.expect("a response");

    assert_eq!(HttpResponse::status(&response), 418);
    assert_eq!(HttpResponse::text(response).await, Ok("hello".to_owned()));
    let request = server.await.expect("the server finished");
    assert!(
        request.starts_with("GET /sparql HTTP/1.1\r\n"),
        "a GET to the path asked for: {request}"
    );
    assert!(
        request.contains("accept: text/csv\r\n"),
        "the accept header reaches the wire: {request}"
    );
}

#[tokio::test]
async fn native_requests_send_a_user_agent_header() {
    let (url, server) = serve_once(&["HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"]).await;
    let client = ReqwestClient::new().expect("a client");

    let response = client
        .post_form(&url, "text/csv", "query=ASK%7B%7D".to_owned(), &[])
        .await
        .expect("a response");

    assert_eq!(HttpResponse::status(&response), 200);
    let request = server.await.expect("the server finished");
    let expected = format!(
        "user-agent: lotus-explore-rs/{} (+https://github.com/lotus-initiative/lotus-explore-rs)\r\n",
        env!("CARGO_PKG_VERSION")
    );
    assert!(
        request
            .to_ascii_lowercase()
            .contains(&expected.to_ascii_lowercase()),
        "native HTTP client must identify itself via User-Agent for WDQS v2: {request}"
    );
}

#[tokio::test]
async fn the_bytes_are_what_the_server_sent() {
    let (url, server) = serve_once(&["HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello"]).await;
    let client = ReqwestClient::new().expect("a client");

    let response = client
        .post_json(&url, r#"{"q":1}"#.to_owned())
        .await
        .expect("a response");

    assert_eq!(
        HttpResponse::bytes(response).await,
        Ok(ResponseBody::from_static(b"hello"))
    );
    let request = server.await.expect("the server finished");
    assert!(
        request.contains("content-type: application/json\r\n"),
        "a JSON body says so: {request}"
    );
    assert!(
        request.ends_with("\r\n\r\n{\"q\":1}"),
        "and is sent as given: {request}"
    );
}

#[tokio::test]
async fn a_body_read_a_chunk_at_a_time_arrives_whole_and_then_ends() {
    let (url, server) = serve_once(IN_TWO_PIECES).await;
    let client = ReqwestClient::new().expect("a client");

    let mut response = client
        .post_form(
            &url,
            "text/csv",
            "query=ASK%7B%7D".to_owned(),
            &[("api-user-agent", "lotus-test".to_owned())],
        )
        .await
        .expect("a response");

    assert_eq!(
        drain(async || HttpResponse::chunk(&mut response).await).await,
        Drained {
            body: b"abcde".to_vec(),
            end: Ok(()),
        }
    );
    let request = server.await.expect("the server finished");
    assert!(
        request.contains("api-user-agent: lotus-test\r\n"),
        "a header the caller adds reaches the wire: {request}"
    );
    assert!(
        request.ends_with("\r\n\r\nquery=ASK%7B%7D"),
        "and the form is sent as given: {request}"
    );
}

#[tokio::test]
async fn a_streamed_body_arrives_whole_and_then_ends() {
    let (url, server) = serve_once(IN_TWO_PIECES).await;
    let client = ReqwestClient::new().expect("a client");

    let response = client
        .post(&url, "text/csv", "query=ASK%7B%7D".to_owned())
        .await
        .expect("a response");
    let mut chunks = response.into_chunks().expect("native responses stream");

    assert_eq!(
        drain(async || chunks.next_chunk().await).await,
        Drained {
            body: b"abcde".to_vec(),
            end: Ok(()),
        }
    );
    server.await.expect("the server finished");
}

#[tokio::test]
async fn a_body_that_stops_partway_says_how_far_it_got() {
    let (url, server) = serve_once(&["HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabcd"]).await;
    let client = ReqwestClient::new().expect("a client");

    let response = client
        .post(&url, "text/csv", "query=ASK%7B%7D".to_owned())
        .await
        .expect("a response");
    let mut chunks = response.into_chunks().expect("native responses stream");
    server.await.expect("the server finished and closed");

    assert_eq!(
        drain(async || chunks.next_chunk().await).await,
        Drained {
            body: b"abcd".to_vec(),
            end: Err(FetchError::Truncated {
                bytes_read: 4,
                reason: TruncationReason::ClosedEarly,
            }),
        }
    );
}

#[tokio::test]
async fn sleep_wall_clock_waits_for_requested_duration() {
    let start = std::time::Instant::now();
    sleep_wall_clock(Duration::from_millis(25)).await;
    assert!(
        start.elapsed() >= Duration::from_millis(20),
        "sleep_wall_clock returned early ({:?})",
        start.elapsed()
    );
}

/// The real client has a clock: it waits as long as asked, then says so.
#[tokio::test]
async fn a_pause_waits_the_whole_duration() {
    let client = ReqwestClient::new().expect("the client builds without a request");
    let start = std::time::Instant::now();

    assert!(client.pause(Duration::from_millis(40)).await);
    assert!(start.elapsed() >= Duration::from_millis(40));
}
