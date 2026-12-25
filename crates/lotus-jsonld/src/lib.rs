// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![doc = include_str!("../README.md")]

mod compound;
mod dataset;
pub mod edam;
mod profile;
mod software;
mod taxon;

pub use compound::compound_jsonld;
pub use dataset::{ResultSet, data_catalog_jsonld, dataset_jsonld, result_set_jsonld};
pub use profile::{Profile, Severity, ValidationIssue, check};
pub use software::{Paper, Software, citation_cff, codemeta, software_jsonld};
pub use taxon::taxon_jsonld;

/// The base `schema.org` `@context` URI.
const CONTEXT: &str = "https://schema.org/";

/// The JSON-LD `@context` shared across exported documents, binding `dct` so
/// strict JSON-LD 1.1 processors can expand `dct:conformsTo`.
#[must_use]
pub fn jsonld_context() -> serde_json::Value {
    serde_json::json!([
        CONTEXT,
        {
            "dct": "http://purl.org/dc/terms/",
        },
    ])
}

/// Stamps `@context` and `dct:conformsTo` onto a node.
///
/// The `dct:conformsTo` value is the profile's own `@id`, so validators check
/// the exact profile version.
pub(crate) fn stamp(mut node: serde_json::Value, profile: Profile) -> serde_json::Value {
    // A no-op for a document that is not an object, rather than a panic:
    // indexing a `Value` panics on a non-object, and this is called on
    // whatever a caller built.
    if let Some(object) = node.as_object_mut() {
        object.insert("@context".into(), jsonld_context());
        object.insert("dct:conformsTo".into(), profile.id().into());
    }
    node
}

/// The Wikidata entity URI for a QID.
#[must_use]
pub(crate) fn wikidata_uri(qid: &str) -> String {
    format!("{}{qid}", lotus_model::WIKIDATA_ENTITY_BASE)
}

/// The `PubChem` compound URL for an `InChIKey`, as a `sameAs` target.
#[must_use]
pub(crate) fn pubchem_uri(inchikey: &str) -> String {
    format!("https://pubchem.ncbi.nlm.nih.gov/compound/{inchikey}")
}

/// The `doi.org` URL for a DOI (stripping any resolver prefix or whitespace),
/// or `None` when nothing remains after stripping.
///
/// Control characters, spaces, and characters disallowed in IRIs by RFC 3987
/// (such as `<` and `>` in SICI DOIs) are percent-encoded.
#[must_use]
pub(crate) fn doi_uri(doi: &str) -> Option<String> {
    const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";
    let bare = lotus_model::strip_doi_prefix(doi.trim());
    if bare.is_empty() {
        return None;
    }
    let mut out = String::with_capacity("https://doi.org/".len() + bare.len());
    out.push_str("https://doi.org/");
    for ch in bare.chars() {
        if ch <= '\u{20}' || matches!(ch, '<' | '>' | '"' | '{' | '}' | '|' | '^' | '`' | '\\') {
            if let Ok(byte) = u8::try_from(u32::from(ch))
                && let (Some(&hi), Some(&lo)) = (
                    HEX_UPPER.get(usize::from(byte >> 4)),
                    HEX_UPPER.get(usize::from(byte & 0x0f)),
                )
            {
                out.push('%');
                out.push(char::from(hi));
                out.push(char::from(lo));
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

/// A `PropertyValue` pairing a value with the scheme that identifies it.
///
/// Wikidata's `P235` and friends have no schema.org equivalent, so the
/// identifier goes in `identifier` with its own vocabulary, which is what the
/// Bioschemas `MolecularEntity` profile asks for.
#[must_use]
pub(crate) fn property_value(
    property: &str,
    value: &str,
    value_type: &str,
    scheme: &str,
) -> serde_json::Value {
    serde_json::json!({
        "@type": "PropertyValue",
        "propertyID": property,
        "value": value,
        "valueType": value_type,
        "identifier": scheme,
    })
}

/// The `Dataset` every result belongs to, given a result set's identity.
#[must_use]
pub fn result_dataset_url(name_slug: &str, query_hash: &str) -> String {
    format!("https://lotus-initiative.github.io/lotus-explore-rs/#dataset/{name_slug}/{query_hash}")
}

/// The canonical DOI (without resolver prefix) of the foundational LOTUS article.
pub const LOTUS_PAPER_DOI: &str = "10.7554/eLife.70780";

/// The canonical `doi.org` URL of the foundational LOTUS article.
pub const LOTUS_PAPER_URL: &str = "https://doi.org/10.7554/eLife.70780";

/// The canonical title of the foundational LOTUS article.
pub const LOTUS_PAPER_TITLE: &str =
    "The LOTUS initiative for open knowledge management in natural products research";

/// Wikidata item QID for the LOTUS knowledge base / consortium.
pub const LOTUS_WIKIDATA_QID: &str = "Q104225190";

/// Wikidata entity URL for the LOTUS knowledge base / consortium.
pub const LOTUS_WIKIDATA_URL: &str = "https://www.wikidata.org/wiki/Q104225190";

/// Creative Commons Zero 1.0 Universal license URL (for Wikidata / LOTUS data).
pub const CC0_LICENSE_URL: &str = "https://creativecommons.org/publicdomain/zero/1.0/";

/// The project itself, for a page that describes the software.
pub const SOFTWARE: crate::software::Software = crate::software::Software {
    name: "LOTUS Explorer",
    description: "A linked open data explorer for the LOTUS compound-taxon-reference \
                  knowledge graph in Wikidata, queried over SPARQL.",
    url: "https://lotus-initiative.github.io/lotus-explore-rs",
    repository: env!("CARGO_PKG_REPOSITORY"),
    issue_tracker: concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"),
    // None: the software has no DOI of its own; `LOTUS_PAPER_DOI` is the article.
    doi: None,
    version: env!("CARGO_PKG_VERSION"),
    license: "AGPL-3.0-only",
    license_url: "https://www.gnu.org/licenses/agpl-3.0.html",
    language: "Rust",
    language_url: "https://www.rust-lang.org",
    requires_rust: concat!(">= ", env!("CARGO_PKG_RUST_VERSION")),
    // The first commit in this repository; there is no release tag to date from yet.
    date_published: "2026-09-22",
    application_category: "scientific data analysis",
    application_subcategory: "SPARQL client",
    features: &[
        "SPARQL search over the LOTUS projection in Wikidata",
        "substructure and similarity structure search",
        "taxon, mass, year and molecular formula filters",
        "Bioschemas-compliant JSON-LD export",
        "QuickStatements curation for compounds Wikidata is missing",
    ],
    keywords: &[
        "natural products",
        "linked open data",
        "SPARQL",
        "bioinformatics",
        "chemical compound",
        "taxonomy",
        "chemotaxonomy",
        "curation",
        "rust",
    ],
    paper: Some(crate::software::Paper {
        title: LOTUS_PAPER_TITLE,
        doi: LOTUS_PAPER_DOI,
        year: 2022,
    }),
};

#[cfg(test)]
mod uri_tests;

#[cfg(test)]
mod profile_bounds_tests;
