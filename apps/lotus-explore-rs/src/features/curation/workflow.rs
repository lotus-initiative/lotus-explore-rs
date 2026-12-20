// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
// Awaits `curate_rows`, which drives the non-`Send` `CurationKnowledgeRepository` futures
// and WebView `document::eval` calls across `.await`.
#![expect(
    clippy::future_not_send,
    reason = "awaits curate_rows driving ?Send CurationKnowledgeRepository futures and WebView document::eval calls"
)]

use crate::curation::curate_rows;
use crate::i18n::{
    Locale, msg_curation_failed, msg_curation_rate_limited, msg_done_nothing_to_copy,
    msg_done_review_copy, msg_prerequisites_pending, msg_rows_failed, msg_second_pass_done,
    msg_second_pass_still_pending_count,
};
use lotus_curation::{
    CurationError, CurationErrorKind, CurationInputRow, CurationResultRow, CurationStatus,
    QuickStatementsBundle, build_quickstatements_bundle, row_uniqueness_key,
};
use std::collections::HashMap;
use std::sync::Arc;

pub struct CurationOutcome {
    pub result_rows: Arc<[CurationResultRow]>,
    pub quickstatements: QuickStatementsBundle,
    pub awaiting_second_pass: bool,
    pub status_message: String,
}

pub fn format_curation_error(locale: Locale, detail: &str) -> String {
    if detail.contains("HTTP 429")
        || detail.contains("rate limited")
        || detail.contains("10 per 1 minute")
    {
        return msg_curation_rate_limited(locale).into();
    }

    msg_curation_failed(locale, detail)
}

pub fn format_curation_error_typed(locale: Locale, err: &CurationError) -> String {
    let detail = err.to_string();
    if matches!(err.kind(), CurationErrorKind::Transport) {
        return format_curation_error(locale, &detail);
    }
    msg_curation_failed(locale, &detail)
}

pub async fn run_curation(
    locale: Locale,
    snapshot: Vec<CurationInputRow>,
) -> Result<CurationOutcome, CurationError> {
    let (curated_rows, quickstatements) = curate_rows(locale, snapshot).await?;
    let pending_count = curated_rows
        .iter()
        .filter(|row| matches!(row.status, CurationStatus::PendingDependencies))
        .count();

    let status_message = if pending_count > 0 {
        msg_prerequisites_pending(locale, pending_count)
    } else {
        done_message(locale, &quickstatements)
    };

    let status_message = with_failed_rows(locale, &curated_rows, status_message);

    Ok(CurationOutcome {
        awaiting_second_pass: !quickstatements.dependencies.is_empty(),
        result_rows: Arc::from(curated_rows.into_boxed_slice()),
        quickstatements,
        status_message,
    })
}

/// "Done", saying whether there is anything to copy.
///
/// When every row is already complete on Wikidata the bundle is empty, and
/// "copy the `QuickStatements` block" pointed at a block that was not there.
fn done_message(locale: Locale, quickstatements: &QuickStatementsBundle) -> String {
    if quickstatements.main.trim().is_empty() && quickstatements.dependencies.trim().is_empty() {
        msg_done_nothing_to_copy(locale)
    } else {
        msg_done_review_copy(locale)
    }
}

/// Lead the notice with the failed rows, if any.
///
/// A run that ends with an error row used to report "Done. Review generated
/// rows..." all the same, which reads as success when nothing was generated
/// (issue #33). A pending-prerequisites notice is kept after it, since that
/// still says what to do next; a bare "done" is dropped.
fn with_failed_rows(locale: Locale, rows: &[CurationResultRow], status_message: String) -> String {
    let failed = rows
        .iter()
        .filter(|row| matches!(row.status, CurationStatus::Error))
        .count();
    if failed == 0 {
        return status_message;
    }
    let failed_message = msg_rows_failed(locale, failed);
    let is_plain_done = status_message == msg_done_review_copy(locale)
        || status_message == msg_done_nothing_to_copy(locale)
        || status_message == msg_second_pass_done(locale);
    if is_plain_done {
        failed_message
    } else {
        format!("{failed_message} {status_message}")
    }
}

pub fn second_pass_inputs(rows: &[CurationResultRow]) -> Vec<CurationInputRow> {
    rows.iter()
        .filter(|row| !row.dependency_blocks.is_empty())
        .map(|row| row.input.clone())
        .collect()
}

pub fn apply_second_pass(
    locale: Locale,
    previous_rows: &[CurationResultRow],
    updated_rows: Vec<CurationResultRow>,
) -> CurationOutcome {
    let mut by_key = updated_rows
        .into_iter()
        .map(|row| (row_uniqueness_key(&row.input), row))
        .collect::<HashMap<_, _>>();

    let mut merged_rows = previous_rows
        .iter()
        .map(|row| {
            let key = row_uniqueness_key(&row.input);
            by_key.remove(&key).unwrap_or_else(|| row.clone())
        })
        .collect::<Vec<_>>();

    lotus_curation::merge_new_compound_creates(&mut merged_rows);
    let quickstatements = build_quickstatements_bundle(&merged_rows);
    let pending_count = merged_rows
        .iter()
        .filter(|row| !row.dependency_blocks.is_empty())
        .count();
    let awaiting_second_pass = !quickstatements.dependencies.is_empty();

    let status_message = if awaiting_second_pass {
        msg_second_pass_still_pending_count(locale, pending_count)
    } else {
        msg_second_pass_done(locale).into()
    };
    let status_message = with_failed_rows(locale, &merged_rows, status_message);

    CurationOutcome {
        result_rows: Arc::from(merged_rows.into_boxed_slice()),
        quickstatements,
        awaiting_second_pass,
        status_message,
    }
}

#[cfg(test)]
#[path = "workflow/tests.rs"]
mod tests;
