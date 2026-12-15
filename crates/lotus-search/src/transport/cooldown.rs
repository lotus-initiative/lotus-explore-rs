// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Per-service cooldowns, so that an endpoint which asked us to slow down is
//! left alone until it said it would take queries again.
//!
//! `QLever` meters each client's query time (600 s per hour on the public
//! instance) and answers `429` with "Please retry in Ns" once it is spent; the
//! Wikidata Query Service answers `429` with a `Retry-After` header. Before
//! this, the next query went to the same endpoint regardless, so one curation
//! run or one search could send dozens of requests that were certain to be
//! refused, each counted against the same client. Now the first refusal starts
//! a cooldown for that service alone -- `QLever`, the `WDQS` main graph and the
//! `WDQS` scholarly subgraph are separate services with separate limits -- and
//! until it ends a query for it fails at once, without a request, as the same
//! `429`. Callers that fall back to `WDQS` on an unavailable `QLever` then go
//! straight there.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::target::Service;

/// How long to stay away when a refusal names no time.
pub const DEFAULT_COOLDOWN: Duration = Duration::from_secs(30);

/// The longest cooldown honoured, so a malformed hint cannot lock a service out
/// for the rest of the session.
pub const MAX_COOLDOWN: Duration = Duration::from_mins(15);

/// When each service will take queries again, as Unix milliseconds.
#[derive(Debug, Default)]
pub struct Cooldowns {
    until_ms: [AtomicU64; 3],
}

impl Cooldowns {
    /// No service cooling down.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            until_ms: [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)],
        }
    }

    const fn slot(&self, service: Service) -> &AtomicU64 {
        match service {
            Service::Qlever => &self.until_ms[0],
            Service::Wdqs => &self.until_ms[1],
            Service::Scholarly => &self.until_ms[2],
        }
    }

    /// How much longer `service` is cooling down, if it is.
    #[must_use]
    pub fn remaining(&self, service: Service) -> Option<Duration> {
        self.remaining_at(service, now_ms())
    }

    /// [`Self::remaining`] at an explicit time, for tests.
    #[must_use]
    pub fn remaining_at(&self, service: Service, now_ms: u64) -> Option<Duration> {
        let until = self.slot(service).load(Ordering::Relaxed);
        (until > now_ms).then(|| Duration::from_millis(until - now_ms))
    }

    /// Record that `service` refused a query and asked us to wait `wait`
    /// ([`DEFAULT_COOLDOWN`] when it named no time).
    pub fn note_refusal(&self, service: Service, wait: Option<Duration>) {
        self.note_refusal_at(service, wait, now_ms());
    }

    /// [`Self::note_refusal`] at an explicit time, for tests. A shorter hint
    /// never shortens a cooldown already running.
    pub fn note_refusal_at(&self, service: Service, wait: Option<Duration>, now_ms: u64) {
        let wait = wait.unwrap_or(DEFAULT_COOLDOWN).min(MAX_COOLDOWN);
        let wait_ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
        self.slot(service)
            .fetch_max(now_ms.saturating_add(wait_ms), Ordering::Relaxed);
    }
}

/// The cooldowns shared by every request this process sends through the real client.
pub static SHARED: Cooldowns = Cooldowns::new();

#[cfg(not(target_arch = "wasm32"))]
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(target_arch = "wasm32")]
fn now_ms() -> u64 {
    // `SystemTime::now` panics on wasm32-unknown-unknown.
    let millis = js_sys::Date::now();
    if millis.is_finite() && millis > 0.0 {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Date::now() is checked finite and positive and fits below 2^53"
        )]
        {
            millis as u64
        }
    } else {
        0
    }
}

#[cfg(test)]
#[path = "cooldown/tests.rs"]
mod tests;
