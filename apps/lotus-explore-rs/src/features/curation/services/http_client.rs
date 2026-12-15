// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! How the curation page reaches the `RDKit` bridge in the page.
//!
//! `document::eval` is the only channel that works in every renderer. The
//! alternative -- `web_sys::window()` plus a reflected call into the bridge -- is
//! wasm-only, because a native build has no `window` object even though the
//! window *is* a `WebView`; that pushed native onto a third-party HTTP service,
//! which is why a desktop window behaved differently from a browser.
//!
//! Getting a value *out* of the page is easy to get wrong: awaiting the `Eval`
//! itself returns what the script evaluates to synchronously, so an `async`
//! bridge method arrives as `null`. The script instead pushes the result with
//! `dioxus.send` once its promise settles and Rust awaits `recv` -- hence no
//! polling loop here.

// A `WebView` round trip via `document::eval`, so the future is not `Send`.
#![expect(
    clippy::future_not_send,
    reason = "`document::eval` holds a WebView channel handle that is not `Send`"
)]

use dioxus::prelude::*;
use serde_json::Value;

use lotus_curation::CurationError;

/// How long a bridge call waits for the bridge script to define its global.
///
/// Matches the bridge's own wait for `initRDKitModule`, so only a script that
/// genuinely failed to load runs into it.
const BRIDGE_WAIT_MS: u32 = 20_000;

/// A JS expression that resolves to `window[global]` once it exposes `method`
/// as a function, or to `null` after [`BRIDGE_WAIT_MS`].
///
/// The bridge scripts are added by `document_head::CurationScripts` as
/// `document::Script` elements. Dioxus inserts those into `<head>` at runtime,
/// and a script inserted at runtime is async whatever its `defer` says, so
/// nothing orders it before the first `document::eval`. A curation share link
/// with `curation_run=true` starts its run from the first effect, and on a warm
/// cache that regularly beat the bridge: the call found no global and the row
/// failed with `the RDKit bridge is not loaded`. Waiting here rather than in the
/// autorun covers every caller, a quick click on "Generate" included.
///
/// `global` and `method` are literals at every call site, so they need no
/// escaping.
pub(super) fn wait_for_bridge_js(global: &str, method: &str) -> String {
    format!(
        r"(async () => {{
                const deadline = Date.now() + {BRIDGE_WAIT_MS};
                for (;;) {{
                    const candidate = window.{global};
                    if (candidate && typeof candidate.{method} === 'function') {{
                        return candidate;
                    }}
                    if (Date.now() >= deadline) {{
                        return null;
                    }}
                    await new Promise((resolve) => setTimeout(resolve, 25));
                }}
            }})()"
    )
}

pub(super) fn build_rdkit_eval_script(method: &str, smiles: &str) -> Result<String, CurationError> {
    // The SMILES is user input: raw interpolation would let a quote or a
    // backslash end the literal and change what the script parses as.
    let smiles_literal = serde_json::to_string(smiles.trim())
        .map_err(|e| CurationError::Parse(format!("could not encode the structure: {e}")))?;

    // `method` is a literal at every call site, so it is not attacker-controlled
    // and needs no escaping. `dioxus.send` is called on both paths, so the
    // channel always produces exactly one value and `recv` cannot hang.
    let wait = wait_for_bridge_js("__lotusRdkit", method);
    Ok(format!(
        r#"(async () => {{
            const fail = (message) => dioxus.send({{ lotus_rdkit_error: String(message) }});
            try {{
                const bridge = await {wait};
                if (!bridge) {{
                    fail("the RDKit bridge is not loaded");
                    return;
                }}
                const value = await bridge.{method}({smiles_literal});
                dioxus.send({{ lotus_rdkit_value: value === undefined ? null : value }});
            }} catch (error) {{
                fail((error && error.message) || error);
            }}
        }})();"#
    ))
}

pub(super) fn parse_rdkit_bridge_outcome(
    method: &str,
    outcome: &Value,
) -> Result<Value, CurationError> {
    if let Some(message) = outcome.get("lotus_rdkit_error").and_then(Value::as_str) {
        return Err(CurationError::Http(format!(
            "rdkit.js {method} failed: {message}"
        )));
    }
    outcome
        .get("lotus_rdkit_value")
        .cloned()
        .ok_or_else(|| CurationError::Http(format!("rdkit.js {method} returned no value")))
}

/// Call a method on the `RDKit` bridge and return its answer, after waiting for
/// the bridge script to run and for the bridge to load `RDKit` internally.
///
/// # Errors
/// Returns a message if the bridge is missing, the load failed, the call threw,
/// or nothing arrived on the channel.
pub(super) async fn rdkit_bridge_call(method: &str, smiles: &str) -> Result<Value, CurationError> {
    let script = build_rdkit_eval_script(method, smiles)?;
    let mut eval = document::eval(&script);
    let outcome: Value = eval
        .recv()
        .await
        .map_err(|e| CurationError::Http(format!("the RDKit bridge did not answer: {e}")))?;
    parse_rdkit_bridge_outcome(method, &outcome)
}

#[cfg(test)]
#[path = "http_client/tests.rs"]
mod tests;
