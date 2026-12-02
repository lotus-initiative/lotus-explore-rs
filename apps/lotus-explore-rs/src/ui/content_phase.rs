// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Common UI utilities and phase models.

use lotus_explore_core::explore::search_state::ExploreState;

/// High-level lifecycle phase for the results area viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentPhase {
    Welcome,
    Loading,
    Error,
    DownloadOnly,
    /// Searched once, then the form was edited and not yet re-run.
    Stale,
    Empty,
    Loaded,
}

impl ContentPhase {
    /// Derive the viewport lifecycle phase from the explore state and dirty flag.
    #[must_use]
    pub fn from_explore_state(explore: &ExploreState, criteria_dirty: bool) -> Self {
        Self::derive(
            explore.lifecycle.loading,
            explore.lifecycle.error.is_some(),
            explore.lifecycle.searched_once,
            explore.lifecycle.download_only_mode,
            !explore.result.set.is_empty(),
            criteria_dirty,
        )
    }

    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "internal decision table over independent lifecycle flags"
    )]
    pub(crate) const fn derive(
        loading: bool,
        has_error: bool,
        searched_once: bool,
        download_only_mode: bool,
        has_entries: bool,
        criteria_dirty: bool,
    ) -> Self {
        if loading {
            Self::Loading
        } else if has_error {
            Self::Error
        } else if download_only_mode {
            Self::DownloadOnly
        } else if !searched_once {
            Self::Welcome
        } else if criteria_dirty {
            // Edited but not yet re-run so the table does not appear to describe the edited form.
            Self::Stale
        } else if !has_entries {
            Self::Empty
        } else {
            Self::Loaded
        }
    }
}
