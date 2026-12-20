// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Endpoint URLs, structure search modes, and halogen filter states.

use std::convert::Infallible;
use std::fmt;
use std::str::FromStr;

/// Primary `QLever` Wikidata SPARQL endpoint URL.
pub const QLEVER_WIKIDATA: &str = "https://qlever.dev/api/wikidata";

/// Fallback Wikidata Query Service endpoint URL.
pub const WDQS_WIKIDATA: &str = "https://query-next.wikidata.org/sparql";

/// Wikidata scholarly subgraph SPARQL endpoint URL.
pub const WDQS_SCHOLARLY: &str = "https://query-scholarly-next.wikidata.org/sparql";

/// IDSM Sachem chemical structure SPARQL endpoint URL.
pub const IDSM_SACHEM_ENDPOINT: &str = "https://idsm.elixir-czech.cz/sparql/endpoint/";

/// SPARQL backend selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SparqlEndpoint {
    /// Default `QLever` endpoint.
    #[default]
    Qlever,
    /// Wikidata Query Service fallback.
    Wdqs,
}

impl SparqlEndpoint {
    /// Returns `(url, display_name, description)` metadata tuple for this endpoint.
    #[must_use]
    pub const fn info(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Qlever => (
                QLEVER_WIKIDATA,
                "QLever Wikidata",
                "Fast SPARQL endpoint for Wikidata (QLever)",
            ),
            Self::Wdqs => (
                WDQS_WIKIDATA,
                "Wikidata Query Service",
                "Wikidata Query Service (QLever fallback)",
            ),
        }
    }
}

impl fmt::Display for SparqlEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Qlever => "QLever",
            Self::Wdqs => "Wikidata Query Service",
        })
    }
}

/// Default Tanimoto threshold for similarity matching (`0.85`).
///
/// The threshold is only read in similarity mode. It used to be `1.0`, which
/// made a similarity search a slower exact search: switching modes returned the
/// query compound and its fingerprint twins, and nothing similar. `0.85` is the
/// customary cut-off for "structurally similar" with path-based fingerprints.
pub const DEFAULT_STRUCTURE_THRESHOLD: f64 = 0.85;

/// Checks whether a Tanimoto similarity threshold is finite and in `(0.0, 1.0]`.
#[must_use]
pub const fn is_valid_structure_threshold(value: f64) -> bool {
    value.is_finite() && value > 0.0 && value <= 1.0
}

/// Structure matching strategy against the chemical index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub enum SmilesSearchType {
    /// Exact compound match without external structure search.
    #[default]
    Exact,
    /// Substructure match via structure service.
    Substructure,
    /// Tanimoto similarity match via structure service.
    Similarity,
}

impl SmilesSearchType {
    /// Whether this mode queries the external structure service.
    #[must_use]
    pub const fn needs_structure_service(self) -> bool {
        !matches!(self, Self::Exact)
    }

    /// Wire spelling used in URLs, JSON, and CLI flags.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Substructure => "substructure",
            Self::Similarity => "similarity",
        }
    }

    /// Case-insensitive parser that falls back to `Exact` on unknown inputs.
    #[must_use]
    pub fn parse(s: &str) -> Self {
        let token = s.trim();
        if token.eq_ignore_ascii_case("substructure") {
            Self::Substructure
        } else if token.eq_ignore_ascii_case("similarity") {
            Self::Similarity
        } else {
            Self::Exact
        }
    }
}

/// Presence constraint for an optional halogen element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub enum ElementState {
    /// Element may be present or absent.
    #[default]
    Allowed,
    /// Element must be present.
    Required,
    /// Element must be absent.
    Excluded,
}

impl ElementState {
    /// Wire spelling used in URLs, JSON, and CLI flags.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Required => "required",
            Self::Excluded => "excluded",
        }
    }

    /// Case-insensitive parser that falls back to `Allowed` on unknown inputs.
    #[must_use]
    pub fn parse(s: &str) -> Self {
        let token = s.trim();
        if token.eq_ignore_ascii_case("required") {
            Self::Required
        } else if token.eq_ignore_ascii_case("excluded") {
            Self::Excluded
        } else {
            Self::Allowed
        }
    }
}

macro_rules! display_via_as_str {
    ($($ty:ty),+) => {
        $(
            impl fmt::Display for $ty {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str(self.as_str())
                }
            }
        )+
    };
}

display_via_as_str!(SmilesSearchType, ElementState);

impl FromStr for ElementState {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self::parse(s))
    }
}
