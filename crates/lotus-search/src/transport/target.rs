// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Logical SPARQL services, resolved endpoints, and response handles.

use std::fmt;

use lotus_model::{QLEVER_WIKIDATA, WDQS_SCHOLARLY, WDQS_WIKIDATA};

use super::errors::FetchError;
use super::traits::ChunkedBody;

/// Logical SPARQL backend service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Service {
    /// Primary `QLever` Wikidata service.
    #[default]
    Qlever,
    /// Wikidata Query Service main graph.
    Wdqs,
    /// Wikidata Query Service scholarly subgraph.
    Scholarly,
}

impl Service {
    /// Default public URL for this service.
    #[must_use]
    pub const fn url(self) -> &'static str {
        match self {
            Self::Qlever => QLEVER_WIKIDATA,
            Self::Wdqs => WDQS_WIKIDATA,
            Self::Scholarly => WDQS_SCHOLARLY,
        }
    }

    const fn env_key(self) -> &'static str {
        match self {
            Self::Qlever => "LOTUS_QLEVER_ENDPOINT",
            Self::Wdqs => "LOTUS_WDQS_ENDPOINT",
            Self::Scholarly => "LOTUS_WDQS_SCHOLARLY_ENDPOINT",
        }
    }

    /// Effective endpoint URL, honouring the service's environment override.
    #[must_use]
    pub fn target(self) -> String {
        self.target_from(|key| std::env::var(key).ok())
    }

    /// Effective endpoint URL resolved using a caller-provided environment lookup.
    #[must_use]
    pub fn target_from<F>(self, mut env: F) -> String
    where
        F: FnMut(&str) -> Option<String>,
    {
        env(self.env_key())
            .and_then(|val| {
                let trimmed = val.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            })
            .unwrap_or_else(|| self.url().to_owned())
    }

    /// Human-readable service name for provenance metadata.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Qlever => "QLever",
            Self::Wdqs => "Wikidata Query Service",
            Self::Scholarly => "Wikidata Query Service (scholarly subgraph)",
        }
    }
}

impl fmt::Display for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Resolved SPARQL service paired with the concrete URL used for requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    service: Service,
    url: String,
}

impl Endpoint {
    /// Resolves `service` against process environment variables.
    #[must_use]
    pub fn new(service: Service) -> Self {
        Self::from_env(service, |key| std::env::var(key).ok())
    }

    /// Resolves `service` using an explicit environment reader.
    #[must_use]
    pub fn from_env<F>(service: Service, env: F) -> Self
    where
        F: FnMut(&str) -> Option<String>,
    {
        Self {
            service,
            url: service.target_from(env),
        }
    }

    /// Logical service targeted by this endpoint.
    #[must_use]
    pub const fn service(&self) -> Service {
        self.service
    }

    /// Resolved HTTP URL for this endpoint.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }
}

impl Default for Endpoint {
    fn default() -> Self {
        Self::new(Service::Qlever)
    }
}

/// Buffered SPARQL response paired with the answering endpoint.
#[derive(Debug, Clone)]
pub struct Answer {
    /// Endpoint that served the response.
    pub endpoint: Endpoint,
    /// Raw response bytes.
    pub body: Vec<u8>,
}

impl Answer {
    /// Decodes the response body as UTF-8.
    ///
    /// # Errors
    /// Returns [`FetchError::Parse`] if the body contains invalid UTF-8.
    pub fn text(self) -> Result<String, FetchError> {
        String::from_utf8(self.body)
            .map_err(|err| FetchError::Parse(format!("the response was not UTF-8: {err}")))
    }
}

/// Streaming SPARQL response handle paired with the answering endpoint.
pub struct StreamAnswer {
    /// Endpoint that served the response headers.
    pub endpoint: Endpoint,
    /// Chunked response body stream.
    pub chunks: ChunkedBody,
}

impl fmt::Debug for StreamAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamAnswer")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}
