// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Cooperative yield cadence and wall-clock deadline tracking on `wasm32`.

use std::time::Duration;

use wasm_bindgen::JsValue;

const VISIBLE_YIELD_INTERVAL_MS: u64 = 16;
const VISIBLE_YIELD_BYTES: usize = 262_144;
const HIDDEN_YIELD_INTERVAL_MS: u64 = 100;
const HIDDEN_YIELD_BYTES: usize = 1_048_576;
pub(super) const RESUME_GRACE_MS: u32 = 2_000;

pub(super) fn duration_to_millis(duration: Duration) -> u32 {
    u32::try_from(duration.as_millis()).unwrap_or(u32::MAX)
}

pub(super) fn current_epoch_ms() -> u64 {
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

pub(super) fn is_missing_js(value: &JsValue) -> bool {
    value.is_undefined() || value.is_null()
}

pub(super) fn is_document_hidden() -> bool {
    let global = js_sys::global();
    let Ok(document) = js_sys::Reflect::get(&global, &JsValue::from_str("document")) else {
        return false;
    };
    if is_missing_js(&document) {
        return false;
    }
    js_sys::Reflect::get(&document, &JsValue::from_str("hidden"))
        .ok()
        .and_then(|val| val.as_bool())
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy)]
pub(super) struct YieldCadence {
    last_yield_ms: u64,
    pending_bytes: usize,
}

impl YieldCadence {
    pub(super) const fn new(now_ms: u64) -> Self {
        Self {
            last_yield_ms: now_ms,
            pending_bytes: 0,
        }
    }

    pub(super) const fn record(&mut self, byte_count: usize) {
        self.pending_bytes = self.pending_bytes.saturating_add(byte_count);
    }

    pub(super) const fn due(&self, now_ms: u64, hidden: bool) -> bool {
        if self.pending_bytes == 0 {
            return false;
        }
        let (interval_ms, byte_limit) = if hidden {
            (HIDDEN_YIELD_INTERVAL_MS, HIDDEN_YIELD_BYTES)
        } else {
            (VISIBLE_YIELD_INTERVAL_MS, VISIBLE_YIELD_BYTES)
        };
        now_ms.saturating_sub(self.last_yield_ms) >= interval_ms || self.pending_bytes >= byte_limit
    }

    pub(super) const fn mark_done(&mut self, now_ms: u64) {
        self.pending_bytes = 0;
        self.last_yield_ms = now_ms;
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct DeadlineClock {
    target_ms: u64,
    grace_ms: u32,
    grace_used: bool,
}

impl DeadlineClock {
    pub(super) fn new(now_ms: u64, duration: Duration, grace_ms: u32) -> Self {
        Self {
            target_ms: now_ms.saturating_add(u64::from(duration_to_millis(duration))),
            grace_ms,
            grace_used: false,
        }
    }

    pub(super) fn remaining_after_resume(&mut self, now_ms: u64) -> u32 {
        let left = self.target_ms.saturating_sub(now_ms);
        if left > 0 {
            return u32::try_from(left).unwrap_or(u32::MAX);
        }
        if self.grace_used || self.grace_ms == 0 {
            return 0;
        }
        self.grace_used = true;
        self.target_ms = now_ms.saturating_add(u64::from(self.grace_ms));
        self.grace_ms
    }
}
