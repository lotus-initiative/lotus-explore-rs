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

#[test]
fn maybe_prune_locked_enforces_deadline_boundary_and_advances_interval() {
    let interval = Duration::from_secs(60);
    let cache: TimedCache<u32> = TimedCache::new("test", Duration::from_secs(120), 4, interval);
    let mut inner = lock_or_recover(&cache.inner, cache.name);
    let stale = Instant::now();
    let base_now = stale + Duration::from_secs(500);
    let deadline = base_now + Duration::from_secs(10);
    inner.entries.insert(
        "stale".to_string(),
        CachedEntry {
            inserted_at: stale,
            value: 1,
        },
    );
    inner.prune_after = deadline;

    // Strictly before deadline: must neither prune nor move prune_after.
    cache.maybe_prune_locked(&mut inner, base_now);
    assert_eq!(inner.entries.len(), 1);
    assert_eq!(inner.prune_after, deadline);

    // At exact deadline (now == prune_after): must prune and advance by interval.
    cache.maybe_prune_locked(&mut inner, deadline);
    assert!(inner.entries.is_empty());
    assert_eq!(
        inner.prune_after,
        deadline + interval,
        "prune_after must advance forward by prune_interval"
    );
}

#[test]
fn prune_cache_at_evicts_oldest_deterministically_for_single_and_multiple_excess() {
    let base = Instant::now();
    let now = base + Duration::from_secs(50);
    let ttl = Duration::from_secs(60);
    let at = |secs_ago: u64| base + Duration::from_secs(50 - secs_ago);

    // excess == 1 path: evicts oldest, breaking ties by key ascending.
    let mut single = HashMap::from([
        ("b".to_string(), at(30)),
        ("a".to_string(), at(30)),
        ("c".to_string(), at(10)),
    ]);
    prune_cache_at(&mut single, ttl, 2, now, |v| *v);
    assert!(!single.contains_key("a"));
    assert!(single.contains_key("b"));
    assert!(single.contains_key("c"));

    // excess > 1 path: evicts the two oldest, breaking ties by key ascending.
    let mut multi = HashMap::from([
        ("c".to_string(), at(40)),
        ("b".to_string(), at(20)),
        ("a".to_string(), at(20)),
        ("d".to_string(), at(5)),
    ]);
    prune_cache_at(&mut multi, ttl, 2, now, |v| *v);
    assert!(!multi.contains_key("c"));
    assert!(!multi.contains_key("a"));
    assert!(multi.contains_key("b"));
    assert!(multi.contains_key("d"));
}
