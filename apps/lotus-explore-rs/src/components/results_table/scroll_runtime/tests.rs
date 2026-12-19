// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `scroll_runtime`, in their own file.

use super::*;

#[test]
fn scroll_top_maps_to_first_visible_row() {
    assert_eq!(next_first_visible_row(0, 100, 50, 500), 0);
    assert_eq!(next_first_visible_row(250, 100, 50, 500), 2);
    assert_eq!(next_first_visible_row(990, 100, 50, 500), 9);
}

#[test]
fn next_first_visible_row_clamps_to_total_rows() {
    assert_eq!(next_first_visible_row(50_000, 100, 7, 500), 7);
}

#[test]
fn zero_row_height_is_safe() {
    assert_eq!(next_first_visible_row(50, 0, 7, 500), 0);
}

#[test]
fn sampled_row_height_falls_back_when_no_rows_are_measured() {
    assert_eq!(resolve_sampled_row_height_px(0, 0, 114), 114);
    assert_eq!(resolve_sampled_row_height_px(0, 0, 0), 1);
}

#[test]
fn sampled_row_height_uses_floor_average() {
    assert_eq!(resolve_sampled_row_height_px(520, 4, 114), 130);
    assert_eq!(resolve_sampled_row_height_px(523, 4, 114), 130);
}

#[test]
fn sampled_row_height_clamps_to_minimum_one_px() {
    assert_eq!(resolve_sampled_row_height_px(0, 4, 114), 1);
}
