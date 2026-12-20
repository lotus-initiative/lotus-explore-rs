// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

pub mod wikidata;

use lotus_curation::{CurationError, LiveAnswer, WikidataCompound};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;

/// Type alias for boxed async results. Avoids `async-trait` macro expansion bloat.
pub type BoxedFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// Resolve or create taxon result: (`qid`, `quickstatements_lines`).
pub type ResolveTaxonResult = Result<(Option<String>, Vec<String>), CurationError>;

/// Stable data-access boundary for curation orchestration and enrichment.
/// Object-safe repository trait for querying and mutating Wikidata knowledge.
/// A `(compound, taxon)` pair, as the occurrence questions are keyed.
pub type OccurrencePair = (String, String);

/// A `(compound, taxon, reference)` triple: the same question, narrowed to a paper.
pub type OccurrenceTriple = (String, String, String);

pub trait CurationKnowledgeRepository: Send + Sync {
    /// Resolve or create a taxon entity by name.
    /// If `pre_resolved_qid` is provided and valid, returns it immediately.
    fn resolve_or_create_taxon(
        &self,
        name: &str,
        pre_resolved_qid: Option<&str>,
    ) -> BoxedFuture<'_, ResolveTaxonResult>;

    /// Check if a compound has a taxon occurrence with a specific reference (all three linked).
    fn compound_has_taxon_with_ref(
        &self,
        compound_qid: &str,
        taxon_qid: &str,
        ref_qid: &str,
    ) -> BoxedFuture<'_, Result<bool, CurationError>>;

    /// Check if a compound has a taxon occurrence (any reference).
    fn compound_has_taxon(
        &self,
        compound_qid: &str,
        taxon_qid: &str,
    ) -> BoxedFuture<'_, Result<bool, CurationError>>;

    /// Batch-resolve multiple taxon names to Wikidata QIDs.
    fn resolve_taxon_qids_batch(
        &self,
        names: &[String],
    ) -> BoxedFuture<'_, Result<HashMap<String, String>, CurationError>>;

    /// Batch-resolve multiple DOIs to Wikidata reference QIDs.
    fn resolve_reference_qids_batch(
        &self,
        dois: &[String],
    ) -> BoxedFuture<'_, Result<HashMap<String, String>, CurationError>>;

    /// Fetch every compound in a run with one query, keyed by `InChIKey`.
    ///
    /// Keys absent from the map are absent from Wikidata.
    fn fetch_compounds_by_inchikeys(
        &self,
        keys: &[String],
    ) -> BoxedFuture<'_, Result<HashMap<String, WikidataCompound>, CurationError>>;

    /// Which `(compound, taxon)` pairs Wikidata already records, in one query.
    ///
    /// Batch form of [`CurationKnowledgeRepository::compound_has_taxon`]. A set,
    /// not a map: the caller wants "which of these do I still have to write", and
    /// absence is `false`, which is what the `ASK` said.
    fn existing_occurrences(
        &self,
        pairs: &[OccurrencePair],
    ) -> BoxedFuture<'_, Result<HashSet<OccurrencePair>, CurationError>>;

    /// The same for `(compound, taxon, reference)`.
    fn existing_occurrences_with_ref(
        &self,
        triples: &[OccurrenceTriple],
    ) -> BoxedFuture<'_, Result<HashSet<OccurrenceTriple>, CurationError>>;

    /// Which items live Wikidata, not the query index, has with `property` = `value`.
    ///
    /// Asked before anything is created, because the index trails Wikidata
    /// and an item the previous batch created can be missing from it.
    fn live_items(&self, property: &str, value: &str) -> BoxedFuture<'_, LiveAnswer>;
}
