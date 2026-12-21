// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Extracts the upstream reason from `lotus-query`'s truncation notice string.
//!
//! Shared by both the error classifier and presenter so truncation detection
//! stays consistent across layers.

/// Substring identifying `lotus_query`'s truncation error message.
const NOTICE_CLAUSE: &str = "the endpoint stopped sending before the result was complete";

/// Delimiters wrapping the endpoint's reason (`... (the endpoint said: X); ...`).
const REASON_OPEN: &str = "(the endpoint said: ";
const REASON_CLOSE: &str = ");";

/// The endpoint's own reason, if this detail is its truncation notice.
///
/// `None` for every other parse failure, which is the case this exists to
/// distinguish.
#[must_use]
pub fn truncation_reason(detail: &str) -> Option<&str> {
    let after_notice = detail.split_once(NOTICE_CLAUSE)?.1;
    let after_open = after_notice.split_once(REASON_OPEN)?.1;
    // `.0`, not `.1`: the reason is what comes BEFORE the terminator, and
    // taking the other half returns the advice that follows it.
    let reason = after_open.split_once(REASON_CLOSE)?.0;
    let reason = reason.trim();
    (!reason.is_empty()).then_some(reason)
}

/// The known reasons, as `QLever` words them.
///
/// Matched case-insensitively and without the trailing stop, because the notice
/// is theirs and their punctuation is not a contract. Anything not in this list
/// is still reported -- as "a reason it did not give" -- rather than dropped,
/// because an unrecognised reason is still a reason.
const KNOWN_REASONS: [(&str, Reason); 2] = [
    ("operation timed out", Reason::TimedOut),
    ("query was canceled", Reason::Cancelled),
];

/// What the endpoint said, reduced to the two cases a reader can act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The query ran out of its time budget. A narrower query finishes.
    TimedOut,
    /// The query was cancelled. Retrying may work; the endpoint decided.
    Cancelled,
    /// The endpoint named a reason this build does not know.
    Other,
}

impl Reason {
    /// Classify the endpoint's own wording.
    #[must_use]
    pub fn of(reason: &str) -> Self {
        let folded = reason.trim().trim_end_matches('.').to_ascii_lowercase();
        KNOWN_REASONS
            .iter()
            .find(|(needle, _)| folded == *needle)
            .map_or(Self::Other, |(_, kind)| *kind)
    }
}

#[cfg(test)]
#[path = "truncation/tests.rs"]
mod tests;
