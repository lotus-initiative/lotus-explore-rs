// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Canned chunked HTTP response handle for scripted transport tests.

use std::num::NonZeroUsize;
use std::time::Duration;

use bytes::Bytes;

use crate::{
    BodyChunks, ChunkFuture, ChunkedBody, FetchError, HttpResponse, ResponseBody, TruncationReason,
};

/// Canned [`HttpResponse`] returned by [`Scripted`](super::Scripted).
#[derive(Debug)]
pub struct ScriptedResponse {
    status: u16,
    stream: ChunkCursor,
    retry_after: Option<Duration>,
}

impl ScriptedResponse {
    pub(super) fn new(status: u16, body: &str, chunk_size: usize) -> Self {
        Self {
            status,
            stream: ChunkCursor::new(body, chunk_size),
            retry_after: None,
        }
    }

    pub(super) const fn with_retry_after(mut self, wait: Option<Duration>) -> Self {
        self.retry_after = wait;
        self
    }

    /// Ends the body with a dropped connection instead of a clean end.
    pub(super) const fn cut_short(mut self, cut: bool) -> Self {
        self.stream.cut_short = cut;
        self
    }
}

impl HttpResponse for ScriptedResponse {
    fn status(&self) -> u16 {
        self.status
    }

    fn retry_after(&self) -> Option<Duration> {
        self.retry_after
    }

    async fn bytes(self) -> Result<ResponseBody, FetchError> {
        Ok(self.stream.payload)
    }

    async fn text(self) -> Result<String, FetchError> {
        Ok(String::from_utf8_lossy(&self.stream.payload).into_owned())
    }

    async fn chunk(&mut self) -> Result<Option<ResponseBody>, FetchError> {
        self.stream.next_or_cut()
    }

    fn into_chunks(self) -> Result<ChunkedBody, FetchError> {
        Ok(Box::new(self.stream))
    }
}

#[derive(Debug)]
struct ChunkCursor {
    payload: Bytes,
    step: usize,
    offset: usize,
    cut_short: bool,
}

impl ChunkCursor {
    fn new(text: &str, max_chunk: usize) -> Self {
        let payload = Bytes::copy_from_slice(text.as_bytes());
        let step = NonZeroUsize::new(max_chunk).map_or(payload.len(), NonZeroUsize::get);
        Self {
            payload,
            step,
            offset: 0,
            cut_short: false,
        }
    }

    fn next_slice(&mut self) -> Option<Bytes> {
        if self.offset >= self.payload.len() {
            return None;
        }
        let end = self
            .offset
            .saturating_add(self.step)
            .min(self.payload.len());
        let slice = self.payload.slice(self.offset..end);
        self.offset = end;
        Some(slice)
    }

    fn next_or_cut(&mut self) -> Result<Option<Bytes>, FetchError> {
        match self.next_slice() {
            None if self.cut_short => Err(FetchError::Truncated {
                bytes_read: u64::try_from(self.payload.len()).unwrap_or(u64::MAX),
                reason: TruncationReason::ClosedEarly,
            }),
            next => Ok(next),
        }
    }
}

impl BodyChunks for ChunkCursor {
    fn next_chunk(&mut self) -> ChunkFuture<'_> {
        Box::pin(async move { self.next_or_cut() })
    }
}
