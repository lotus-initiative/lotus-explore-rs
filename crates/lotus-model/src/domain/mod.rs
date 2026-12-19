// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Core LOTUS domain types, criteria, validation, and endpoints.

mod adduct;
mod checks;
mod records;
mod request;
mod vocab;

pub use adduct::{ADDUCTS, Adduct};
pub use checks::{ValidationError, validate_criteria};
pub use records::{
    CompoundEntry, DatasetStats, Rows, TaxonMatch, TaxonNameSource, inchikey_skeleton,
};
pub use request::{SearchCriteria, TaxonNomenclature};
pub use vocab::{
    DEFAULT_STRUCTURE_THRESHOLD, ElementState, IDSM_SACHEM_ENDPOINT, QLEVER_WIKIDATA,
    SmilesSearchType, SparqlEndpoint, WDQS_SCHOLARLY, WDQS_WIKIDATA, is_valid_structure_threshold,
};
