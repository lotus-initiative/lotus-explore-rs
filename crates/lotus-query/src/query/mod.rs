// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! SPARQL query builders, lookup probes, and query rewrite passes.

mod chem_query;
mod clause;
mod enrich;
mod names;
mod probes;
mod select;
mod shared;
mod taxon;
mod transform;

pub use chem_query::{
    base_query_for_criteria, plan_base_query, structure_search_query, structure_search_query_with,
};
pub use clause::{limit_query, with_filters};
pub use enrich::{
    DICTIONARY_VALUES_LIMIT, compound_dictionary_query, counts_query, dictionary_queries,
    dictionary_queries_for_scope, entity_dictionary_query, occurrences_query,
    reference_dictionary_query,
};
pub use names::{compound_alias_query, compound_label_query};
pub use probes::{
    STRUCTURE_LOOKUP_LIMIT, compound_by_qid_query, compound_inchikey_query,
    compound_inchikey_skeleton_query, has_data_row, reference_by_doi_query, reference_by_qid_query,
    structure_compound_lookup_query, taxon_common_name_lookup_query, taxon_has_compounds_query,
    taxon_lookup_query,
};
pub use select::{
    all_compounds_including_untaxonomised_query, all_compounds_query, compounds_by_taxon_query,
    compounds_by_taxon_query_with, exact_compound_query, exact_compounds_query,
};
pub use shared::{SELECT_COLUMNS, escape_sparql_string, escape_structure_literal};
pub use taxon::Nomenclature;
pub use transform::{
    FallbackService, construct_from_select, contains_taxon_qid, is_reference_lookup,
    is_unnarrowed_query, needs_split_occurrences, wdqs_fallback,
};
