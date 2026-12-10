// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Browser `wasm32` retry pause yielding one microtask turn.

pub(crate) async fn pause_before_retry() {
    // Yield one microtask turn via an already-resolved JS promise on single-threaded wasm.
    let _ = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(
        &wasm_bindgen::JsValue::UNDEFINED,
    ))
    .await;
}
