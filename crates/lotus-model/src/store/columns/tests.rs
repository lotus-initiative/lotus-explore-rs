// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![allow(clippy::expect_used, clippy::indexing_slicing)]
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

#[test]
fn hash_u32_xor_folds_both_halves_of_fxhash() {
    let sample = "lotus-quercetin";
    let mut hasher = FxHasher::default();
    sample.as_bytes().hash(&mut hasher);
    let [b0, b1, b2, b3, b4, b5, b6, b7] = hasher.finish().to_le_bytes();
    let lo = u32::from_le_bytes([b0, b1, b2, b3]);
    let hi = u32::from_le_bytes([b4, b5, b6, b7]);
    let expected = lo ^ hi;
    assert_ne!(expected, 0);
    assert_ne!(expected, 1);
    assert_ne!(expected, lo | hi);
    assert_ne!(expected, lo & hi);
    assert_eq!(hash_u32(sample), expected);
}

#[test]
fn string_index_handles_hash_collisions_wraparound_and_growth() {
    let key_at_last_slot = (0..1000)
        .map(|i| format!("k{i}"))
        .find(|s| (hash_u32(s) as usize) & (INITIAL_BUCKETS - 1) == INITIAL_BUCKETS - 1)
        .expect("key hashing to last initial bucket");
    let arena = format!("other{key_at_last_slot}");
    let ends = [
        u32::try_from("other".len()).expect("len"),
        u32::try_from(arena.len()).expect("len"),
    ];
    let target_hash = hash_u32(&key_at_last_slot);
    let last = INITIAL_BUCKETS - 1;

    // Same hash tag pointing to "other" must NOT match target (`&&` vs `||`).
    let mut idx = StringIndex {
        buckets: vec![EMPTY_BUCKET; INITIAL_BUCKETS],
        count: 0,
    };
    idx.buckets[last] = Bucket {
        hash: target_hash,
        id: 0,
    };
    assert!(idx.probe_or_slot(&arena, &ends, &key_at_last_slot).is_err());

    // Real entry placed at slot 0 after wrap-around from slot `last` must be found.
    idx.buckets[0] = Bucket {
        hash: target_hash,
        id: 1,
    };
    assert_eq!(idx.probe_or_slot(&arena, &ends, &key_at_last_slot), Ok(1));

    // `place_hashed` must wrap from slot `last` to slot `0`.
    let mut placed = StringIndex {
        buckets: vec![EMPTY_BUCKET; INITIAL_BUCKETS],
        count: 0,
    };
    placed.buckets[last] = Bucket {
        hash: u32::try_from(last).expect("last"),
        id: 99,
    };
    placed.place_hashed(u32::try_from(last).expect("last"), 7);
    assert_eq!(placed.buckets[0].id, 7);
    assert_eq!(placed.count, 1);

    // Growth across 50% load factor must preserve all inserted entries.
    let mut col = SparseStrings::default();
    let values: Vec<String> = (0..20).map(|i| format!("val-{i}")).collect();
    for (i, v) in values.iter().enumerate() {
        assert_eq!(col.intern_text(v), u32::try_from(i).expect("id"));
    }
    assert_eq!(col.dedup.buckets.len(), INITIAL_BUCKETS * 4);
    assert_eq!(col.dedup.len(), 20);
    for (i, v) in values.iter().enumerate() {
        assert_eq!(col.intern_text(v), u32::try_from(i).expect("dedup id"));
    }
}
