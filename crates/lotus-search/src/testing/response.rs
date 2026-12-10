// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Canned chunked HTTP response handle for scripted transport tests.

use std::num::NonZeroUsize;

use bytes::Bytes;

use crate::{BodyChunks, ChunkFuture, ChunkedBody, FetchError, HttpResponse, ResponseBody};

/// Canned [`HttpResponse`] returned by [`Scripted`](super::Scripted).
#[derive(Debug)]
pub struct ScriptedResponse {
    status: u16,
    stream: ChunkCursor,
}

impl ScriptedResponse {
    pub(super) fn new(status: u16, body: &str, chunk_size: usize) -> Self {
        Self {
            status,
            stream: ChunkCursor::new(body, chunk_size),
        }
    }
}

impl HttpResponse for ScriptedResponse {
    fn status(&self) -> u16 {
        self.status
    }

    async fn bytes(self) -> Result<ResponseBody, FetchError> {
        Ok(self.stream.payload)
    }

    async fn text(self) -> Result<String, FetchError> {
        Ok(String::from_utf8_lossy(&self.stream.payload).into_owned())
    }

    async fn chunk(&mut self) -> Result<Option<ResponseBody>, FetchError> {
        Ok(self.stream.next_slice())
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
}

impl ChunkCursor {
    fn new(text: &str, max_chunk: usize) -> Self {
        let payload = Bytes::copy_from_slice(text.as_bytes());
        let step = NonZeroUsize::new(max_chunk).map_or(payload.len(), NonZeroUsize::get);
        Self {
            payload,
            step,
            offset: 0,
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
}

impl BodyChunks for ChunkCursor {
    fn next_chunk(&mut self) -> ChunkFuture<'_> {
        Box::pin(async move { Ok(self.next_slice()) })
    }
}
