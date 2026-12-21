// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Bounded, TTL-pruned in-memory caches for taxon, search, and export responses.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use super::{
    AppState, CACHE_PRUNE_INTERVAL, EXPORT_CACHE_TTL, MAX_EXPORT_CACHE_ENTRIES,
    MAX_SEARCH_CACHE_ENTRIES, MAX_TAXON_CACHE_ENTRIES, SEARCH_CACHE_TTL, TAXON_CACHE_TTL,
};
use crate::dto::{ExportUrlResponse, SearchResponse};

fn lock_or_recover<'a, T>(mutex: &'a Mutex<T>, name: &'static str) -> MutexGuard<'a, T> {
    mutex.lock().unwrap_or_else(|err: PoisonError<_>| {
        log::error!("event=cache state=poisoned_mutex cache={name}");
        err.into_inner()
    })
}

#[derive(Clone, Debug)]
pub struct CachedEntry<V> {
    pub inserted_at: Instant,
    pub value: V,
}

#[cfg(test)]
pub type CachedTaxonResolution = CachedEntry<(Option<String>, Option<String>)>;
#[cfg(test)]
pub type CachedExportResponse = CachedEntry<ExportUrlResponse>;

#[derive(Debug)]
struct TimedCacheInner<V> {
    entries: HashMap<String, CachedEntry<V>>,
    prune_after: Instant,
}

/// Bounded TTL cache owning both its entry map and next scheduled prune deadline
/// under a single mutex.
#[derive(Clone, Debug)]
pub struct TimedCache<V> {
    inner: Arc<Mutex<TimedCacheInner<V>>>,
    name: &'static str,
    ttl: Duration,
    max_entries: usize,
    prune_interval: Duration,
}

impl<V> TimedCache<V> {
    /// Creates an empty cache scheduled to prune after `prune_interval`.
    #[must_use]
    pub fn new(
        name: &'static str,
        ttl: Duration,
        max_entries: usize,
        prune_interval: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(TimedCacheInner {
                entries: HashMap::new(),
                prune_after: Instant::now() + prune_interval,
            })),
            name,
            ttl,
            max_entries,
            prune_interval,
        }
    }

    fn maybe_prune_locked(&self, inner: &mut TimedCacheInner<V>, now: Instant) {
        if now >= inner.prune_after {
            inner.prune_after = now + self.prune_interval;
            prune_cache_at(&mut inner.entries, self.ttl, self.max_entries, now, |e| {
                e.inserted_at
            });
        }
    }

    /// Inserts `value` under `key`, pruning expired or oldest entries when needed.
    pub fn put(&self, key: String, value: V) {
        if self.max_entries == 0 {
            return;
        }
        let mut inner = lock_or_recover(&self.inner, self.name);
        let now = Instant::now();
        self.maybe_prune_locked(&mut inner, now);
        ensure_capacity(
            &mut inner.entries,
            &key,
            self.ttl,
            self.max_entries,
            now,
            |e| e.inserted_at,
        );
        inner.entries.insert(
            key,
            CachedEntry {
                inserted_at: now,
                value,
            },
        );
    }

    #[cfg(test)]
    #[must_use]
    pub fn prune_after(&self) -> Instant {
        lock_or_recover(&self.inner, self.name).prune_after
    }

    #[cfg(test)]
    pub fn set_prune_after(&self, instant: Instant) {
        lock_or_recover(&self.inner, self.name).prune_after = instant;
    }

    #[cfg(test)]
    #[must_use]
    pub fn len(&self) -> usize {
        lock_or_recover(&self.inner, self.name).entries.len()
    }

    #[cfg(test)]
    pub fn insert_at(&self, key: String, inserted_at: Instant, value: V) {
        lock_or_recover(&self.inner, self.name)
            .entries
            .insert(key, CachedEntry { inserted_at, value });
    }
}

impl<V: Clone> TimedCache<V> {
    /// Returns a fresh cloned value for `key`, removing it if expired.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<V> {
        let mut inner = lock_or_recover(&self.inner, self.name);
        let now = Instant::now();
        self.maybe_prune_locked(&mut inner, now);
        get_fresh(&mut inner.entries, key, self.ttl, now, |e| e.inserted_at)
            .map(|entry| entry.value)
    }
}

pub fn search_cache_get(state: &AppState, key: &str) -> Option<Arc<SearchResponse>> {
    state.search_cache.get(key)
}

/// The largest response, in rows, the search cache keeps.
///
/// The cache bounds its entry count, not its bytes, so one entry per slot at
/// the response ceiling would hold gigabytes. Small and medium searches are the
/// ones repeated (the back button, a shared link opened twice); a large one is
/// answered again from upstream rather than pinned in memory for minutes.
pub const MAX_CACHED_SEARCH_ROWS: usize = 5_000;

pub fn search_cache_put(state: &AppState, key: String, value: Arc<SearchResponse>) {
    if value.rows.len() > MAX_CACHED_SEARCH_ROWS {
        return;
    }
    state.search_cache.put(key, value);
}

pub fn export_cache_get(state: &AppState, key: &str) -> Option<ExportUrlResponse> {
    state.export_cache.get(key)
}

pub fn export_cache_put(state: &AppState, key: String, value: ExportUrlResponse) {
    state.export_cache.put(key, value);
}

pub fn taxon_cache_get(state: &AppState, key: &str) -> Option<(Option<String>, Option<String>)> {
    state.taxon_cache.get(key)
}

pub fn taxon_cache_put(state: &AppState, key: String, value: (Option<String>, Option<String>)) {
    state.taxon_cache.put(key, value);
}

pub fn default_taxon_cache() -> TimedCache<(Option<String>, Option<String>)> {
    TimedCache::new(
        "taxon",
        TAXON_CACHE_TTL,
        MAX_TAXON_CACHE_ENTRIES,
        CACHE_PRUNE_INTERVAL,
    )
}

pub fn default_search_cache() -> TimedCache<Arc<SearchResponse>> {
    TimedCache::new(
        "search",
        SEARCH_CACHE_TTL,
        MAX_SEARCH_CACHE_ENTRIES,
        CACHE_PRUNE_INTERVAL,
    )
}

pub fn default_export_cache() -> TimedCache<ExportUrlResponse> {
    TimedCache::new(
        "export",
        EXPORT_CACHE_TTL,
        MAX_EXPORT_CACHE_ENTRIES,
        CACHE_PRUNE_INTERVAL,
    )
}

fn get_fresh<V: Clone, F>(
    cache: &mut HashMap<String, V>,
    key: &str,
    ttl: Duration,
    now: Instant,
    inserted_at: F,
) -> Option<V>
where
    F: Fn(&V) -> Instant,
{
    if let Some(entry) = cache.get(key) {
        if now.saturating_duration_since(inserted_at(entry)) <= ttl {
            return Some(entry.clone());
        }
        cache.remove(key);
    }
    None
}

fn ensure_capacity<V, F>(
    cache: &mut HashMap<String, V>,
    incoming_key: &str,
    ttl: Duration,
    max_entries: usize,
    now: Instant,
    inserted_at: F,
) where
    F: Fn(&V) -> Instant,
{
    if cache.contains_key(incoming_key) || cache.len() < max_entries {
        return;
    }
    prune_cache_at(cache, ttl, max_entries.saturating_sub(1), now, inserted_at);
}

#[cfg(test)]
pub fn maybe_prune_cache_at<V, F>(
    cache: &mut HashMap<String, V>,
    prune_after: &Arc<Mutex<Instant>>,
    ttl: Duration,
    max_entries: usize,
    now: Instant,
    inserted_at: F,
) where
    F: Fn(&V) -> Instant,
{
    let should_prune = {
        let mut next_prune = lock_or_recover(prune_after, "prune_after");
        if now < *next_prune {
            false
        } else {
            *next_prune = now + CACHE_PRUNE_INTERVAL;
            true
        }
    };

    if should_prune {
        prune_cache_at(cache, ttl, max_entries, now, inserted_at);
    }
}

#[cfg(test)]
pub fn prune_cache<V, F>(
    cache: &mut HashMap<String, V>,
    ttl: Duration,
    max_entries: usize,
    inserted_at: F,
) where
    F: Fn(&V) -> Instant,
{
    prune_cache_at(cache, ttl, max_entries, Instant::now(), inserted_at);
}

fn prune_cache_at<V, F>(
    cache: &mut HashMap<String, V>,
    ttl: Duration,
    max_entries: usize,
    now: Instant,
    inserted_at: F,
) where
    F: Fn(&V) -> Instant,
{
    cache.retain(|_, value| now.saturating_duration_since(inserted_at(value)) <= ttl);
    if cache.len() <= max_entries {
        return;
    }
    let excess = cache.len() - max_entries;
    if excess == 1 {
        let oldest = cache
            .iter()
            .min_by(|(ka, va), (kb, vb)| {
                inserted_at(va)
                    .cmp(&inserted_at(vb))
                    .then_with(|| ka.cmp(kb))
            })
            .map(|(k, _)| k.clone());
        if let Some(oldest_key) = oldest {
            cache.remove(&oldest_key);
        }
        return;
    }
    let mut entries: Vec<(&str, Instant)> = cache
        .iter()
        .map(|(k, v)| (k.as_str(), inserted_at(v)))
        .collect();
    let victims: Vec<String> = {
        let (head, _, _) = entries.select_nth_unstable_by(excess - 1, |(ka, ta), (kb, tb)| {
            ta.cmp(tb).then_with(|| ka.cmp(kb))
        });
        head.iter().map(|(k, _)| (*k).to_owned()).collect()
    };
    let victim_key = entries.get(excess - 1).map(|(k, _)| (*k).to_owned());
    for key in victims {
        cache.remove(&key);
    }
    if let Some(key) = victim_key {
        cache.remove(&key);
    }
}

#[cfg(test)]
#[path = "cache/tests.rs"]
mod tests;
