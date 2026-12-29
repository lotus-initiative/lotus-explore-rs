// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `page_controller`, in their own file.

use super::*;

#[test]
fn should_autorun_only_when_pending_with_rows_and_no_results() {
    assert!(should_autorun(true, 2, false, 0));
    assert!(!should_autorun(false, 2, false, 0));
    assert!(!should_autorun(true, 0, false, 0));
    assert!(!should_autorun(true, 2, true, 0));
    assert!(!should_autorun(true, 2, false, 1));
}
