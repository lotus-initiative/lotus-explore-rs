// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `use_virtualization`, in their own file.

use super::*;

fn config() -> VirtualizationConfig {
    VirtualizationConfig {
        row_height_px: 100,
        overscan_rows: 2,
        viewport_fallback_px: 500,
        scroll_id: "test-scroll",
    }
}

#[test]
fn zero_rows_return_empty_window() {
    let state = compute_virtualization_state(config(), 0, 0, 0);
    assert_eq!(
        state,
        VirtualizationState {
            start_row: 0,
            end_row: 0,
            top_spacer_px: 0,
            bottom_spacer_px: 0,
        }
    );
    assert_eq!(state.visible_count(), 0);
}

#[test]
fn fallback_viewport_is_used_when_measurement_is_zero() {
    let state = compute_virtualization_state(config(), 100, 0, 0);
    assert_eq!(state.start_row, 0);
    assert_eq!(state.end_row, 9);
    assert_eq!(state.top_spacer_px, 0);
    assert_eq!(state.bottom_spacer_px, 9_100);
    assert_eq!(state.visible_count(), 9);
}

#[test]
fn overscan_window_clamps_at_dataset_end() {
    let state = compute_virtualization_state(config(), 10, 8, 200);
    assert_eq!(state.start_row, 6);
    assert_eq!(state.end_row, 10);
    assert_eq!(state.top_spacer_px, 600);
    assert_eq!(state.bottom_spacer_px, 0);
    assert_eq!(state.visible_count(), 4);
}

#[test]
fn first_visible_row_is_clamped_to_total_rows() {
    let state = compute_virtualization_state(config(), 3, 999, 200);
    assert_eq!(state.start_row, 1);
    assert_eq!(state.end_row, 3);
    assert_eq!(state.top_spacer_px, 100);
    assert_eq!(state.bottom_spacer_px, 0);
    assert_eq!(state.visible_count(), 2);
}

#[test]
fn zero_row_height_does_not_underflow_or_divide_by_zero() {
    let mut cfg = config();
    cfg.row_height_px = 0;
    let state = compute_virtualization_state(cfg, 10, 0, 500);
    assert!(state.visible_count() <= 10);
    assert_eq!(state.end_row, 10);
}

#[test]
fn every_row_of_three_million_is_reachable_within_the_height_cap() {
    let rows = 3_000_000;
    let row_height = 138;
    let viewport = 900;
    let cfg = VirtualizationConfig {
        row_height_px: row_height,
        overscan_rows: 4,
        viewport_fallback_px: viewport,
        scroll_id: "test-scroll",
    };
    let geometry = ScrollGeometry::new(rows, row_height, viewport);
    assert!(
        geometry.content_px() <= MAX_SCROLL_HEIGHT_PX,
        "the scroll content must stay under every browser's element height cap"
    );

    // Scrolled to the very bottom, the last row is rendered.
    let bottom_scroll = geometry.content_px() - viewport;
    let first = geometry.row_at(bottom_scroll);
    let state = compute_virtualization_state(cfg, rows, first, viewport);
    assert_eq!(state.end_row, rows, "the last row must be reachable");

    // The spacers and the rendered rows add up to the content height, so the
    // scrollbar does not jump as the window moves.
    for scroll in [0, 1_234_567, bottom_scroll / 2, bottom_scroll] {
        let first = geometry.row_at(scroll);
        let state = compute_virtualization_state(cfg, rows, first, viewport);
        let rendered = (state.end_row - state.start_row) * row_height;
        assert_eq!(
            state.top_spacer_px + rendered + state.bottom_spacer_px,
            geometry.content_px(),
            "layout height must be stable at scroll {scroll}"
        );
        assert!(
            state.top_spacer_px <= scroll,
            "the first visible row must not start below the viewport top at {scroll}"
        );
    }

    // Scrolling is monotonic: a lower scroll offset never shows a later row.
    let mut previous = 0;
    for scroll in (0..=bottom_scroll).step_by(997_331) {
        let row = geometry.row_at(scroll);
        assert!(row >= previous, "row order must follow scroll order");
        previous = row;
    }
}

#[test]
fn a_small_table_is_laid_out_one_pixel_per_pixel() {
    let geometry = ScrollGeometry::new(1_000, 100, 500);
    assert_eq!(geometry.content_px(), 100_000);
    assert_eq!(geometry.row_at(250), 2);
    assert_eq!(geometry.offset_of(7), 700);
}
