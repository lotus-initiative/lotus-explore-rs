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
//!
//! In a browser the shared set is also written to the tab's `sessionStorage`,
//! so a reload -- which starts the app afresh -- does not ask a refusing
//! endpoint once more before falling back. `sessionStorage` is per tab and
//! cleared when the tab closes, which is the scope the refusal applies to; a
//! storage that is missing or throws (private mode, a sandboxed frame) just
//! leaves the cooldown in memory, as on native.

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
    /// The `sessionStorage` key prefix, for the set that outlives a reload.
    storage_prefix: Option<&'static str>,
}

impl Cooldowns {
    /// No service cooling down, kept in memory only.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            until_ms: [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)],
            storage_prefix: None,
        }
    }

    /// No service cooling down, also kept in the browser tab's `sessionStorage`
    /// under keys starting with `prefix` (in memory only off the browser).
    #[must_use]
    pub const fn session_persisted(prefix: &'static str) -> Self {
        Self {
            until_ms: [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)],
            storage_prefix: Some(prefix),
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
        let slot = self.slot(service);
        if let Some(stored) = self
            .storage_prefix
            .and_then(|prefix| storage::read(&storage_key(prefix, service)))
            .and_then(|raw| parse_stored(&raw))
        {
            slot.fetch_max(stored, Ordering::Relaxed);
        }
        let until = slot.load(Ordering::Relaxed);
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
        let slot = self.slot(service);
        slot.fetch_max(now_ms.saturating_add(wait_ms), Ordering::Relaxed);
        if let Some(prefix) = self.storage_prefix {
            let until = slot.load(Ordering::Relaxed);
            storage::write(&storage_key(prefix, service), &until.to_string());
        }
    }
}

/// The cooldowns shared by every request this process sends through the real
/// client; in a browser they outlive a reload of the tab.
pub static SHARED: Cooldowns = Cooldowns::session_persisted("lotus-explore-rs.cooldown.");

/// The storage key for `service` under `prefix`.
fn storage_key(prefix: &str, service: Service) -> String {
    let name = match service {
        Service::Qlever => "qlever",
        Service::Wdqs => "wdqs",
        Service::Scholarly => "wdqs-scholarly",
    };
    format!("{prefix}{name}")
}

/// A stored end time, as Unix milliseconds. Anything else -- a value written by
/// another version, or edited by hand -- is ignored rather than trusted, and the
/// cap still applies when it is used, so it cannot lock a service out for long.
fn parse_stored(raw: &str) -> Option<u64> {
    let until = raw.trim().parse::<u64>().ok()?;
    let cap = u64::try_from(MAX_COOLDOWN.as_millis()).unwrap_or(u64::MAX);
    Some(until.min(now_ms().saturating_add(cap)))
}

#[cfg(not(target_arch = "wasm32"))]
mod storage {
    pub(super) const fn read(_key: &str) -> Option<String> {
        None
    }

    pub(super) const fn write(_key: &str, _value: &str) {}
}

#[cfg(target_arch = "wasm32")]
mod storage {
    //! `window.sessionStorage` through `js_sys::Reflect`, so this crate needs no
    //! `web-sys`. Every step can fail -- no window in a worker, a storage that
    //! throws `SecurityError` -- and each failure means "no stored value".

    use js_sys::{Function, Reflect};
    use wasm_bindgen::{JsCast as _, JsValue};

    fn session_storage() -> Option<JsValue> {
        let storage = Reflect::get(&js_sys::global(), &JsValue::from_str("sessionStorage")).ok()?;
        (!storage.is_undefined() && !storage.is_null()).then_some(storage)
    }

    fn method(storage: &JsValue, name: &str) -> Option<Function> {
        Reflect::get(storage, &JsValue::from_str(name))
            .ok()?
            .dyn_into::<Function>()
            .ok()
    }

    pub(super) fn read(key: &str) -> Option<String> {
        let storage = session_storage()?;
        method(&storage, "getItem")?
            .call1(&storage, &JsValue::from_str(key))
            .ok()?
            .as_string()
    }

    pub(super) fn write(key: &str, value: &str) {
        let Some(storage) = session_storage() else {
            return;
        };
        if let Some(set_item) = method(&storage, "setItem") {
            // A full or refusing storage leaves the cooldown in memory only.
            let _ = set_item.call2(&storage, &JsValue::from_str(key), &JsValue::from_str(value));
        }
    }
}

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
