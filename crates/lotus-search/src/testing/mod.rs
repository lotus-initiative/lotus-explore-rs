// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Scripted HTTP transport double for deterministic tests.

#![expect(
    clippy::unused_async_trait_impl,
    reason = "async fn trait impls without await conflict with clippy::manual_async_fn"
)]

mod response;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub use response::ScriptedResponse;

use crate::{FetchError, Http};

const REPEAT_FILL_COUNT: usize = 16;

#[derive(Clone, Debug)]
struct CannedReply {
    status: u16,
    body: Arc<str>,
}

/// Deterministic [`Http`] test double returning pre-scripted responses and recording calls.
#[derive(Clone, Debug)]
pub struct Scripted {
    replies: Arc<Mutex<VecDeque<CannedReply>>>,
    seen: Arc<Mutex<Vec<String>>>,
    headers: Arc<Mutex<Vec<Vec<String>>>>,
    raw: Arc<Mutex<Vec<String>>>,
    chunk_size: usize,
    cooldowns: Option<&'static crate::Cooldowns>,
    retry_after: Option<Duration>,
    pauses: Option<Arc<Mutex<Vec<Duration>>>>,
    cut_short: bool,
}

impl Scripted {
    /// Creates a scripted transport delivering each `(status, body)` pair in a single chunk.
    #[must_use]
    pub fn new(replies: Vec<(u16, &str)>) -> Self {
        Self::with_chunk_size(replies, 0)
    }

    /// Creates a scripted transport delivering each body in slices of at most `size` bytes
    /// (`0` = whole body).
    #[must_use]
    pub fn with_chunk_size(replies: Vec<(u16, &str)>, size: usize) -> Self {
        let queue = replies
            .into_iter()
            .map(|(status, body)| CannedReply {
                status,
                body: Arc::from(body),
            })
            .collect();
        Self {
            replies: Arc::new(Mutex::new(queue)),
            seen: Arc::new(Mutex::new(Vec::new())),
            headers: Arc::new(Mutex::new(Vec::new())),
            raw: Arc::new(Mutex::new(Vec::new())),
            chunk_size: size,
            cooldowns: None,
            retry_after: None,
            pauses: None,
            cut_short: false,
        }
    }

    /// Remembers rate-limit refusals in `cooldowns`, as the real client does.
    ///
    /// Off by default, so that one test's scripted 429 cannot change what the
    /// next test's requests do.
    #[must_use]
    pub const fn with_cooldowns(mut self, cooldowns: &'static crate::Cooldowns) -> Self {
        self.cooldowns = Some(cooldowns);
        self
    }

    /// Sends a `Retry-After` header of `wait` with every reply.
    #[must_use]
    pub const fn with_retry_after(mut self, wait: Duration) -> Self {
        self.retry_after = Some(wait);
        self
    }

    /// Gives the transport a clock: [`Http::pause`] records each wait and
    /// answers `true`, without sleeping. Without it a pause answers `false`.
    #[must_use]
    pub fn with_pause(mut self) -> Self {
        self.pauses = Some(Arc::new(Mutex::new(Vec::new())));
        self
    }

    /// Ends every body with a dropped connection, as a cut-off transfer does.
    #[must_use]
    pub const fn with_bodies_cut_short(mut self) -> Self {
        self.cut_short = true;
        self
    }

    /// Every wait asked of [`Http::pause`], in order; empty without
    /// [`Self::with_pause`].
    #[must_use]
    pub fn pauses(&self) -> Vec<Duration> {
        self.pauses
            .as_ref()
            .map_or_default(|pauses| lock_mutex(pauses).clone())
    }

    /// Replaces remaining scripted replies from `index` onward with repeated copies of
    /// `(status, body)`.
    pub fn then_always_from(&self, index: usize, status: u16, body: &str) {
        let fill = CannedReply {
            status,
            body: Arc::from(body),
        };
        let mut replies = lock_mutex(&self.replies);
        replies.truncate(index);
        replies.extend(std::iter::repeat_n(fill, REPEAT_FILL_COUNT));
    }

    /// Records a raw request body and its decoded `endpoint|query` log entry.
    pub fn record(&self, endpoint: &str, body: &str) {
        let raw = body.to_owned();
        let entry = format!("{endpoint}|{}", decode_form_query(body));
        lock_mutex(&self.raw).push(raw);
        lock_mutex(&self.seen).push(entry);
    }

    /// Returns every raw request body recorded so far, in call order.
    #[must_use]
    pub fn raw_bodies(&self) -> Vec<String> {
        lock_mutex(&self.raw).clone()
    }

    /// Returns every call as `"endpoint|decoded_query"`, in call order.
    #[must_use]
    pub fn queries(&self) -> Vec<String> {
        lock_mutex(&self.seen).clone()
    }

    /// Returns the total number of requests recorded, including retries.
    #[must_use]
    pub fn call_count(&self) -> usize {
        lock_mutex(&self.seen).len()
    }

    /// Returns the header names passed to each request, aligned with [`Self::queries`].
    #[must_use]
    pub fn header_names(&self) -> Vec<Vec<String>> {
        lock_mutex(&self.headers).clone()
    }

    /// Returns the target endpoint/URL of every recorded call, in order.
    #[must_use]
    pub fn endpoints(&self) -> Vec<String> {
        lock_mutex(&self.seen)
            .iter()
            .map(|entry| entry.split('|').next().unwrap_or_default().to_owned())
            .collect()
    }

    fn dispatch(
        &self,
        target: &str,
        payload: &str,
        headers: &[(&str, String)],
    ) -> Result<ScriptedResponse, FetchError> {
        let header_list: Vec<String> = headers.iter().map(|(name, _)| (*name).to_owned()).collect();
        lock_mutex(&self.headers).push(header_list);
        self.record(target, payload);

        let reply = lock_mutex(&self.replies)
            .pop_front()
            .unwrap_or_else(|| CannedReply {
                status: 200,
                body: Arc::from(""),
            });

        if reply.status == 0 {
            return Err(FetchError::Network("connection refused".into()));
        }
        Ok(
            ScriptedResponse::new(reply.status, &reply.body, self.chunk_size)
                .with_retry_after(self.retry_after)
                .cut_short(self.cut_short),
        )
    }
}

impl Http for Scripted {
    type Response = ScriptedResponse;

    fn cooldowns(&self) -> Option<&'static crate::Cooldowns> {
        self.cooldowns
    }

    async fn pause(&self, duration: Duration) -> bool {
        self.pauses.as_ref().is_some_and(|pauses| {
            lock_mutex(pauses).push(duration);
            true
        })
    }

    async fn post(
        &self,
        endpoint: &str,
        _accept: &str,
        body: String,
    ) -> Result<Self::Response, FetchError> {
        self.dispatch(endpoint, &body, &[])
    }

    async fn post_form(
        &self,
        endpoint: &str,
        _accept: &str,
        body: String,
        headers: &[(&str, String)],
    ) -> Result<Self::Response, FetchError> {
        self.dispatch(endpoint, &body, headers)
    }

    async fn post_json(&self, url: &str, body: String) -> Result<Self::Response, FetchError> {
        self.dispatch(url, &body, &[])
    }

    async fn get(&self, url: &str, accept: &str) -> Result<Self::Response, FetchError> {
        self.dispatch(url, accept, &[])
    }
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn decode_form_query(body: &str) -> String {
    let mut cursor = body.strip_prefix("query=").unwrap_or(body).as_bytes();
    let mut bytes = Vec::with_capacity(cursor.len());
    while let Some((&head, tail)) = cursor.split_first() {
        if head == b'%'
            && let [hi, lo, rest @ ..] = tail
            && let Some(decoded) = decode_hex_pair(*hi, *lo)
        {
            bytes.push(decoded);
            cursor = rest;
        } else {
            bytes.push(if head == b'+' { b' ' } else { head });
            cursor = tail;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn decode_hex_pair(hi: u8, lo: u8) -> Option<u8> {
    let h = char::from(hi).to_digit(16)?;
    let l = char::from(lo).to_digit(16)?;
    u8::try_from((h << 4) | l).ok()
}
