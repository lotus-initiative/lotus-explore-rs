// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `app_state`, in their own file.

use super::*;

#[test]
fn app_state_default_is_inactive() {
    let state = AppState::default();
    assert!(state.download.pending_format.is_none());
    assert!(state.download.pending_invalid_format.is_none());
    assert!(!state.download.direct_execute);
    assert!(!state.metrics.waiting_loading_logged);
    assert!(!state.metrics.waiting_query_logged);
    assert!(!state.dark_mode);
}
