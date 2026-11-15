// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! [`MockRepository`] — a test stub for demonstrating SPARQL-only queries without backend dependencies.
//! Test-only mock repository used by explorer unit tests.

// `LotusRepository` is an async-fn-in-trait, so both methods below have to be
// spelled `async fn` however little they await. A stub that returns a canned
// response has nothing to await, and the lint cannot tell the trait signature
// apart from a choice made in the body.
#![expect(
    clippy::unused_async_trait_impl,
    reason = "LotusRepository is an AFIT: the `async fn` spelling is fixed by the trait"
)]

use lotus_explore_core::api::dto::SearchResponse;
use lotus_explore_core::ports::{LotusRepository, RepositoryError};
use lotus_model::SearchCriteria;

/// Test-only mock repository for unit tests without network dependencies.
#[derive(Clone)]
pub struct MockRepository {
    /// Fixed CSV response returned for every SPARQL call.
    pub sparql_response: Result<lotus_search::ResponseBody, RepositoryError>,
}

impl MockRepository {
    /// Returns fixed CSV bytes for all SPARQL calls; simulates no API.
    pub fn sparql_only(csv: Vec<u8>) -> Self {
        Self {
            sparql_response: Ok(csv.into()),
        }
    }

    /// Always returns a SPARQL network error.
    pub fn sparql_error(msg: impl Into<String>) -> Self {
        Self {
            sparql_response: Err(RepositoryError::network(msg.into())),
        }
    }
}

impl LotusRepository for MockRepository {
    async fn api_search(
        &self,
        _criteria: &SearchCriteria,
        _limit: usize,
        _include_counts: bool,
    ) -> Option<Result<SearchResponse, RepositoryError>> {
        None // Simulate "API not configured" — fall through to SPARQL.
    }

    async fn sparql_body(
        &self,
        _query: &str,
    ) -> Result<lotus_search::ResponseBody, RepositoryError> {
        self.sparql_response.clone()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl super::AppRepository for MockRepository {}
