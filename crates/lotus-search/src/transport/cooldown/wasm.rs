// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The browser side of `cooldown`: `window.sessionStorage` through
//! `js_sys::Reflect`, so this crate needs no `web-sys`, and the clock. Every
//! storage step can fail -- no window in a worker, a storage that throws
//! `SecurityError` -- and each failure means "no stored value".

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

#[expect(
    clippy::redundant_pub_crate,
    reason = "satisfies -D unreachable-pub while re-exporting to reqwest_client::wasm"
)]
pub(crate) fn now_ms() -> u64 {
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
