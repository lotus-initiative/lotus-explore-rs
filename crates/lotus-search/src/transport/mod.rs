// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Injectable HTTP transport traits, endpoints, dispatch, and errors.

mod cooldown;
mod dispatch;
mod errors;
mod policy;
mod target;
mod traits;

#[cfg(all(target_arch = "wasm32", feature = "reqwest"))]
#[expect(
    clippy::redundant_pub_crate,
    reason = "satisfies -D unreachable-pub while re-exporting to reqwest_client::wasm"
)]
pub(crate) use cooldown::now_ms;
pub use cooldown::{Cooldowns, DEFAULT_COOLDOWN, MAX_COOLDOWN, SHARED as SHARED_COOLDOWNS};
pub use dispatch::{
    execute, execute_streaming, execute_streaming_with_fallback, execute_with_fallback,
    open_response,
};
pub use errors::{FetchError, ResponseFormat, TruncationReason, is_retryable_status};
pub use target::{Answer, Endpoint, Service, StreamAnswer};
pub use traits::{BodyChunks, ChunkFuture, ChunkedBody, Http, HttpResponse, ResponseBody};
