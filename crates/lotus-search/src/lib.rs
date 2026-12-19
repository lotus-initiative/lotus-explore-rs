// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![doc = include_str!("../README.md")]
#![cfg_attr(
    target_arch = "wasm32",
    allow(
        clippy::future_not_send,
        reason = "wasm32 JS promises hold Rc and cannot be Send"
    )
)]
#![allow(
    unused_crate_dependencies,
    reason = "self dev-dependency activates the testing feature during test builds"
)]

#[cfg(target_arch = "wasm32")]
mod execute;
mod pipeline;
mod transport;

pub use pipeline::{
    ColumnarSearchResult, MAX_IN_PLACE_WAIT, ResolvedInputs, SearchError, SearchRequest,
    SearchResult, SplitHooks, StreamProgress, StreamedColumnar, StructureResolution, TaxonNote,
    TaxonResolution, build_base_query, build_execution_query, build_execution_query_with,
    columnar_from_chunks, columnar_from_chunks_reporting, counts, enrich_columnar_reader,
    fallback_target, feed_chunks_reporting, in_place_wait, inputs_require_lookup, resolve_inputs,
    resolve_reference, resolve_structure, resolve_taxon, retry_rate_limited_in_place, search,
    search_columnar, stream_columnar,
};
pub use transport::{
    Answer, BodyChunks, ChunkFuture, ChunkedBody, Cooldowns, DEFAULT_COOLDOWN, Endpoint,
    FetchError, Http, HttpResponse, MAX_COOLDOWN, ResponseBody, ResponseFormat, SHARED_COOLDOWNS,
    Service, StreamAnswer, TruncationReason, execute, execute_streaming,
    execute_streaming_with_fallback, execute_with_fallback, fetch_url, is_retryable_status,
    open_response,
};

#[cfg(feature = "reqwest")]
pub mod reqwest_client;

#[cfg(feature = "testing")]
#[cfg_attr(docsrs, doc(cfg(feature = "testing")))]
pub mod testing;

pub(crate) const CLIENT_ID: &str = concat!(
    "lotus-explore-rs/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/lotus-initiative/lotus-explore-rs)"
);
