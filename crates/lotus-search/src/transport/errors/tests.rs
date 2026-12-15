// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `errors`, in their own file.

use super::*;
use std::time::Duration;

#[test]
fn the_qlever_budget_message_carries_its_retry_hint() {
    let err = FetchError::Http {
        status: 429,
        message: "The query was rejected because the queries from auto-ab0a1bf4 have used \
                  up their budget of 600s of query time per 3600s. Please retry in 757s"
            .into(),
    };
    assert!(err.is_rate_limited());
    assert!(err.is_endpoint_unavailable());
    assert_eq!(err.retry_after(), Some(Duration::from_secs(757)));
}

#[test]
fn no_hint_and_other_statuses_give_none() {
    let no_hint = FetchError::Http {
        status: 429,
        message: "Too Many Requests".into(),
    };
    assert_eq!(no_hint.retry_after(), None);
    let other = FetchError::Http {
        status: 503,
        message: "retry in 5s".into(),
    };
    assert_eq!(other.retry_after(), None);
    assert!(!other.is_rate_limited());
}
