// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

// A `WebView` round trip via `document::eval`, so the future is not `Send`.
#![expect(
    clippy::future_not_send,
    reason = "`document::eval` holds a WebView channel handle that is not `Send`"
)]

use dioxus::prelude::*;
use serde_json::Value;

fn parse_quickstatements_text(text: &str) -> Option<Vec<String>> {
    let lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();

    (!lines.is_empty()).then_some(lines)
}

/// Ask the `Citation.js` bridge in the page to format a `DOI` as
/// `QuickStatements`, using `document::eval` so both browser and desktop
/// `WebView` run the same path.
pub(super) async fn fetch_reference_quickstatements(doi: &str) -> Option<Vec<String>> {
    let trimmed = doi.trim();
    let doi_literal = match serde_json::to_string(trimmed) {
        Ok(literal) => literal,
        Err(err) => {
            log::warn!("event=curation_reference state=serialize_error doi={trimmed} error={err}");
            return None;
        }
    };
    // Wait for the bridge script for the same reason as the `RDKit` calls: it is
    // inserted at runtime, so an autorun can get here before it has run, and
    // the row would then silently lose its reference statements.
    let wait = super::http_client::wait_for_bridge_js("__lotusCitation", "quickStatements");
    let script = format!(
        r"(async () => {{
            try {{
                const bridge = await {wait};
                if (!bridge) {{
                    dioxus.send({{ lotus_citation_value: null, lotus_citation_error: 'bridge_unavailable' }});
                    return;
                }}
                const value = await bridge.quickStatements({doi_literal});
                dioxus.send({{ lotus_citation_value: typeof value === 'string' ? value : null }});
            }} catch (error) {{
                dioxus.send({{ lotus_citation_value: null, lotus_citation_error: String(error) }});
            }}
        }})();"
    );

    let mut eval = document::eval(&script);
    let outcome: Value = match eval.recv().await {
        Ok(outcome) => outcome,
        Err(err) => {
            log::warn!(
                "event=curation_reference state=eval_recv_error doi={trimmed} error={err:?}"
            );
            return None;
        }
    };
    if let Some(error) = outcome.get("lotus_citation_error").and_then(Value::as_str) {
        log::warn!("event=curation_reference state=bridge_error doi={trimmed} error={error}");
    }
    let text = outcome.get("lotus_citation_value")?.as_str()?;
    parse_quickstatements_text(text)
}

#[cfg(test)]
#[path = "reference_metadata/tests.rs"]
mod tests;
