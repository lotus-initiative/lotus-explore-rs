// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `reqwest`-backed HTTP transport implementation.

#[cfg(target_arch = "wasm32")]
mod wasm;

use std::fmt;
use std::sync::OnceLock;
use std::time::Duration;

use thiserror::Error;

#[cfg(not(target_arch = "wasm32"))]
use crate::{BodyChunks, ChunkFuture};
use crate::{ChunkedBody, FetchError, Http, HttpResponse, ResponseBody, TruncationReason};

#[cfg(target_arch = "wasm32")]
use wasm::{BrowserChunkStream, read_response_bytes, read_response_text, send_builder};
#[cfg(target_arch = "wasm32")]
pub use wasm::{sleep_wall_clock, wait_deadline, yield_to_browser};

/// Maximum idle interval permitted between consecutive streamed body chunks.
pub const STREAM_STALL_TIMEOUT: Duration = Duration::from_secs(45);

const CONNECTION_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

/// Sleeps asynchronously for `duration` using the native timer runtime.
#[cfg(not(target_arch = "wasm32"))]
pub async fn sleep_wall_clock(duration: Duration) {
    tokio::time::sleep(duration).await;
}

#[derive(Debug, Error)]
#[error("failed to initialise HTTP client: {0}")]
struct ClientInitError(#[from] reqwest::Error);

/// Shared `reqwest`-backed HTTP client using a process-wide connection pool.
#[derive(Clone, Copy)]
pub struct ReqwestClient(&'static reqwest::Client);

impl fmt::Debug for ReqwestClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReqwestClient")
    }
}

impl ReqwestClient {
    /// Returns the shared [`ReqwestClient`], initialising the underlying pool on first call.
    ///
    /// # Errors
    /// Returns [`FetchError::Network`] if the HTTP client or TLS backend fails to initialise.
    pub fn new() -> Result<Self, FetchError> {
        static SHARED: OnceLock<Result<reqwest::Client, ClientInitError>> = OnceLock::new();
        match SHARED.get_or_init(init_client) {
            Ok(client) => Ok(Self(client)),
            Err(err) => Err(FetchError::Network(err.to_string())),
        }
    }
}

impl Http for ReqwestClient {
    type Response = reqwest::Response;

    fn cooldowns(&self) -> Option<&'static crate::Cooldowns> {
        Some(&crate::SHARED_COOLDOWNS)
    }

    async fn pause(&self, duration: Duration) -> bool {
        sleep_wall_clock(duration).await;
        true
    }

    async fn post(
        &self,
        endpoint: &str,
        accept: &str,
        body: String,
    ) -> Result<reqwest::Response, FetchError> {
        self.post_form(endpoint, accept, body, &[]).await
    }

    async fn post_form(
        &self,
        endpoint: &str,
        accept: &str,
        body: String,
        headers: &[(&str, String)],
    ) -> Result<reqwest::Response, FetchError> {
        let mut req = self
            .0
            .post(endpoint)
            .header("Accept", accept)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body);
        for (name, value) in headers {
            req = req.header(*name, value);
        }
        send_builder(req).await
    }

    async fn post_json(&self, url: &str, body: String) -> Result<reqwest::Response, FetchError> {
        let req = self
            .0
            .post(url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .body(body);
        send_builder(req).await
    }

    async fn get(&self, url: &str, accept: &str) -> Result<reqwest::Response, FetchError> {
        let req = self.0.get(url).header("Accept", accept);
        send_builder(req).await
    }
}

impl HttpResponse for reqwest::Response {
    fn status(&self) -> u16 {
        self.status().as_u16()
    }

    fn retry_after(&self) -> Option<Duration> {
        // Only the delta-seconds form; an HTTP date is rare here and the body's
        // own hint, or the default cooldown, covers it.
        self.headers()
            .get(reqwest::header::RETRY_AFTER)?
            .to_str()
            .ok()?
            .trim()
            .parse::<u64>()
            .ok()
            .map(Duration::from_secs)
    }

    async fn bytes(self) -> Result<ResponseBody, FetchError> {
        read_response_bytes(self).await
    }

    async fn text(self) -> Result<String, FetchError> {
        read_response_text(self).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn chunk(&mut self) -> Result<Option<ResponseBody>, FetchError> {
        self.chunk()
            .await
            .map_err(|err| FetchError::Network(err.to_string()))
    }

    fn into_chunks(self) -> Result<ChunkedBody, FetchError> {
        #[cfg(target_arch = "wasm32")]
        {
            Ok(Box::new(BrowserChunkStream::new(self)))
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            Ok(Box::new(NativeChunkStream {
                response: self,
                meter: StreamMeter::default(),
            }))
        }
    }
}

#[derive(Debug, Default)]
struct StreamMeter {
    received: u64,
}

impl StreamMeter {
    const fn note_chunk(&mut self, piece: Option<ResponseBody>) -> Option<ResponseBody> {
        if let Some(bytes) = &piece {
            self.received += bytes.len() as u64;
        }
        piece
    }

    const fn stalled(&self) -> FetchError {
        FetchError::Truncated {
            bytes_read: self.received,
            reason: TruncationReason::Stalled,
        }
    }

    fn transport_failed(&self, detail: String) -> FetchError {
        if self.received > 0 {
            FetchError::Truncated {
                bytes_read: self.received,
                reason: TruncationReason::ClosedEarly,
            }
        } else {
            FetchError::Network(detail)
        }
    }
}

fn init_client() -> Result<reqwest::Client, ClientInitError> {
    #[cfg(target_arch = "wasm32")]
    {
        Ok(reqwest::Client::builder().build()?)
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        Ok(reqwest::Client::builder()
            .user_agent(crate::CLIENT_ID)
            .connect_timeout(Duration::from_secs(8))
            .read_timeout(CONNECTION_IDLE_TIMEOUT)
            .pool_idle_timeout(Duration::from_secs(90))
            .pool_max_idle_per_host(32)
            .tcp_keepalive(Duration::from_secs(30))
            .gzip(true)
            .build()?)
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct NativeChunkStream {
    response: reqwest::Response,
    meter: StreamMeter,
}

#[cfg(not(target_arch = "wasm32"))]
impl BodyChunks for NativeChunkStream {
    fn next_chunk(&mut self) -> ChunkFuture<'_> {
        Box::pin(async {
            let chunk = tokio::time::timeout(STREAM_STALL_TIMEOUT, self.response.chunk())
                .await
                .map_err(|_| self.meter.stalled())?
                .map_err(|err| self.meter.transport_failed(err.to_string()))?;
            Ok(self.meter.note_chunk(chunk))
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn send_builder(req: reqwest::RequestBuilder) -> Result<reqwest::Response, FetchError> {
    req.send()
        .await
        .map_err(|err| FetchError::Network(err.to_string()))
}

#[cfg(not(target_arch = "wasm32"))]
async fn read_response_bytes(response: reqwest::Response) -> Result<ResponseBody, FetchError> {
    response
        .bytes()
        .await
        .map_err(|err| FetchError::Network(err.to_string()))
}

#[cfg(not(target_arch = "wasm32"))]
async fn read_response_text(response: reqwest::Response) -> Result<String, FetchError> {
    response
        .text()
        .await
        .map_err(|err| FetchError::Network(err.to_string()))
}

#[cfg(test)]
mod tests;
