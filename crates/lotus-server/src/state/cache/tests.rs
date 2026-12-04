// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for server cache capacity enforcement.

use super::*;

#[test]
fn ensure_capacity_preserves_existing_keys_and_evicts_only_at_or_above_limit() {
    let expired = Instant::now();
    let now = expired + Duration::from_secs(120);
    let ttl = Duration::from_secs(60);

    // Full cache with incoming key already present: must not evict.
    let mut full = HashMap::from([("a".to_string(), now), ("b".to_string(), now)]);
    ensure_capacity(&mut full, "a", ttl, 2, now, |t| *t);
    assert_eq!(full.len(), 2);

    // Over-capacity cache with new key: must prune down to max_entries - 1 = 0.
    let mut over = HashMap::from([("a".to_string(), now), ("b".to_string(), now)]);
    ensure_capacity(&mut over, "c", ttl, 1, now, |t| *t);
    assert_eq!(over.len(), 0);

    // Under-capacity cache with an expired entry: must not prune early.
    let mut under = HashMap::from([("old".to_string(), expired)]);
    ensure_capacity(&mut under, "new", ttl, 3, now, |t| *t);
    assert_eq!(under.len(), 1);
}
