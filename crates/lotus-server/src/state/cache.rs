// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Bounded, TTL-pruned in-memory caches for taxon, search, and export responses.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

fn lock_or_recover<'a, T>(mutex: &'a Mutex<T>, name: &'static str) -> MutexGuard<'a, T> {
    mutex.lock().unwrap_or_else(|err: PoisonError<_>| {
        log::error!("event=cache state=poisoned_mutex cache={name}");
        err.into_inner()
    })
}

use super::{
    AppState, CACHE_PRUNE_INTERVAL, EXPORT_CACHE_TTL, MAX_EXPORT_CACHE_ENTRIES,
    MAX_SEARCH_CACHE_ENTRIES, MAX_TAXON_CACHE_ENTRIES, SEARCH_CACHE_TTL, TAXON_CACHE_TTL,
};
use crate::dto::{ExportUrlResponse, SearchResponse};

#[derive(Clone, Debug)]
pub struct CachedEntry<V> {
    pub inserted_at: Instant,
    pub value: V,
}

pub type CachedTaxonResolution = CachedEntry<(Option<String>, Option<String>)>;
pub type CachedSearchResponse = CachedEntry<Arc<SearchResponse>>;
pub type CachedExportResponse = CachedEntry<ExportUrlResponse>;

fn cache_get<V: Clone>(
    cache: &Arc<Mutex<HashMap<String, CachedEntry<V>>>>,
    prune_after: &Arc<Mutex<Instant>>,
    ttl: Duration,
    max_entries: usize,
    key: &str,
) -> Option<V> {
    let mut cache = lock_or_recover(cache, "read");
    let now = Instant::now();
    maybe_prune_cache_at(&mut cache, prune_after, ttl, max_entries, now, |entry| {
        entry.inserted_at
    });
    get_fresh(&mut cache, key, ttl, now, |e| e.inserted_at).map(|entry| entry.value)
}

fn cache_put<V>(
    cache: &Arc<Mutex<HashMap<String, CachedEntry<V>>>>,
    prune_after: &Arc<Mutex<Instant>>,
    ttl: Duration,
    max_entries: usize,
    key: String,
    value: V,
) {
    if max_entries == 0 {
        return;
    }
    let mut cache = lock_or_recover(cache, "write");
    let now = Instant::now();
    maybe_prune_cache_at(&mut cache, prune_after, ttl, max_entries, now, |entry| {
        entry.inserted_at
    });
    ensure_capacity(&mut cache, &key, ttl, max_entries, now, |entry| {
        entry.inserted_at
    });
    cache.insert(
        key,
        CachedEntry {
            inserted_at: now,
            value,
        },
    );
}

pub fn search_cache_get(state: &AppState, key: &str) -> Option<Arc<SearchResponse>> {
    cache_get(
        &state.search_cache,
        &state.search_cache_prune_after,
        SEARCH_CACHE_TTL,
        MAX_SEARCH_CACHE_ENTRIES,
        key,
    )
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
    cache_put(
        &state.search_cache,
        &state.search_cache_prune_after,
        SEARCH_CACHE_TTL,
        MAX_SEARCH_CACHE_ENTRIES,
        key,
        value,
    );
}

pub fn export_cache_get(state: &AppState, key: &str) -> Option<ExportUrlResponse> {
    cache_get(
        &state.export_cache,
        &state.export_cache_prune_after,
        EXPORT_CACHE_TTL,
        MAX_EXPORT_CACHE_ENTRIES,
        key,
    )
}

pub fn export_cache_put(state: &AppState, key: String, value: ExportUrlResponse) {
    cache_put(
        &state.export_cache,
        &state.export_cache_prune_after,
        EXPORT_CACHE_TTL,
        MAX_EXPORT_CACHE_ENTRIES,
        key,
        value,
    );
}

pub fn taxon_cache_get(state: &AppState, key: &str) -> Option<(Option<String>, Option<String>)> {
    cache_get(
        &state.taxon_cache,
        &state.taxon_cache_prune_after,
        TAXON_CACHE_TTL,
        MAX_TAXON_CACHE_ENTRIES,
        key,
    )
}

pub fn taxon_cache_put(state: &AppState, key: String, value: (Option<String>, Option<String>)) {
    cache_put(
        &state.taxon_cache,
        &state.taxon_cache_prune_after,
        TAXON_CACHE_TTL,
        MAX_TAXON_CACHE_ENTRIES,
        key,
        value,
    );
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
    let is_fresh = cache
        .get(key)
        .is_some_and(|entry| now.saturating_duration_since(inserted_at(entry)) <= ttl);
    if is_fresh {
        cache.get(key).cloned()
    } else {
        cache.remove(key);
        None
    }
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
    let mut entries: Vec<(String, Instant)> = cache
        .iter()
        .map(|(k, v)| (k.clone(), inserted_at(v)))
        .collect();
    entries.sort_unstable_by_key(|(_, ts)| *ts);
    for (oldest_key, _) in entries.into_iter().take(excess) {
        cache.remove(&oldest_key);
    }
}

#[cfg(test)]
#[path = "cache/tests.rs"]
mod tests;
