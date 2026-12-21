// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The project itself, as a Bioschemas `SoftwareApplication`, plus the two
//! citation files that say the same thing in the formats registries read.

use std::fmt::Write as _;

use crate::{LOTUS_PAPER_DOI, LOTUS_WIKIDATA_URL, Profile, doi_uri, edam, property_value};
use serde_json::{Value, json};

/// What the software is called, and how to cite it.
///
/// The source for all three citation formats, so a version bump is one edit.
#[derive(Debug, Clone, Copy)]
pub struct Software {
    /// The project's name.
    pub name: &'static str,
    /// One sentence on what it is for.
    pub description: &'static str,
    /// Where the software is used.
    pub url: &'static str,
    /// Where the source is.
    pub repository: &'static str,
    /// Where defects are reported.
    pub issue_tracker: &'static str,
    /// The concept DOI, when the project has minted one.
    pub doi: Option<&'static str>,
    /// The released version.
    pub version: &'static str,
    /// The SPDX licence identifier, for the vocabularies that want one.
    ///
    /// Separate from `license_url` because the two answer different questions:
    /// one is the canonical machine-readable name, the other is where a reader
    /// reads the terms.
    pub license: &'static str,
    /// Where a reader reads the licence.
    pub license_url: &'static str,
    /// The language the project is written in.
    pub language: &'static str,
    /// The canonical project page for that language, for a `ComputerLanguage`
    /// node to point at.
    pub language_url: &'static str,
    /// The minimum toolchain this build needs.
    pub requires_rust: &'static str,
    /// When the project was first committed, for the `datePublished` a registry
    /// shows.
    ///
    /// The repository's own first commit, so it is checkable. There is no release
    /// tag yet, so this is when the work began rather than when a version shipped;
    /// when the first release is tagged, this becomes that tag's date.
    pub date_published: &'static str,
    /// What the project is, in schema.org's controlled vocabulary.
    pub application_category: &'static str,
    /// The narrower label under it.
    pub application_subcategory: &'static str,
    /// What the software can do, as a list a reader can check off.
    pub features: &'static [&'static str],
    /// Subject terms, for discovery.
    pub keywords: &'static [&'static str],
    /// The LOTUS paper this tool exists to serve, with its title.
    pub paper: Option<Paper>,
}

/// Authors of the LOTUS initiative eLife paper (`10.7554/eLife.70780`), matching
/// `public/docs/references.bib`.
const ELIFE_PAPER_AUTHORS: &[(&str, &str)] = &[
    ("Rutz", "Adriano"),
    ("Sorokina", "Maria"),
    ("Galgonek", "Jakub"),
    ("Mietchen", "Daniel"),
    ("Willighagen", "Egon"),
    ("Gaudry", "Arnaud"),
    ("Graham", "James G."),
    ("Stephan", "Ralf"),
    ("Page", "Roderic"),
    ("Vondrášek", "Jiří"),
    ("Steinbeck", "Christoph"),
    ("Pauli", "Guido F."),
    ("Wolfender", "Jean-Luc"),
    ("Bisson", "Jonathan"),
    ("Allard", "Pierre-Marie"),
];

/// The LOTUS paper, cited alongside the software.
#[derive(Debug, Clone, Copy)]
pub struct Paper {
    /// The paper's title.
    pub title: &'static str,
    /// The paper's DOI, without a resolver.
    pub doi: &'static str,
    /// The year it was published.
    pub year: u16,
}

/// Organization JSON-LD node for the LOTUS Initiative.
#[must_use]
fn author_organization() -> Value {
    json!({
        "@type": "Organization",
        "name": "LOTUS Initiative",
        "url": LOTUS_WIKIDATA_URL,
    })
}

fn computer_language(software: &Software) -> Value {
    json!({
        "@type": "ComputerLanguage",
        "name": software.language,
        "url": software.language_url,
    })
}

fn application_subcategories(software: &Software) -> Value {
    json!([
        software.application_subcategory,
        edam::TOPIC_CHEMINFORMATICS,
        edam::TOPIC_SMALL_MOLECULES,
        edam::TOPIC_METABOLOMICS,
        edam::TOPIC_TAXONOMY,
    ])
}

/// The `SoftwareApplication` + Bioschemas `ComputationalTool` document
/// representing LOTUS Explorer.
#[must_use]
pub fn software_jsonld(software: &Software) -> Value {
    let mut features: Vec<&str> = software.features.to_vec();
    features.extend([
        edam::OPERATION_DATABASE_SEARCH,
        edam::OPERATION_STRUCTURE_DATABASE_SEARCH,
        edam::OPERATION_TAXONOMIC_CLASSIFICATION,
        edam::OPERATION_DATA_RETRIEVAL,
    ]);
    let mut node = json!({
        "@type": "SoftwareApplication",
        "@id": format!("{}#software", software.url),
        "name": software.name,
        "description": software.description,
        "url": software.url,
        "license": software.license_url,
        "softwareVersion": software.version,
        "applicationCategory": software.application_category,
        "applicationSubCategory": application_subcategories(software),
        "author": author_organization(),
        "codeRepository": software.repository,
        "programmingLanguage": computer_language(software),
        "featureList": features,
        "input": [
            {
                "@type": "FormalParameter",
                "dct:conformsTo": "https://bioschemas.org/profiles/FormalParameter/1.0-RELEASE",
                "name": "chemical structure query",
                "additionalType": edam::DATA_SMALL_MOLECULE_STRUCTURE,
                "encodingFormat": [
                    edam::FORMAT_SMILES,
                    edam::FORMAT_INCHIKEY,
                    edam::FORMAT_MOLFILE,
                ],
            },
            {
                "@type": "FormalParameter",
                "dct:conformsTo": "https://bioschemas.org/profiles/FormalParameter/1.0-RELEASE",
                "name": "taxon filter",
                "additionalType": edam::DATA_TAXONOMIC_CLASSIFICATION,
            },
        ],
        "output": [
            {
                "@type": "FormalParameter",
                "dct:conformsTo": "https://bioschemas.org/profiles/FormalParameter/1.0-RELEASE",
                "name": "structure-organism-reference occurrences",
                "additionalType": [
                    edam::DATA_SMALL_MOLECULE_STRUCTURE,
                    edam::DATA_COMPOUND_ID,
                    edam::DATA_TAXONOMIC_CLASSIFICATION,
                    edam::DATA_CITATION,
                ],
                "encodingFormat": [
                    edam::FORMAT_CSV,
                    edam::FORMAT_TSV,
                    edam::FORMAT_JSON,
                    edam::FORMAT_JSON_LD,
                    edam::FORMAT_TURTLE,
                ],
            },
        ],
        "identifier": [property_value(
            "repository",
            software.repository,
            "uri",
            "https://identifiers.org/url",
        )],
        "sameAs": [software.repository],
    });
    if let Some(paper) = software.paper
        && let Some(object) = node.as_object_mut()
    {
        object.insert("citation".into(), lotus_paper(&paper));
    }
    crate::stamp(node, Profile::SoftwareApplication)
}

/// The LOTUS paper, as a `ScholarlyArticle` citation.
fn lotus_paper(paper: &Paper) -> Value {
    let bare_doi = lotus_model::strip_doi_prefix(paper.doi.trim());
    let mut node = json!({
        "@type": "ScholarlyArticle",
        "name": paper.title,
        "datePublished": paper.year.to_string(),
    });
    if let Some(object) = node.as_object_mut() {
        if let Some(url) = doi_uri(bare_doi) {
            object.insert("identifier".into(), json!(url));
            object.insert("url".into(), json!(url));
        }
        if bare_doi.eq_ignore_ascii_case(LOTUS_PAPER_DOI) {
            let authors: Vec<Value> = ELIFE_PAPER_AUTHORS
                .iter()
                .map(|(family, given)| {
                    json!({
                        "@type": "Person",
                        "givenName": given,
                        "familyName": family,
                        "name": format!("{given} {family}"),
                    })
                })
                .collect();
            object.insert("author".into(), Value::Array(authors));
        }
    }
    node
}

/// The `codemeta.json` a repository is indexed by: a document in the
/// `CodeMeta` vocabulary, version 2.0.
#[must_use]
pub fn codemeta(software: &Software) -> Value {
    let mut node = json!({
        "@context": "https://doi.org/10.5063/schema/codemeta-2.0",
        "@type": "SoftwareSourceCode",
        "name": software.name,
        "description": software.description,
        "author": author_organization(),
        "codeRepository": software.repository,
        "issueTracker": software.issue_tracker,
        "url": software.url,
        "license": software.license_url,
        "version": software.version,
        // A `ComputerLanguage` node rather than a bare string: a registry that
        // renders the language links it, and the plain form has nothing to link to.
        "programmingLanguage": computer_language(software),
        "keywords": software.keywords,
        "operatingSystem": "any",
        "applicationCategory": software.application_category,
        "applicationSubCategory": application_subcategories(software),
        "buildInstructions": "cargo build --release -p lotus-cli",
        // The toolchain is a real requirement -- the workspace pins 1.100.0 and uses
        // edition 2024 -- so it is stated rather than left to be discovered by a
        // failed build.
        "softwareRequirements": [{
            "@type": "SoftwareApplication",
            "name": "Rust",
            "version": software.requires_rust,
            "url": software.language_url,
        }],
        "featureList": software.features,
        "readme": format!("{}/blob/main/README.md", software.repository),
        "contIntegration": [format!("{}/actions", software.repository)],
        "developmentStatus": "https://www.repostatus.org/#active",
        "datePublished": software.date_published,
        // The pages that describe the software, so a registry can show a gallery
        // rather than one bare URL.
        "relatedLink": [
            software.url,
            software.issue_tracker,
            format!("{}/blob/main/CONTRIBUTING.md", software.repository),
        ],
    });
    if let Some(object) = node.as_object_mut() {
        if let Some(url) = software.doi.and_then(doi_uri) {
            object.insert("identifier".into(), json!(url));
        }
        // The paper is a separate work from the tool, so it goes in `citation` with
        // its own type rather than being folded into `identifier`.
        if let Some(paper) = software.paper {
            object.insert("citation".into(), json!([lotus_paper(&paper)]));
        }
    }
    node
}

/// A CITATION.cff body, which is what `cffconvert` and GitHub's citation widget
/// read.
///
/// Hand-built rather than templated: a CFF document is a fixed, small shape, and
/// a template engine would be more code than the output.
#[must_use]
pub fn citation_cff(software: &Software) -> String {
    let mut fields = vec![
        "cff-version: 1.2.0".to_string(),
        format!(
            "message: {}",
            yaml_scalar("If you use this software, please cite it as below.")
        ),
        "type: software".to_string(),
        format!("title: {}", yaml_scalar(software.name)),
        format!("abstract: {}", yaml_scalar(software.description)),
        format!("version: {}", yaml_scalar(software.version)),
        // The SPDX identifier, not the URL: `cffconvert --validate` and GitHub's
        // widget both read this as a licence *name*. The URL goes alongside it as
        // an identifier, where a machine can dereference it.
        format!("license: {}", yaml_scalar(software.license)),
        format!("repository-code: {}", yaml_scalar(software.repository)),
        format!("url: {}", yaml_scalar(software.url)),
    ];

    let bare_software_doi = software
        .doi
        .map(str::trim)
        .map(lotus_model::strip_doi_prefix)
        .filter(|d| !d.is_empty());

    if let Some(doi) = bare_software_doi {
        // The bare DOI, not the resolver URL. CFF's `doi` field is defined as
        // the identifier without a prefix, and a resolver URL in it is either
        // rejected by `cffconvert --validate` or silently turned into
        // `https://doi.org/https://doi.org/...` by a consumer that prepends one.
        fields.push(format!("doi: {}", yaml_scalar(doi)));
    }

    // The project's URL, and its DOI when it has one. An identifier of
    // `type: doi` takes the bare DOI, as the `doi` field does: the schema
    // rejects a resolver URL in either.
    let mut identifiers = format!(
        "identifiers:\n  - type: url\n    value: {}\n",
        yaml_scalar(software.url)
    );
    if let Some(doi) = bare_software_doi {
        let _ = writeln!(
            identifiers,
            "  - type: doi\n    value: {}",
            yaml_scalar(doi)
        );
    }
    fields.push(identifiers.trim_end().to_string());

    if !software.keywords.is_empty() {
        let mut list = String::from("keywords:\n");
        for keyword in software.keywords {
            list.push_str("  - ");
            push_yaml_scalar(keyword, &mut list);
            list.push('\n');
        }
        fields.push(list.trim_end().to_string());
    }

    fields.push(format!(
        "authors:\n  - name: \"The LOTUS consortium\"\n    website: \"{LOTUS_WIKIDATA_URL}\""
    ));

    if let Some(paper) = software.paper {
        let bare_paper_doi = lotus_model::strip_doi_prefix(paper.doi.trim());
        let mut reference = format!(
            "references:\n  - type: article\n    title: {}\n    year: {}",
            yaml_scalar(paper.title),
            paper.year,
        );
        if bare_paper_doi.eq_ignore_ascii_case(LOTUS_PAPER_DOI) {
            reference.push_str("\n    journal: eLife");
        }
        if !bare_paper_doi.is_empty() {
            reference.push_str("\n    doi: ");
            push_yaml_scalar(bare_paper_doi, &mut reference);
            if let Some(url) = doi_uri(bare_paper_doi) {
                reference.push_str("\n    url: ");
                push_yaml_scalar(&url, &mut reference);
            }
        }
        reference.push_str("\n    authors:");
        if bare_paper_doi.eq_ignore_ascii_case(LOTUS_PAPER_DOI) {
            for (family, given) in ELIFE_PAPER_AUTHORS {
                reference.push_str("\n      - family-names: ");
                push_yaml_scalar(family, &mut reference);
                reference.push_str("\n        given-names: ");
                push_yaml_scalar(given, &mut reference);
            }
        } else {
            reference.push_str("\n      - name: \"The LOTUS consortium\"");
        }
        fields.push(reference);
    }

    format!("{}\n", fields.join("\n"))
}

/// Quote a scalar only when YAML requires it, appending directly to `out`.
fn push_yaml_scalar(value: &str, out: &mut String) {
    let starts_with_indicator = value.starts_with([
        '"', '\'', '-', '?', '[', ']', '{', '}', '&', '*', '!', '|', '>', '%', '@', '`', ',',
    ]);
    let is_reserved_literal = [
        "true", "false", "null", "~", "yes", "no", "on", "off", "y", "n", ".inf", "+.inf", "-.inf",
        ".nan",
    ]
    .iter()
    .any(|lit| value.eq_ignore_ascii_case(lit));
    let is_radix_int = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_hexdigit()))
        || value
            .strip_prefix("0o")
            .or_else(|| value.strip_prefix("0O"))
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| matches!(b, b'0'..=b'7')));
    let needs_quotes = value.is_empty()
        || value.contains(':')
        || value.contains('#')
        || value
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
        || value.starts_with(char::is_whitespace)
        || value.ends_with(char::is_whitespace)
        || starts_with_indicator
        || is_reserved_literal
        || is_radix_int
        || value.parse::<f64>().is_ok();
    if needs_quotes {
        out.push('"');
        for ch in value.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') => {
                    let _ = write!(out, "\\u{:04x}", u32::from(c));
                }
                other => out.push(other),
            }
        }
        out.push('"');
    } else {
        out.push_str(value);
    }
}

fn yaml_scalar(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    push_yaml_scalar(value, &mut out);
    out
}

#[cfg(test)]
#[path = "software/tests.rs"]
mod tests;
