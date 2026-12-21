// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for canonical edge accumulation ordering.

use super::*;

#[test]
fn record_edge_canonicalizes_pair_order() {
    let comp = NodeKey::new(NodeKind::Compound, 1);
    let tax = NodeKey::new(NodeKind::Taxon, 10);
    let mut forward = FxHashMap::default();
    record_edge(&mut forward, comp, tax, Some(100));
    let mut reverse = FxHashMap::default();
    record_edge(&mut reverse, tax, comp, Some(100));

    assert!(
        forward.contains_key(&(comp, tax)),
        "forward insertion must use canonical pair key"
    );
    assert!(
        reverse.contains_key(&(comp, tax)),
        "reverse insertion must use canonical pair key"
    );
}

#[test]
fn edge_accum_tracks_occurrences_and_inline_corroborators_across_thresholds() {
    let mut uncorroborated = EdgeAccum::default();
    uncorroborated.record(None);
    uncorroborated.record(None);
    assert_eq!(
        uncorroborated.weight(),
        2,
        "edges without corroborators use occurrence count"
    );

    let mut accum = EdgeAccum::default();
    accum.record(Some(10));
    accum.record(Some(10));
    assert_eq!(accum.weight(), 1, "single unique corroborator has weight 1");

    accum.record(Some(20));
    accum.record(Some(10));
    accum.record(Some(20));
    assert_eq!(
        accum.weight(),
        2,
        "two distinct corroborators have weight 2 despite duplicate observations"
    );

    accum.record(Some(30));
    accum.record(Some(20));
    accum.record(Some(40));
    assert_eq!(
        accum.weight(),
        4,
        "transition to HashSet tracks 3+ distinct corroborators accurately"
    );
}

#[test]
fn a_third_distinct_corroborator_straight_after_two_counts_as_three() {
    let mut accum = EdgeAccum::default();
    accum.record(Some(10));
    accum.record(Some(20));
    accum.record(Some(30));
    assert_eq!(accum.weight(), 3);

    let mut repeated = EdgeAccum::default();
    repeated.record(Some(10));
    repeated.record(Some(20));
    repeated.record(Some(20));
    repeated.record(Some(10));
    assert_eq!(repeated.weight(), 2, "repeats of the first two add nothing");
}
