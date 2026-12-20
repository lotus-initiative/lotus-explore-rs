// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Links that open a batch in `QuickStatements`, prefilled.
//!
//! The production tool, not `qs-dev.toolforge.org`: curated statements are meant
//! for Wikidata itself, and the batch shows up in the curator's history there.
//! The commands travel in the URL fragment (`#/v1=`), as documented on
//! `Help:QuickStatements`, so they are never sent to a server and a large batch
//! is not cut off by a request-line limit. Lines are joined with `||`, the
//! fragment's line separator.

const QS_HOME: &str = "https://quickstatements.toolforge.org/";
const QS_V1_PREFILL: &str = "https://quickstatements.toolforge.org/#/v1=";

pub fn build_qs_link(commands: &str) -> String {
    let lines: Vec<&str> = commands
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    if lines.is_empty() {
        return QS_HOME.into();
    }
    format!(
        "{QS_V1_PREFILL}{}",
        lotus_model::percent_encode(&lines.join("||"))
    )
}

#[cfg(test)]
#[path = "quickstatements/tests.rs"]
mod tests;
