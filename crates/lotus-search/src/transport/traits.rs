// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Transport-independent HTTP client, response, and chunk stream traits.

use std::future::Future;
use std::pin::Pin;

use bytes::Bytes;

use super::cooldown::Cooldowns;
use super::errors::FetchError;

/// Unparsed HTTP response payload.
pub type ResponseBody = Bytes;

/// Future producing the next streamed response chunk.
#[cfg(not(target_arch = "wasm32"))]
pub type ChunkFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<ResponseBody>, FetchError>> + Send + 'a>>;

/// Future producing the next streamed response chunk on wasm32.
#[cfg(target_arch = "wasm32")]
pub type ChunkFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<ResponseBody>, FetchError>> + 'a>>;

/// Incremental response body reader yielding arbitrary byte slices.
pub trait BodyChunks {
    /// Returns the next body chunk, or `None` at end of stream.
    fn next_chunk(&mut self) -> ChunkFuture<'_>;
}

/// Boxed incremental response stream.
#[cfg(not(target_arch = "wasm32"))]
pub type ChunkedBody = Box<dyn BodyChunks + Send>;

/// Boxed incremental response stream on wasm32.
#[cfg(target_arch = "wasm32")]
pub type ChunkedBody = Box<dyn BodyChunks>;

/// Transport-independent HTTP response handle.
pub trait HttpResponse {
    /// HTTP response status code.
    fn status(&self) -> u16;

    /// The `Retry-After` header, when the server sent one as a number of seconds.
    ///
    /// In a browser this is only readable if the endpoint exposes the header to
    /// scripts; the body's own hint is used otherwise.
    fn retry_after(&self) -> Option<std::time::Duration> {
        None
    }

    /// Consumes the response and reads the full body as bytes.
    fn bytes(self) -> impl Future<Output = Result<ResponseBody, FetchError>>;

    /// Consumes the response and decodes the full body as UTF-8.
    fn text(self) -> impl Future<Output = Result<String, FetchError>>;

    /// Reads the next chunk from the response body, or `None` at EOF.
    ///
    /// # Errors
    /// Returns [`FetchError::Network`] by default on transports that stream only via
    /// [`Self::into_chunks`].
    fn chunk(&mut self) -> impl Future<Output = Result<Option<ResponseBody>, FetchError>> {
        std::future::ready(Err(FetchError::Network(
            "incremental reads go through `into_chunks` here".into(),
        )))
    }

    /// Converts the response into a chunked stream reader.
    ///
    /// # Errors
    /// Returns [`FetchError::Network`] if the transport does not support chunked streaming.
    fn into_chunks(self) -> Result<ChunkedBody, FetchError>
    where
        Self: Sized,
    {
        Err(FetchError::Network(
            "this transport cannot read a response body in chunks".into(),
        ))
    }
}

/// Injectable HTTP transport seam for SPARQL and auxiliary REST calls.
pub trait Http: Clone + Send + Sync + 'static {
    /// Response handle yielded by this transport.
    type Response: HttpResponse;

    /// Where this transport remembers which services asked it to slow down.
    ///
    /// `None` (the default) keeps no memory, which is what a test double wants
    /// unless a test is about the cooldown itself; the real client shares one
    /// process-wide set, see [`crate::SHARED_COOLDOWNS`].
    fn cooldowns(&self) -> Option<&'static Cooldowns> {
        None
    }

    /// Wait `duration` on this transport's clock, and say whether it did.
    ///
    /// A transport with no clock answers `false` at once, and a caller that
    /// meant to wait out a refusal gives up on it instead.
    fn pause(&self, _duration: std::time::Duration) -> impl Future<Output = bool> {
        std::future::ready(false)
    }

    /// Sends a form-encoded POST request with an `Accept` header.
    fn post(
        &self,
        endpoint: &str,
        accept: &str,
        body: String,
    ) -> impl Future<Output = Result<Self::Response, FetchError>>;

    /// Sends a GET request with an `Accept` header.
    fn get(
        &self,
        url: &str,
        accept: &str,
    ) -> impl Future<Output = Result<Self::Response, FetchError>>;

    /// Sends a form-encoded POST request with extra headers.
    fn post_form(
        &self,
        endpoint: &str,
        accept: &str,
        body: String,
        _headers: &[(&str, String)],
    ) -> impl Future<Output = Result<Self::Response, FetchError>> {
        self.post(endpoint, accept, body)
    }

    /// Sends a JSON POST request.
    fn post_json(
        &self,
        _url: &str,
        _body: String,
    ) -> impl Future<Output = Result<Self::Response, FetchError>> {
        std::future::ready(Err(FetchError::Network(
            "this transport cannot POST a JSON body".into(),
        )))
    }
}
