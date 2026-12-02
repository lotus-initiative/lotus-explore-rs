// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Pure model helpers for results-toolbar download actions.

use crate::i18n::TextKey;
use lotus_model::SearchCriteria;
use lotus_query::ExportFormat;

const QLEVER_UI: &str = "https://qlever.dev/wikidata";
const WDQS_UI: &str = "https://query-next.wikidata.org";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum SparqlEndpointUI {
    /// `QLever` SPARQL endpoint (default)
    #[default]
    Qlever,
    /// Wikidata Query Service endpoint (fallback)
    Wdqs,
}

impl From<lotus_model::SparqlEndpoint> for SparqlEndpointUI {
    fn from(value: lotus_model::SparqlEndpoint) -> Self {
        match value {
            lotus_model::SparqlEndpoint::Qlever => Self::Qlever,
            lotus_model::SparqlEndpoint::Wdqs => Self::Wdqs,
        }
    }
}

impl std::fmt::Display for SparqlEndpointUI {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Qlever => write!(f, "QLever SPARQL"),
            Self::Wdqs => write!(f, "Wikidata Query Service"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DownloadQuerySpec {
    pub(super) format: ExportFormat,
    pub(super) status_key: TextKey,
    pub(super) title_key: TextKey,
    pub(super) label_key: TextKey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DownloadMetadataSpec {
    pub(super) title_key: TextKey,
    pub(super) label_key: TextKey,
}

pub(super) const DOWNLOAD_QUERY_CSV_SPEC: DownloadQuerySpec = DownloadQuerySpec {
    format: ExportFormat::Csv,
    status_key: TextKey::StartingCsvDownload,
    title_key: TextKey::DownloadCsvTitle,
    label_key: TextKey::DownloadCsvLabel,
};

pub(super) const DOWNLOAD_QUERY_JSON_SPEC: DownloadQuerySpec = DownloadQuerySpec {
    format: ExportFormat::Json,
    status_key: TextKey::PreparingJsonDownload,
    title_key: TextKey::DownloadJsonTitle,
    label_key: TextKey::DownloadJsonLabel,
};

pub(super) const DOWNLOAD_QUERY_RDF_SPEC: DownloadQuerySpec = DownloadQuerySpec {
    format: ExportFormat::Rdf,
    status_key: TextKey::PreparingRdfDownload,
    title_key: TextKey::DownloadRdfTitle,
    label_key: TextKey::DownloadRdfLabel,
};

pub(super) const DOWNLOAD_METADATA_SPEC: DownloadMetadataSpec = DownloadMetadataSpec {
    title_key: TextKey::DownloadMetadataTitle,
    label_key: TextKey::DownloadMetadataLabel,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DownloadToolbarModel {
    pub(super) export_available: bool,
    pub(super) csv_filename: String,
    pub(super) json_filename: String,
    pub(super) rdf_filename: String,
    pub(super) metadata_filename: String,
    pub(super) sparql_endpoint_ui: SparqlEndpointUI,
    pub(super) ui_url: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct DownloadToolbarInputs<'a> {
    pub(super) criteria: &'a SearchCriteria,
    pub(super) sparql_query: Option<&'a str>,
    pub(super) metadata_json: Option<&'a str>,
    pub(super) query_hash: Option<&'a str>,
    pub(super) result_hash: Option<&'a str>,
    pub(super) year: u16,
    pub(super) now: &'a str,
    pub(super) endpoint: SparqlEndpointUI,
}

#[must_use]
pub(super) fn build_download_toolbar_model(
    inputs: &DownloadToolbarInputs<'_>,
) -> DownloadToolbarModel {
    DownloadToolbarModel {
        export_available: inputs.sparql_query.is_some() || inputs.metadata_json.is_some(),
        csv_filename: lotus_explore_core::export::filename::generate_filename(
            inputs.criteria,
            ExportFormat::Csv.extension(),
            inputs.year,
            inputs.now,
        ),
        json_filename: lotus_explore_core::export::filename::generate_filename(
            inputs.criteria,
            ExportFormat::Json.extension(),
            inputs.year,
            inputs.now,
        ),
        rdf_filename: lotus_explore_core::export::filename::generate_filename(
            inputs.criteria,
            ExportFormat::Rdf.extension(),
            inputs.year,
            inputs.now,
        ),
        metadata_filename: build_metadata_filename(
            inputs.criteria,
            inputs.query_hash,
            inputs.result_hash,
            inputs.year,
            inputs.now,
        ),
        sparql_endpoint_ui: inputs.endpoint,
        ui_url: inputs
            .sparql_query
            .map(|query| build_sparql_ui_url(query, inputs.endpoint)),
    }
}

#[must_use]
fn build_metadata_filename(
    criteria: &SearchCriteria,
    query_hash: Option<&str>,
    result_hash: Option<&str>,
    year: u16,
    now: &str,
) -> String {
    match (query_hash, result_hash) {
        (Some(query_hash), Some(result_hash)) => {
            format!("{query_hash}_{result_hash}_metadata.json")
        }
        _ => lotus_explore_core::export::filename::generate_filename(
            criteria,
            "metadata.json",
            year,
            now,
        ),
    }
}

#[must_use]
fn build_sparql_ui_url(query: &str, endpoint: SparqlEndpointUI) -> String {
    let encoded = lotus_model::percent_encode(query);
    match endpoint {
        SparqlEndpointUI::Qlever => format!("{QLEVER_UI}?query={encoded}"),
        SparqlEndpointUI::Wdqs => format!("{WDQS_UI}/#{encoded}"),
    }
}

#[cfg(test)]
#[path = "download_model/tests.rs"]
mod tests;
