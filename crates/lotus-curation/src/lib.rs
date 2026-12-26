// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![doc = include_str!("../README.md")]
// Awaiting the search means awaiting a JS promise on the browser, and a JS
// promise is `!Send` -- it holds an `Rc`. There is no `Send`-preserving way to
// hand control back to the single-threaded runtime that owns it, so every future
// here is `!Send` when built for wasm. Native keeps the guarantee; see the
// workspace's `nursery` note on why the deny is worth keeping.
#![cfg_attr(
    target_arch = "wasm32",
    allow(
        clippy::future_not_send,
        reason = "browser JS promises hold Rc and are single-threaded"
    )
)]

mod csl;
mod error;
mod input;
mod knowledge;
mod ledger;
mod quickstatements;
mod resolution;
mod row;
mod structure;
mod wikidata;
mod wikidata_query;

pub use csl::{
    CslWikidataCache, DOI_CSL_ACCEPT, DoiReferenceCache, enrich_reference_dependencies,
    enrich_reference_dependencies_with_cache, fetch_doi_reference_block,
    format_csl_reference_block, issn_lookup_query, orcid_lookup_query,
};
pub use error::{CurationError, CurationErrorKind};
pub use input::{parse_tabular, row_uniqueness_key, rows_to_tsv};
pub use knowledge::{
    LiveAnswer, LiveCheck, REVISED_ROW_NOTE, StructureKey, WIKIDATA_ACTION_API, WikidataLookup,
    check_live, is_revised_row, items_in_search_answer, live_items, look_up,
    reference_stub_for_doi, revised_row_statement, statement_search_url, to_result_row,
};
pub use ledger::{CreationLedger, creation_keys};
pub use quickstatements::{
    QS_REF_INFERRED_FROM_SMILES, build_quickstatements_bundle, escape_quickstatements,
    merge_new_compound_creates, qs_canonical_smiles_statement, qs_inchi_statement,
    qs_inchikey_statement, qs_isomeric_smiles_statement, qs_mass_statement, qs_statement_with_refs,
    quickstatements_v1,
};
pub use resolution::{DependencyResolution, MassResolution, WikidataCompound};
pub use row::{CurationInputRow, CurationResultRow, CurationStatus, QuickStatementsBundle};
pub use structure::{
    ConvertedStructure, convert_structures, extract_formula_from_inchi, has_stereo_marks,
    normalize_formula_for_wikidata, strip_stereo_marks,
};
pub use wikidata::{
    CURATION_SPARQL_PREFIXES, WD_CHEMICAL_COMPOUND_QID, WD_STEREOISOMER_GROUP_QID, WD_TAXON_QID,
    WD_TYPE_CHEMICAL_ENTITY_QID,
};
pub use wikidata_query::{
    build_compound_lookup_query, build_occurrence_query, build_occurrence_with_ref_query,
    build_reference_lookup_query, build_single_taxon_lookup_query, build_taxon_lookup_query,
    compound_by_inchikey_query, create_compound_statements, escape_sparql_string,
    extract_canonical_taxon_name, has_occurrence_query, has_occurrence_with_ref_query, is_binomial,
    normalize_taxon_lookup, property, qid_from_uri, qid_number, reference_by_doi_query,
    taxon_by_name_query, taxon_name_candidates,
};
