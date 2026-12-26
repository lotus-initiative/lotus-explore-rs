// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![doc = include_str!("../README.md")]

// Used by integration tests in `tests/unit/` and `tests/export_fidelity.rs`.
#[cfg(test)]
use serde_json as _;

mod bulk;
mod export;
mod parse;
mod query;

pub use bulk::{
    ARCHIVE_PAGE_SIZE, ARCHIVE_SMILES_QUERY, ARCHIVE_SMILES_WITHOUT_INCHIKEY_QUERY,
    COMPOUND_CXSMILES_QUERY, COMPOUND_INCHIKEY_TAXON_QUERY, COMPOUND_LABEL_QUERY,
    COMPOUND_PARENT_QUERY, COMPOUND_SMARTS_QUERY, COMPOUND_SMILES_CAN_ALL_QUERY,
    COMPOUND_SMILES_ISO_ALL_QUERY, COMPOUND_TAXON_REFERENCE_QUERY, EXPORT_COMPOUNDS_QUERY,
    EXPORT_REFERENCES_QUERY, EXPORT_TAXA_QUERY, REFERENCE_DOI_COMPOUND_TAXON_QUERY,
    REFERENCE_PMID_COMPOUND_TAXON_QUERY, TAXON_NAME_QUERY, TAXON_NCBI_QUERY, TAXON_PARENT_QUERY,
    archive_page, extract_qid,
};
pub use export::{ExportFormat, RowExporter, sanitize_download_filename};
pub use parse::{
    CompoundMatch, CsvColumnarReader, CsvSplitter, ParseError, ReferenceMatch,
    TRUNCATION_TAIL_WINDOW, parse_compound_lookup_csv, parse_compounds_columnar,
    parse_compounds_csv, parse_compounds_csv_capped, parse_counts_csv, parse_reference_lookup_csv,
    parse_taxon_csv, truncation_notice,
};
pub use query::{
    DICTIONARY_VALUES_LIMIT, FallbackService, Nomenclature, SELECT_COLUMNS, STRUCTURE_LOOKUP_LIMIT,
    all_compounds_including_untaxonomised_query, all_compounds_query, base_query_for_criteria,
    compound_alias_query, compound_by_qid_query, compound_dictionary_query,
    compound_inchikey_query, compound_inchikey_skeleton_query, compound_label_query,
    compounds_by_taxon_query, compounds_by_taxon_query_with, construct_from_select,
    contains_taxon_qid, counts_query, dictionary_queries, dictionary_queries_for_scope,
    entity_dictionary_query, escape_sparql_string, escape_structure_literal, exact_compound_query,
    exact_compounds_query, has_data_row, is_reference_lookup, is_unnarrowed_query, limit_query,
    needs_split_occurrences, occurrences_query, plan_base_query, reference_by_doi_query,
    reference_by_qid_query, reference_dictionary_query, structure_compound_lookup_query,
    structure_search_query, structure_search_query_with, taxon_common_name_lookup_query,
    taxon_has_compounds_query, taxon_lookup_query, wdqs_fallback, with_filters,
};
