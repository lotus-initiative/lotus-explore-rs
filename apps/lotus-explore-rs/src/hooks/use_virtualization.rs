// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Virtualization hook encapsulating scroll handling and visible row calculation.

/// Configuration for virtual scrolling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualizationConfig {
    /// Height of each row in pixels.
    pub row_height_px: usize,
    /// Number of extra rows to render outside viewport for smooth scrolling.
    pub overscan_rows: usize,
    /// Fallback viewport height if not yet measured.
    pub viewport_fallback_px: usize,
    /// DOM ID of the scroll container.
    pub scroll_id: &'static str,
}

/// Output state from virtualization hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualizationState {
    /// Index of first visible row.
    pub start_row: usize,
    /// Index of last visible row (exclusive).
    pub end_row: usize,
    /// Top padding in pixels.
    pub top_spacer_px: usize,
    /// Bottom padding in pixels.
    pub bottom_spacer_px: usize,
}

impl VirtualizationState {
    #[cfg(test)]
    #[must_use]
    pub const fn visible_count(self) -> usize {
        self.end_row.saturating_sub(self.start_row)
    }
}

/// The tallest scroll content the table lays out, in pixels.
///
/// Browsers cap an element's height: about 33.5M px in Chromium and about
/// 17.9M px in Firefox. Past that the spacer is silently clamped and the rows
/// below it cannot be scrolled to. At 138 px a row, that hid every row after
/// roughly 130k (Firefox) of a result the explorer promises in full. Content
/// taller than this is compressed: the scrollbar travels this many pixels and
/// each pixel of travel stands for more than one pixel of rows.
pub const MAX_SCROLL_HEIGHT_PX: usize = 8_000_000;

/// How the rows of a table map onto the scroll container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollGeometry {
    total_rows: usize,
    row_height_px: usize,
    viewport_px: usize,
    content_px: usize,
}

impl ScrollGeometry {
    /// The geometry of `total_rows` rows of `row_height_px` in a viewport of
    /// `viewport_px`.
    #[must_use]
    pub fn new(total_rows: usize, row_height_px: usize, viewport_px: usize) -> Self {
        let row_height_px = row_height_px.max(1);
        let natural_px = total_rows.saturating_mul(row_height_px);
        Self {
            total_rows,
            row_height_px,
            viewport_px,
            content_px: natural_px.min(MAX_SCROLL_HEIGHT_PX),
        }
    }

    /// Total scrollable content height.
    #[must_use]
    pub const fn content_px(self) -> usize {
        self.content_px
    }

    const fn is_compressed(self) -> bool {
        self.total_rows.saturating_mul(self.row_height_px) > self.content_px
    }

    const fn travel_px(self) -> usize {
        self.content_px.saturating_sub(self.viewport_px)
    }

    const fn travel_rows(self) -> usize {
        self.total_rows
            .saturating_sub(self.viewport_px / self.row_height_px)
    }

    /// The first row visible when the container is scrolled to `scroll_top_px`.
    #[must_use]
    pub fn row_at(self, scroll_top_px: usize) -> usize {
        let row = if self.is_compressed() {
            scale(
                scroll_top_px.min(self.travel_px()),
                self.travel_rows(),
                self.travel_px(),
            )
        } else {
            scroll_top_px / self.row_height_px
        };
        row.min(self.total_rows)
    }

    /// The scroll offset at which `row` is the first row visible.
    #[must_use]
    pub fn offset_of(self, row: usize) -> usize {
        if self.is_compressed() {
            scale(
                row.min(self.travel_rows()),
                self.travel_px(),
                self.travel_rows(),
            )
        } else {
            row.saturating_mul(self.row_height_px)
        }
    }
}

/// `value * numerator / denominator`, without overflow, and 0 for a zero
/// denominator.
fn scale(value: usize, numerator: usize, denominator: usize) -> usize {
    if denominator == 0 {
        return 0;
    }
    let scaled = (value as u128).saturating_mul(numerator as u128) / denominator as u128;
    usize::try_from(scaled).unwrap_or(usize::MAX)
}

/// Pure window calculation used by the hook and unit tests.
#[must_use]
pub fn compute_virtualization_state(
    config: VirtualizationConfig,
    total_rows: usize,
    first_visible_row: usize,
    viewport_height_px: usize,
) -> VirtualizationState {
    let viewport_height_px = if viewport_height_px == 0 {
        config.viewport_fallback_px
    } else {
        viewport_height_px
    };
    let row_height_px = config.row_height_px.max(1);
    let window_rows = ((viewport_height_px.saturating_add(row_height_px - 1)) / row_height_px)
        .max(1)
        .saturating_add(config.overscan_rows * 2);
    let first_row = first_visible_row.min(total_rows);
    let start_row = first_row.saturating_sub(config.overscan_rows);
    let end_row = start_row.saturating_add(window_rows).min(total_rows);

    // The rendered rows are full height; only the spacers are compressed. The
    // first visible row sits at the scroll offset that maps to it, and the
    // overscan above it hangs off that point.
    let geometry = ScrollGeometry::new(total_rows, row_height_px, viewport_height_px);
    let overscan_above_px = (first_row - start_row).saturating_mul(row_height_px);
    let top_spacer_px = geometry
        .offset_of(first_row)
        .saturating_sub(overscan_above_px);
    let rendered_px = (end_row - start_row).saturating_mul(row_height_px);
    let bottom_spacer_px = geometry
        .content_px()
        .saturating_sub(top_spacer_px.saturating_add(rendered_px));

    VirtualizationState {
        start_row,
        end_row,
        top_spacer_px,
        bottom_spacer_px,
    }
}

/// Hook that manages virtual scrolling state and calculations.
/// Always returns consistent state for SSR compatibility.
#[must_use]
pub fn use_virtualization(
    config: VirtualizationConfig,
    total_rows: usize,
    first_visible_row: usize,
    viewport_height_px: usize,
) -> VirtualizationState {
    compute_virtualization_state(config, total_rows, first_visible_row, viewport_height_px)
}

#[cfg(test)]
#[path = "use_virtualization/tests.rs"]
mod tests;
