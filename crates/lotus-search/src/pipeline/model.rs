// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Search request, response, resolution, and error data structures.

use std::fmt;

use lotus_model::{
    ColumnarResultSet, CompoundEntry, DatasetStats, SearchCriteria, ValidationError,
};
use thiserror::Error;

use crate::transport::FetchError;

/// Capped search output including rows, optional full counts, taxon resolution, and query text.
#[derive(Debug, Clone, Default)]
pub struct SearchResult {
    /// Materialized occurrence rows, capped at the requested limit.
    pub rows: Vec<CompoundEntry>,
    /// Whole-result statistics, or `None` when counts failed on a truncated page.
    pub stats: Option<DatasetStats>,
    /// Resolved taxon filter metadata, if applicable.
    pub taxon: Option<TaxonResolution>,
    /// Advisory diagnostics from resolving the structure and the reference.
    pub input_notes: Vec<InputNote>,
    /// Filtered SPARQL query without `LIMIT`.
    pub query: String,
    /// `true` when additional rows exist beyond the requested cap.
    pub truncated: bool,
}

/// Complete uncapped search output stored in columnar layout.
#[derive(Debug, Clone, Default)]
pub struct ColumnarSearchResult {
    /// Complete columnar result set.
    pub set: ColumnarResultSet,
    /// The service that answered the main query: `QLever`, or a `WDQS` fallback.
    pub answered_by: crate::transport::Service,
    /// Resolved taxon filter metadata, if applicable.
    pub taxon: Option<TaxonResolution>,
    /// Advisory diagnostics from resolving the structure and the reference.
    pub input_notes: Vec<InputNote>,
    /// Filtered SPARQL query that produced the set.
    pub query: String,
}

/// Outcome of resolving a user-supplied taxon string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxonResolution {
    /// Resolved taxon QID, or `None` for wildcard / unrestricted taxon searches.
    pub qid: Option<String>,
    /// Normalized name or QID string that was queried.
    pub looked_up: String,
    /// Advisory diagnostics describing normalization or ambiguity.
    pub notes: Vec<TaxonNote>,
}

impl TaxonResolution {
    /// Returns `true` when no taxon filter restricts the search.
    #[must_use]
    pub const fn is_all_taxa(&self) -> bool {
        self.qid.is_none()
    }

    /// Returns the looked-up taxon label if non-empty.
    #[must_use]
    pub fn looked_up_name(&self) -> Option<&str> {
        (!self.looked_up.is_empty()).then_some(self.looked_up.as_str())
    }
}

/// Diagnostic note produced during taxon input resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaxonNote {
    /// Raw taxon text was standardized prior to querying.
    Standardized {
        /// Trimmed user input before standardization.
        original: String,
        /// Standardized string sent to Wikidata.
        looked_up: String,
    },
    /// Taxon matched via common name (`P1843`) rather than scientific name (`P225`).
    CommonName {
        /// Matched taxon name as returned by Wikidata.
        name: String,
        /// Resolved Wikidata QID.
        qid: String,
    },
    /// Multiple taxon candidates matched the input.
    Ambiguous {
        /// Up to four candidates formatted as `"Name (QID)"`, chosen first.
        candidates: Vec<String>,
    },
}

impl fmt::Display for TaxonNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Standardized {
                original,
                looked_up,
            } => write!(f, "taxon {original:?} was read as {looked_up:?}"),
            Self::CommonName { name, qid } => {
                write!(f, "matched common name as {name} ({qid})")
            }
            Self::Ambiguous { candidates } => write!(
                f,
                "several taxa matched ({}); using the first of {}",
                candidates.len(),
                candidates.join(", ")
            ),
        }
    }
}

/// Diagnostic note produced while resolving a structure or a reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputNote {
    /// The structure matched more compounds than an exact search keeps.
    StructureCapped {
        /// How many of them are searched.
        limit: usize,
    },
    /// Several Wikidata items carry the DOI.
    AmbiguousReference {
        /// Their QIDs, the one used first.
        candidates: Vec<String>,
    },
}

impl fmt::Display for InputNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StructureCapped { limit } => write!(
                f,
                "the structure matched more than {limit} compounds; only {limit} of them are searched, so the result is incomplete"
            ),
            Self::AmbiguousReference { candidates } => write!(
                f,
                "several references have this DOI ({}); using the first of {}",
                candidates.len(),
                candidates.join(", ")
            ),
        }
    }
}

/// Search parameters before upstream resolution and query assembly.
#[derive(Debug, Clone)]
pub struct SearchRequest {
    /// Filter criteria to evaluate.
    pub criteria: SearchCriteria,
    /// Upper publication-year bound used for validation and filtering.
    pub year_max: u16,
    /// Optional row cap for [`search`](crate::search); defaults to `500` when `None`.
    pub limit: Option<usize>,
}

impl SearchRequest {
    /// Creates an uncapped search request bounded by `year_max`.
    #[must_use]
    pub const fn new(criteria: SearchCriteria, year_max: u16) -> Self {
        Self {
            criteria,
            year_max,
            limit: None,
        }
    }

    /// Sets the maximum number of rows returned by [`search`](crate::search).
    #[must_use]
    pub const fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Top-level failure returned by [`search`](crate::search) and
/// [`search_columnar`](crate::search_columnar).
#[derive(Debug, Error)]
pub enum SearchError {
    /// Criteria failed domain validation.
    #[error(transparent)]
    Invalid(#[from] ValidationError),

    /// Upstream SPARQL or parsing step failed.
    #[error("the {stage} query failed: {source}")]
    Transport {
        /// Pipeline phase (`"taxon"`, `"structure or reference"`, or `"results"`).
        stage: &'static str,
        /// Underlying fetch or parse failure.
        #[source]
        source: FetchError,
    },
}

/// Resolved compound and reference identifiers substituted when building execution queries.
#[derive(Debug, Clone, Default)]
pub struct ResolvedInputs {
    /// Compound QIDs matched by a structure, `InChIKey`, or compound name lookup.
    pub compounds: Vec<String>,
    /// Canonical `SMILES` resolved from a QID, `InChIKey`, or compound name.
    pub smiles: Option<String>,
    /// Reference QID resolved from a DOI or reference QID input.
    pub reference_qid: Option<String>,
    /// What a reader should know about how the inputs were resolved.
    pub notes: Vec<InputNote>,
}

/// Result of resolving a chemical structure input string.
#[derive(Debug, Clone)]
pub struct StructureResolution {
    /// Distinct compound QIDs matched in first-seen order.
    pub compounds: Vec<String>,
    /// `true` when the structure matched more compounds than are kept.
    pub capped: bool,
    /// Canonical `SMILES` when found, otherwise the normalized input.
    pub smiles: String,
    /// Normalized input string that was looked up.
    pub looked_up: String,
}

/// Cumulative counts observed while folding a chunked CSV stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StreamProgress {
    /// Occurrence rows ingested so far.
    pub rows: usize,
    /// Payload bytes ingested so far.
    pub bytes: usize,
}

pub(super) const fn transport_err(stage: &'static str, source: FetchError) -> SearchError {
    SearchError::Transport { stage, source }
}
