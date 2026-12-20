// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Browser `wasm32` request timeouts and chunked response streaming.

mod clock;
mod pacing;
mod primitives;

use std::future::Future;
use std::pin::Pin;

use futures::future::{Either, select};
use futures::{FutureExt as _, Stream, StreamExt as _};

use super::{CONNECTION_IDLE_TIMEOUT, STREAM_STALL_TIMEOUT, StreamMeter};
use crate::{BodyChunks, ChunkFuture, FetchError, ResponseBody};

use crate::transport::now_ms as current_epoch_ms;
pub use clock::{sleep_wall_clock, wait_deadline, yield_to_browser};
use pacing::{YieldCadence, is_document_hidden};

async fn race_idle_timeout<T, F>(fut: F, phase: &str) -> Result<T, FetchError>
where
    F: Future<Output = Result<T, reqwest::Error>>,
{
    let deadline = wait_deadline(CONNECTION_IDLE_TIMEOUT);
    futures::pin_mut!(fut);
    futures::pin_mut!(deadline);
    match select(fut, deadline).await {
        Either::Left((result, _)) => result.map_err(|err| FetchError::Network(err.to_string())),
        Either::Right(((), _)) => Err(FetchError::Network(format!("request timed out {phase}"))),
    }
}

pub(super) async fn send_builder(
    req: reqwest::RequestBuilder,
) -> Result<reqwest::Response, FetchError> {
    race_idle_timeout(req.send(), "while waiting for response headers").await
}

pub(super) async fn read_response_bytes(
    response: reqwest::Response,
) -> Result<ResponseBody, FetchError> {
    race_idle_timeout(response.bytes(), "while reading response body").await
}

pub(super) async fn read_response_text(response: reqwest::Response) -> Result<String, FetchError> {
    race_idle_timeout(response.text(), "while reading response body").await
}

pub(super) struct BrowserChunkStream {
    stream: Pin<Box<dyn Stream<Item = Result<ResponseBody, reqwest::Error>>>>,
    meter: StreamMeter,
    cadence: YieldCadence,
}

impl BrowserChunkStream {
    pub(super) fn new(response: reqwest::Response) -> Self {
        Self {
            stream: Box::pin(response.bytes_stream()),
            meter: StreamMeter::default(),
            cadence: YieldCadence::new(current_epoch_ms()),
        }
    }

    fn record_outcome(
        &mut self,
        item: Option<Result<ResponseBody, reqwest::Error>>,
    ) -> Result<Option<ResponseBody>, FetchError> {
        let chunk = item
            .transpose()
            .map_err(|err| self.meter.transport_failed(err.to_string()))?;
        if let Some(bytes) = &chunk {
            self.cadence.record(bytes.len());
        }
        Ok(self.meter.note_chunk(chunk))
    }
}

impl BodyChunks for BrowserChunkStream {
    fn next_chunk(&mut self) -> ChunkFuture<'_> {
        Box::pin(async {
            if self.cadence.due(current_epoch_ms(), is_document_hidden()) {
                yield_to_browser().await;
                self.cadence.mark_done(current_epoch_ms());
            }

            let mut next_item = self.stream.next();
            if let Some(ready) = (&mut next_item).now_or_never() {
                return self.record_outcome(ready);
            }

            let stall = wait_deadline(STREAM_STALL_TIMEOUT);
            futures::pin_mut!(next_item);
            futures::pin_mut!(stall);
            match select(next_item, stall).await {
                Either::Left((item, _)) => self.record_outcome(item),
                Either::Right(((), _)) => Err(self.meter.stalled()),
            }
        })
    }
}
