// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Browser `wasm32` retry pause backed by a real `setTimeout` timer.

use std::time::Duration;

use wasm_bindgen::{JsCast, JsValue};

/// Waits `delay` before a retry.
///
/// This used to yield a single microtask, which made the "retry" an immediate
/// second request: a 5xx from an endpoint that is restarting was answered by
/// hitting it again within the same millisecond. A transient failure needs
/// time to pass before a retry can help, so the pause is now a timer. If the
/// global has no `setTimeout` (no browser host), it resolves at once.
pub(crate) async fn pause_before_retry(delay: Duration) {
    let millis = i32::try_from(delay.as_millis()).unwrap_or(i32::MAX);
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let global = js_sys::global();
        let timer = js_sys::Reflect::get(&global, &JsValue::from_str("setTimeout")).ok();
        if let Some(set_timeout) = timer.as_ref().and_then(|f| f.dyn_ref::<js_sys::Function>())
            && set_timeout
                .call2(&global, &resolve, &JsValue::from(millis))
                .is_ok()
        {
            return;
        }
        let _ = resolve.call0(&JsValue::UNDEFINED);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}
