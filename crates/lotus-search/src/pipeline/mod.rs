// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! End-to-end search resolution, query planning, and streaming execution.

mod fold;
mod inputs;
mod model;
mod runner;
mod stream;
mod taxon;

pub use fold::{
    columnar_from_chunks, columnar_from_chunks_reporting, enrich_columnar_reader,
    feed_chunks_reporting,
};
pub use inputs::{inputs_require_lookup, resolve_inputs, resolve_reference, resolve_structure};
pub use model::{
    ColumnarSearchResult, InputNote, ResolvedInputs, SearchError, SearchRequest, SearchResult,
    StreamProgress, StructureResolution, TaxonNote, TaxonResolution,
};
pub use runner::{
    build_base_query, build_execution_query, build_execution_query_with, counts, search,
    search_columnar,
};
pub use stream::{
    MAX_IN_PLACE_WAIT, SplitHooks, StreamedColumnar, fallback_target, in_place_wait,
    retry_rate_limited_in_place, stream_columnar,
};
pub use taxon::resolve_taxon;
