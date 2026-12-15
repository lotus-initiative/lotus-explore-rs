// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Document asset helpers for lotus-explore-rs.

// Dioxus's `asset!` macro resolves to `&[u8]`, which clippy's
// `volatile_composites` flags in every `asset!` call site; the value type is
// fixed by the framework and cannot be made volatile-compatible at the call
// site. The lint is suppressed for the whole module because every flagged
// expression is an `asset!` invocation of exactly this shape.
#![allow(
    clippy::volatile_composites,
    reason = "expands from Dioxus's `asset!` macro, which reads bytes through a volatile pointer; the shape is fixed by the macro"
)]

use dioxus::prelude::*;

fn window_global_assignment_script(global: &str, value: &str) -> Option<String> {
    serde_json::to_string(value)
        .ok()
        .map(|encoded| format!("window.{global} = {encoded};"))
}

/// Injects the curation page's third-party JS into the document `<head>`.
///
/// The `RDKit` loader is tagged here rather than by the bridge. The bridge used
/// to build `assets/vendor/rdkit/RDKit_minimal.js` in JS, which is a path the
/// bundler cannot see: it embeds only what `asset!` names, so the file was
/// absent from a desktop bundle and the request 404ed. A path assembled at
/// runtime is invisible to `dx` by construction.
///
/// The wasm module needs a `locateFile` override, and that is the one URL that
/// cannot be a `src` -- see [`RDKIT_WASM_GLOBAL`].
///
/// The loader is omitted when `RDKit` was never fetched. It is 7 MB of wasm that
/// `fetch-assets` downloads, and a build that skipped it should not leave a tag
/// pointing at a file the bundler never had. The bridge already reports a missing
/// toolkit, so the page degrades to a clear error rather than a silent hang.
#[component]
pub fn CurationScripts() -> Element {
    let loader = crate::vendor_assets::rdkit_script_url();
    let wasm = crate::vendor_assets::rdkit_wasm_url();
    let citation = crate::vendor_assets::citation_script_url();

    // `document::eval` rather than an inline `<script>`. Dioxus renders a
    // `document::Script` from a single text node and rejects anything else, and
    // the text would have to be HTML-escaped, which a script body does not
    // unescape. Ordering is not a concern, but not because of `defer`: Dioxus
    // inserts the tags below at runtime, which makes them async. The bridge
    // reads the wasm URL only when `RDKit` is first initialised, and the Rust
    // callers wait for each bridge global to appear before calling in
    // (`features::curation::services::http_client::wait_for_bridge_js`).
    use_effect(move || {
        if let Some(wasm) = wasm.as_deref()
            && let Some(script) = window_global_assignment_script(RDKIT_WASM_GLOBAL, wasm)
        {
            document::eval(&script);
        }
        if let Some(citation) = citation.as_deref()
            && let Some(script) = window_global_assignment_script(CITATION_SCRIPT_GLOBAL, citation)
        {
            document::eval(&script);
        }
    });

    rsx! {
        document::Script { src: asset!("/public/assets/js/curation/rdkit-bridge.js"), defer: true, "type": "text/javascript" }
        if let Some(loader) = loader {
            document::Script { src: "{loader}", defer: true, "type": "text/javascript" }
        }
        document::Script { src: asset!("/public/assets/js/curation/citation-bridge.js"), defer: true, "type": "text/javascript" }
    }
}

/// Injects the lazy WebGL2 graph module into `<head>` only when `/network` mounts.
///
/// Self-hosted with zero third-party dependencies and `defer`red so `/search`
/// incurs zero WebGL bytes while both Web and Desktop bundles embed the module
/// via `asset!`.
#[component]
pub fn GraphScripts() -> Element {
    rsx! {
        document::Script { src: asset!("/public/assets/js/graph/lotus-graph-gl.js"), defer: true, "type": "text/javascript" }
    }
}

/// The global the `RDKit` bridge reads the wasm module's URL from.
///
/// A `locateFile` callback, not a `src`, because the loader looks the module up
/// by name relative to itself. The bundled copy is content-addressed, so that
/// name is not what the loader asks for.
const RDKIT_WASM_GLOBAL: &str = "__lotusRDKitWasm";

/// The global the `Citation.js` bridge reads the bundled script URL from when
/// lazily loading `citation.js` on demand.
const CITATION_SCRIPT_GLOBAL: &str = "__lotusCitationJs";

/// The application stylesheet, on native only.
///
/// `dx` embeds only the assets Rust names in an `asset!` call, so a stylesheet
/// linked only from `index.html` is absent from a desktop bundle and the window
/// comes up unstyled. The browser document keeps that link, because it loads at
/// parse time and the wasm module has not booted yet; rendering this on wasm too
/// would only add a duplicate that Dioxus then deduplicates.
#[component]
pub fn AppStylesheet() -> Element {
    rsx! {
        document::Stylesheet { href: asset!("/public/assets/lotus-explore.css") }
    }
}

#[cfg(test)]
#[path = "document_head/tests.rs"]
mod tests;
