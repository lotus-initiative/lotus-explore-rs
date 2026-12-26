// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![doc = include_str!("../README.md")]
#![allow(
    unused_crate_dependencies,
    reason = "self dev-dependency activates the testing feature during test builds"
)]

mod domain;
mod store;
mod text;
pub mod utc;

#[cfg(feature = "testing")]
#[cfg_attr(docsrs, doc(cfg(feature = "testing")))]
pub mod testing;

pub use domain::{
    ADDUCTS, Adduct, ChargedMass, CompoundEntry, DEFAULT_STRUCTURE_THRESHOLD, DatasetStats,
    ElementState, IDSM_SACHEM_ENDPOINT, QLEVER_WIKIDATA, SearchCriteria, SmilesSearchType,
    SparqlEndpoint, TaxonMatch, TaxonNameSource, TaxonNomenclature, ValidationError,
    WDQS_SCHOLARLY, WDQS_WIKIDATA, inchikey_skeleton, is_valid_structure_threshold,
    validate_criteria,
};
pub use store::{
    Bitmask, ColumnarBuilder, ColumnarResultSet, FilterPlan, FilterSpec, NO_VALUE, QidDictionary,
    Range, RawRow, SparseStrings, StatementId, contains_folded, folded, qid_text, write_qid,
};
pub use text::{
    Formula, FormulaQuery, REFERENCE_INPUT_EXAMPLES, STRUCTURE_INPUT_EXAMPLES, StructureKind,
    classify_structure, could_be_a_compound_name, doi_url, encode_hex_lower, escape_double_quoted,
    is_qid, looks_like_doi, looks_like_inchikey, looks_like_inchikey_skeleton,
    looks_like_reference_qid, names_a_compound, non_empty, normalize_doi,
    normalize_formula_subscripts, normalize_qid, normalize_structure, parse_formula,
    percent_decode, percent_encode, push_hex_lower, qid_number, sanitize_qid, smiles_charge,
    standardize_taxon_name, strip_doi_prefix,
};

/// HTTP base URI for Wikidata entities.
pub const WIKIDATA_ENTITY_BASE: &str = "http://www.wikidata.org/entity/";

/// HTTPS base URI for Wikidata entities.
pub const WIKIDATA_ENTITY_BASE_HTTPS: &str = "https://www.wikidata.org/entity/";

/// HTTP base URI for Wikidata statement nodes.
pub const WIKIDATA_STATEMENT_BASE: &str = "http://www.wikidata.org/entity/statement/";

/// HTTPS base URI for Wikidata statement nodes.
pub const WIKIDATA_STATEMENT_BASE_HTTPS: &str = "https://www.wikidata.org/entity/statement/";

/// HTTP base URI for Wikidata reference nodes.
pub const WIKIDATA_REFERENCE_BASE: &str = "http://www.wikidata.org/reference/";

/// HTTPS base URI for Wikidata reference nodes.
pub const WIKIDATA_REFERENCE_BASE_HTTPS: &str = "https://www.wikidata.org/reference/";

/// Mass of an electron, in daltons (CODATA).
pub(crate) const ELECTRON_MASS_DA: f64 = 0.000_548_579_909;

/// Upper molecular mass limit in daltons.
pub const MASS_MAX: f64 = 10_000.0;

/// Earliest accepted publication year.
pub const YEAR_MIN: u16 = 1800;

/// Default upper atom-count bounds for filterable elements.
pub mod element_max {
    /// Max carbon atoms.
    pub const C: u16 = 512;
    /// Max hydrogen atoms.
    pub const H: u16 = 1_024;
    /// Max nitrogen atoms.
    pub const N: u16 = 256;
    /// Max oxygen atoms.
    pub const O: u16 = 256;
    /// Max phosphorus atoms.
    pub const P: u16 = 128;
    /// Max sulfur atoms.
    pub const S: u16 = 64;
}

/// Wikidata property pairs representing taxon nomenclatural relationships.
pub mod taxon_nomenclature {
    /// Bidirectional Wikidata property pair for one nomenclatural relationship.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Relation {
        /// Query-parameter and UI key.
        pub id: &'static str,
        /// Zero-based index into a 4-toggle array.
        pub slot: usize,
        /// CURIE leading from an accepted name toward a synonym/older name.
        pub from_accepted: &'static str,
        /// CURIE leading back toward the accepted/newer name.
        pub to_accepted: &'static str,
    }

    /// Accepted name and taxon synonym pair (`P1420` / `P12763`).
    pub const ACCEPTED_SYNONYM: Relation = Relation {
        id: "accepted",
        slot: 0,
        from_accepted: "wdt:P1420",
        to_accepted: "wdt:P12763",
    };

    /// New combination and basionym pair (`P566` / `P12766`).
    pub const BASIONYM: Relation = Relation {
        id: "basionym",
        slot: 1,
        from_accepted: "wdt:P566",
        to_accepted: "wdt:P12766",
    };

    /// Current name and original combination / protonym pair (`P1403` / `P12765`).
    pub const PROTONYM: Relation = Relation {
        id: "protonym",
        slot: 2,
        from_accepted: "wdt:P1403",
        to_accepted: "wdt:P12765",
    };

    /// Replacement name and replaced synonym pair (`P694` / `P12764`).
    pub const REPLACEMENT: Relation = Relation {
        id: "replacement",
        slot: 3,
        from_accepted: "wdt:P694",
        to_accepted: "wdt:P12764",
    };

    /// Canonical ordering of all four nomenclatural relations.
    pub const ALL: [Relation; 4] = [ACCEPTED_SYNONYM, BASIONYM, PROTONYM, REPLACEMENT];

    impl Relation {
        /// Both CURIEs `[from_accepted, to_accepted]`.
        #[must_use]
        pub const fn properties(self) -> [&'static str; 2] {
            [self.from_accepted, self.to_accepted]
        }
    }
}
