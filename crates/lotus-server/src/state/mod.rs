// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Shared server runtime state: admission/upstream semaphores, bounded TTL caches,
//! in-flight request coalescing cells, and observability counters.

mod cache;
mod inflight;
mod metrics;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::sync::{OnceCell, Semaphore};

use crate::{config::AppConfig, dto::SearchResponse, errors::ApiError};

#[cfg(test)]
pub use self::cache::MAX_CACHED_SEARCH_ROWS;
#[cfg(test)]
pub use self::cache::{
    CachedExportResponse, CachedTaxonResolution, maybe_prune_cache_at, prune_cache,
};
pub use self::cache::{
    TimedCache, default_export_cache, default_search_cache, default_taxon_cache, export_cache_get,
    export_cache_put, search_cache_get, search_cache_put, taxon_cache_get, taxon_cache_put,
};
pub use self::inflight::search_inflight_guard;
#[cfg(test)]
pub use self::inflight::{search_inflight_cell, search_inflight_remove};
pub use self::metrics::RuntimeMetrics;

pub const TAXON_CACHE_TTL: Duration = Duration::from_hours(24);
pub const SEARCH_CACHE_TTL: Duration = Duration::from_mins(3);
pub const EXPORT_CACHE_TTL: Duration = Duration::from_mins(10);
pub const CACHE_PRUNE_INTERVAL: Duration = Duration::from_secs(20);
pub const MAX_TAXON_CACHE_ENTRIES: usize = 512;
pub const MAX_SEARCH_CACHE_ENTRIES: usize = 128;
pub const MAX_EXPORT_CACHE_ENTRIES: usize = 256;

pub type InFlightSearch = Arc<OnceCell<Result<Arc<SearchResponse>, ApiError>>>;

/// Shared state cloned across Axum request handlers.
#[derive(Clone, Debug)]
pub struct AppState {
    pub http: lotus_search::reqwest_client::ReqwestClient,
    pub default_limit: usize,
    pub request_timeout: Duration,
    /// How long an upstream query waits for a permit before the search is shed.
    pub upstream_queue_wait: Duration,
    pub request_permits: Arc<Semaphore>,
    /// Polite upstream budget for concurrent queries to `QLever`.
    pub upstream_permits: Arc<Semaphore>,
    pub taxon_cache: TimedCache<(Option<String>, Option<String>)>,
    pub search_cache: TimedCache<Arc<SearchResponse>>,
    pub export_cache: TimedCache<crate::dto::ExportUrlResponse>,
    pub search_inflight: Arc<Mutex<HashMap<String, InFlightSearch>>>,
    pub metrics: Arc<RuntimeMetrics>,
}

impl AppState {
    /// Construct initial server state sized from `config` with a pooled HTTP client.
    ///
    /// # Errors
    /// Returns [`lotus_search::FetchError`] if initializing the shared HTTP client fails.
    pub fn try_new(config: &AppConfig) -> Result<Self, lotus_search::FetchError> {
        let http = lotus_search::reqwest_client::ReqwestClient::new()?;
        Ok(Self {
            http,
            default_limit: config.default_limit,
            request_timeout: config.request_timeout,
            upstream_queue_wait: config.upstream_queue_wait,
            request_permits: Arc::new(Semaphore::new(config.max_concurrency)),
            upstream_permits: Arc::new(Semaphore::new(config.upstream_concurrency)),
            taxon_cache: default_taxon_cache(),
            search_cache: default_search_cache(),
            export_cache: default_export_cache(),
            search_inflight: Arc::new(Mutex::new(HashMap::new())),
            metrics: Arc::new(RuntimeMetrics::new()),
        })
    }

    #[cfg(test)]
    #[must_use]
    #[expect(clippy::expect_used, reason = "test helper builds loopback AppState")]
    pub fn new(config: &AppConfig) -> Self {
        Self::try_new(config).expect("ReqwestClient must build in tests")
    }
}
