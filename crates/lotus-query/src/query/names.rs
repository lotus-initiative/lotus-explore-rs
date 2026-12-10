// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Multi-language compound label and alias SPARQL lookup queries.

use std::fmt::Write as _;

use super::probes::LOOKUP_COMPOUND_PROPS;
use super::shared::{CORE_PREFIXES, SKOS_PREFIXES, escape_sparql_string};

const NAME_LANGUAGES: [&str; 16] = [
    "mul", "en", "de", "fr", "es", "nl", "it", "pt", "sv", "pl", "ru", "tr", "ja", "zh", "la", "cs",
];

fn uppercase_first_alpha(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut capitalized = false;
    for ch in text.chars() {
        if !capitalized && ch.is_alphabetic() {
            out.extend(ch.to_uppercase());
            capitalized = true;
        } else {
            out.push(ch);
        }
    }
    out
}

fn title_case_alpha_runs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start_of_word = true;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            if start_of_word {
                out.extend(ch.to_uppercase());
                start_of_word = false;
            } else {
                out.push(ch);
            }
        } else {
            out.push(ch);
            start_of_word = true;
        }
    }
    out
}

fn compound_name_values(name: &str) -> String {
    let mut variants: Vec<String> = Vec::with_capacity(5);
    let mut add = |candidate: String| {
        if !variants.contains(&candidate) {
            variants.push(candidate);
        }
    };
    add(name.to_owned());
    let lower = name.to_lowercase();
    add(lower.clone());
    add(uppercase_first_alpha(&lower));
    add(title_case_alpha_runs(&lower));
    if let Some((prefix, stem)) = lower.rsplit_once('-') {
        add(format!("{prefix}-{}", uppercase_first_alpha(stem)));
    }

    let mut out = String::from("VALUES ?name {");
    for variant in &variants {
        let escaped = escape_sparql_string(variant);
        for lang in NAME_LANGUAGES {
            let _ = write!(out, " \"{escaped}\"@{lang}");
        }
    }
    out.push_str(" }");
    out
}

fn compound_by_name_predicate(prefixes: &str, predicate: &str, tag: &str, name: &str) -> String {
    let values = compound_name_values(name);
    format!(
        concat!(
            "{prefixes}\n",
            "SELECT DISTINCT (xsd:integer(STRAFTER(STR(?compound), \"Q\")) AS ?compound_qid) ",
            "?compound_label ?canonical_smiles ?matched_by\n",
            "WHERE {{\n",
            "  {values}\n",
            "  ?compound {predicate} ?name .\n",
            "  ?compound wdt:P235 ?_inchikey .\n",
            "  FILTER(STRSTARTS(STR(?compound), \"http://www.wikidata.org/entity/Q\"))\n",
            "{props}\n",
            "  BIND(\"{tag}\" AS ?matched_by)\n",
            "}}",
        ),
        prefixes = prefixes,
        values = values,
        predicate = predicate,
        props = LOOKUP_COMPOUND_PROPS,
        tag = tag,
    )
}

/// Builds a compound lookup query matching `rdfs:label` across casing variants and 16 languages.
#[must_use]
pub fn compound_label_query(name: &str) -> String {
    compound_by_name_predicate(CORE_PREFIXES, "rdfs:label", "label", name)
}

/// Builds a compound lookup query matching `skos:altLabel` across casing variants and 16 languages.
#[must_use]
pub fn compound_alias_query(name: &str) -> String {
    compound_by_name_predicate(SKOS_PREFIXES, "skos:altLabel", "alias", name)
}
