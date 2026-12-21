// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `SparseStrings` freeze, emptiness, and diagnostics accounting.

use super::*;

#[test]
fn sparse_strings_tracks_emptiness_and_freeze_drops_dedup_index() {
    let mut col = SparseStrings::default();
    assert!(col.is_empty());

    col.set(0, Some("alpha"));
    col.set(1, Some("beta"));
    col.set(2, Some("alpha"));
    assert!(!col.is_empty());
    assert_eq!(col.dedup.len(), 2);

    col.freeze();
    assert!(col.frozen);
    assert!(col.dedup.is_empty());

    // Subsequent writes lazily rebuild dedup without duplicating existing entries.
    assert_eq!(col.intern_text("alpha"), 0);
    assert_eq!(col.distinct_len(), 2);
    assert_eq!(col.dedup.len(), 2);
}

#[cfg(feature = "diagnostics")]
#[test]
fn sparse_strings_byte_footprint_matches_exact_accounting() {
    let mut col = SparseStrings::default();
    col.set(0, Some("abc"));
    col.set(1, Some("de"));
    col.set(2, Some("abc"));
    col.set(3, None);

    let u32_sz = std::mem::size_of::<u32>();
    let bucket_sz = std::mem::size_of::<Bucket>();
    let expected_unfrozen = 5 + 2 * u32_sz + 4 * u32_sz + INITIAL_BUCKETS * bucket_sz;
    assert_eq!(col.byte_footprint(), expected_unfrozen);

    col.freeze();
    let expected_frozen = 5 + 2 * u32_sz + 4 * u32_sz;
    assert_eq!(col.byte_footprint(), expected_frozen);
}
