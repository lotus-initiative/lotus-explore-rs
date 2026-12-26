// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Data Transfer Objects (DTOs) for the LOTUS API client.

use lotus_model::WIKIDATA_STATEMENT_BASE;
use lotus_model::{CompoundEntry, DatasetStats, ElementState, SearchCriteria, SmilesSearchType};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// How a structure is matched against the compound it names.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum ApiSmilesSearchType {
    /// The same molecule.
    Exact,
    /// A molecule containing the given one.
    Substructure,
    /// A molecule similar to the given one.
    Similarity,
}

impl From<SmilesSearchType> for ApiSmilesSearchType {
    fn from(value: SmilesSearchType) -> Self {
        match value {
            SmilesSearchType::Exact => Self::Exact,
            SmilesSearchType::Substructure => Self::Substructure,
            SmilesSearchType::Similarity => Self::Similarity,
        }
    }
}

impl From<ApiSmilesSearchType> for SmilesSearchType {
    fn from(value: ApiSmilesSearchType) -> Self {
        match value {
            ApiSmilesSearchType::Exact => Self::Exact,
            ApiSmilesSearchType::Substructure => Self::Substructure,
            ApiSmilesSearchType::Similarity => Self::Similarity,
        }
    }
}

/// What the server is told to do with an element.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum ApiElementState {
    /// The element may be present.
    Allowed,
    /// The element must be present.
    Required,
    /// The element must be absent.
    Excluded,
}

impl From<ElementState> for ApiElementState {
    fn from(value: ElementState) -> Self {
        match value {
            ElementState::Allowed => Self::Allowed,
            ElementState::Required => Self::Required,
            ElementState::Excluded => Self::Excluded,
        }
    }
}

impl From<ApiElementState> for ElementState {
    fn from(value: ApiElementState) -> Self {
        match value {
            ApiElementState::Allowed => Self::Allowed,
            ApiElementState::Required => Self::Required,
            ApiElementState::Excluded => Self::Excluded,
        }
    }
}

/// The body of a `POST /v1/search`.
///
/// Built from a [`SearchCriteria`] rather than assembled by hand, so the
/// request always says the same thing the query does. A field is left out
/// rather than sent as a default, because the server treats "absent" and
/// "present but empty" differently for the year bounds.
#[derive(Debug, Serialize)]
pub struct SearchRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    taxon: Option<String>,
    /// A Wikidata QID (e.g. `"Q23118"`) or DOI (resolved to its QID by the server).
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taxon_accepted_synonyms: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taxon_basionyms: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taxon_protonyms: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taxon_replacements: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    structure: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    structure_search: Option<ApiSmilesSearchType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    structure_threshold: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mass_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mass_max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    year_min: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    year_max: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    formula_exact: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    c_min: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    c_max: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    h_min: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    h_max: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    n_min: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    n_max: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    o_min: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    o_max: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    p_min: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    p_max: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    s_min: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    s_max: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    f_state: Option<ApiElementState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cl_state: Option<ApiElementState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    br_state: Option<ApiElementState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    i_state: Option<ApiElementState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    include_counts: Option<bool>,
}

impl SearchRequest {
    /// The request that asks for the search the criteria describe.
    ///
    /// `year` is the current year, not a year read from a clock: the criteria
    /// know a publication year up to some bound, and whether that bound is
    /// still "the future" is a question about today. The caller supplies
    /// today.
    #[must_use]
    pub fn from_criteria(
        criteria: &SearchCriteria,
        limit: usize,
        include_counts: bool,
        year: u16,
    ) -> Self {
        let taxon = criteria.taxon.trim();
        let smiles = lotus_model::normalize_structure(&criteria.structure);
        let has_smiles = !smiles.is_empty();
        let formula_exact = criteria.formula_exact.trim();

        let has_finite_mass = criteria.has_mass_filter()
            && criteria.mass_min.is_finite()
            && criteria.mass_max.is_finite();

        Self {
            taxon: (!taxon.is_empty()).then(|| taxon.to_string()),
            reference: {
                let reference = criteria.reference.trim();
                (!reference.is_empty()).then(|| reference.to_string())
            },
            taxon_accepted_synonyms: (!criteria.taxon_names.accepted_synonyms).then_some(false),
            taxon_basionyms: (!criteria.taxon_names.basionyms).then_some(false),
            taxon_protonyms: (!criteria.taxon_names.protonyms).then_some(false),
            taxon_replacements: (!criteria.taxon_names.replacements).then_some(false),
            structure: has_smiles.then_some(smiles),
            structure_search: has_smiles.then_some(criteria.structure_search.into()),
            structure_threshold: (criteria.structure_search == SmilesSearchType::Similarity
                && has_smiles
                && criteria.structure_threshold.is_finite())
            .then_some(criteria.structure_threshold),
            mass_min: has_finite_mass.then_some(criteria.mass_min),
            mass_max: has_finite_mass.then_some(criteria.mass_max),
            year_min: criteria.has_year_filter(year).then_some(criteria.year_min),
            year_max: criteria.has_year_filter(year).then_some(criteria.year_max),
            formula_exact: (criteria.formula_enabled && !formula_exact.is_empty())
                .then(|| formula_exact.to_string()),
            c_min: criteria.formula_enabled.then_some(criteria.c_min),
            c_max: criteria.formula_enabled.then_some(criteria.c_max),
            h_min: criteria.formula_enabled.then_some(criteria.h_min),
            h_max: criteria.formula_enabled.then_some(criteria.h_max),
            n_min: criteria.formula_enabled.then_some(criteria.n_min),
            n_max: criteria.formula_enabled.then_some(criteria.n_max),
            o_min: criteria.formula_enabled.then_some(criteria.o_min),
            o_max: criteria.formula_enabled.then_some(criteria.o_max),
            p_min: criteria.formula_enabled.then_some(criteria.p_min),
            p_max: criteria.formula_enabled.then_some(criteria.p_max),
            s_min: criteria.formula_enabled.then_some(criteria.s_min),
            s_max: criteria.formula_enabled.then_some(criteria.s_max),
            f_state: criteria.formula_enabled.then_some(criteria.f_state.into()),
            cl_state: criteria.formula_enabled.then_some(criteria.cl_state.into()),
            br_state: criteria.formula_enabled.then_some(criteria.br_state.into()),
            i_state: criteria.formula_enabled.then_some(criteria.i_state.into()),
            limit: Some(limit),
            include_counts: Some(include_counts),
        }
    }
}

fn normalize_statement(value: Option<String>) -> Option<String> {
    let value = value?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(
        trimmed
            .strip_prefix(WIKIDATA_STATEMENT_BASE)
            .unwrap_or(trimmed)
            .to_string(),
    )
}

/// Dataset cardinality counters returned in search responses.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SearchStats {
    /// Distinct compounds in the result set.
    #[serde(rename = "n_compounds")]
    pub compounds: usize,
    /// Distinct taxa in the result set.
    #[serde(rename = "n_taxa")]
    pub taxa: usize,
    /// Distinct references in the result set.
    #[serde(rename = "n_references")]
    pub references: usize,
    /// Total row count including duplicate occurrence statements.
    #[serde(rename = "n_entries")]
    pub entries: usize,
    /// Unique `(compound, taxon, reference)` entry count.
    #[serde(rename = "n_entries_unique")]
    pub unique_entries: usize,
    /// Distinct 2D connectivity skeletons (`InChIKey` block 1); `0` when not known (e.g. server-aggregated `COUNT` responses).
    #[serde(rename = "n_skeletons")]
    pub skeletons: usize,
}

impl From<DatasetStats> for SearchStats {
    fn from(value: DatasetStats) -> Self {
        Self {
            compounds: value.n_compounds,
            taxa: value.n_taxa,
            references: value.n_references,
            entries: value.n_entries,
            unique_entries: value.n_entries_unique,
            skeletons: value.n_skeletons,
        }
    }
}

/// The body of a `POST /v1/search` answer.
#[derive(Debug, Deserialize)]
pub struct SearchResponse {
    /// The QID the taxon name resolved to.
    pub resolved_taxon_qid: Option<String>,
    /// A message from the server about the search, if it had one.
    pub warning: Option<String>,
    /// The query the server actually ran.
    pub query: String,
    /// The rows it returned.
    pub rows: Vec<RowDto>,
    /// How many rows the whole result set has.
    ///
    /// Used only to decide whether the rows that arrived are the whole set: a
    /// partial page is declined, because the columnar store takes its counts from
    /// the rows it holds and a page would understate the total. The API's own
    /// `stats` block is not read -- the set computes the same five numbers, and
    /// exactly, from the rows themselves.
    pub total_matches: usize,
}

/// Where an export can be downloaded from.
#[derive(Debug, Clone, Deserialize)]
pub struct ExportUrlResponse {
    /// The uncompressed CSV.
    pub csv_url: String,
    /// The uncompressed JSON.
    pub json_url: String,
    /// The uncompressed RDF.
    pub rdf_url: String,
    /// The gzipped CSV, if the server made one.
    #[serde(default)]
    pub csv_gz_url: Option<String>,
    /// The gzipped JSON, if the server made one.
    #[serde(default)]
    pub json_gz_url: Option<String>,
    /// The gzipped RDF, if the server made one.
    #[serde(default)]
    pub rdf_gz_url: Option<String>,
}

/// One row of a search answer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RowDto {
    /// The compound's QID.
    pub compound_qid: String,
    /// The compound's name.
    pub name: String,
    /// The compound's `InChIKey`, if it has one.
    pub inchikey: Option<String>,
    /// The compound's SMILES, if it has one.
    pub smiles: Option<String>,
    /// Whether `smiles` is the isomeric SMILES (`P2017`) and not the
    /// canonical one (`P233`).
    #[serde(default)]
    pub smiles_isomeric: bool,
    /// The compound's exact mass.
    pub mass: Option<f64>,
    /// The compound's molecular formula.
    pub formula: Option<String>,
    /// The reporting taxon's QID.
    pub taxon_qid: String,
    /// The reporting taxon's name.
    pub taxon_name: String,
    /// The reference's QID.
    pub reference_qid: String,
    /// The reference's title.
    pub ref_title: Option<String>,
    /// The reference's DOI.
    pub ref_doi: Option<String>,
    /// The reference's publication year.
    pub pub_year: Option<i16>,
    /// The Wikidata statement the entry came from.
    pub statement: Option<String>,
}

impl From<CompoundEntry> for RowDto {
    fn from(value: CompoundEntry) -> Self {
        Self {
            compound_qid: value.compound_qid.to_string(),
            name: value.name.to_string(),
            inchikey: value.inchikey.map(|v| v.to_string()),
            smiles: value.smiles.map(|v| v.to_string()),
            smiles_isomeric: value.smiles_isomeric,
            mass: value.mass,
            formula: value.formula.map(|v| v.to_string()),
            taxon_qid: value.taxon_qid.to_string(),
            taxon_name: value.taxon_name.to_string(),
            reference_qid: value.reference_qid.to_string(),
            ref_title: value.ref_title.map(|v| v.to_string()),
            ref_doi: value.ref_doi.map(|v| v.to_string()),
            pub_year: value.pub_year,
            statement: value.statement.map(|v| v.to_string()),
        }
    }
}

impl From<RowDto> for CompoundEntry {
    fn from(value: RowDto) -> Self {
        Self {
            compound_qid: Arc::<str>::from(value.compound_qid),
            name: Arc::<str>::from(value.name),
            inchikey: value.inchikey.map(Arc::<str>::from),
            smiles: value.smiles.map(Arc::<str>::from),
            smiles_isomeric: value.smiles_isomeric,
            mass: value.mass,
            formula: value.formula.map(Arc::<str>::from),
            taxon_qid: Arc::<str>::from(value.taxon_qid),
            taxon_name: Arc::<str>::from(value.taxon_name),
            reference_qid: Arc::<str>::from(value.reference_qid),
            reference_node: Arc::from(""),
            ref_title: value.ref_title.map(Arc::<str>::from),
            ref_doi: value.ref_doi.map(Arc::<str>::from),
            pub_year: value.pub_year,
            statement: normalize_statement(value.statement).map(Arc::<str>::from),
        }
    }
}

#[cfg(test)]
#[path = "dto/tests.rs"]
mod tests;
