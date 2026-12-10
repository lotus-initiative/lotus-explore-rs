// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! RDF Turtle preamble and provenance triple serialization.

use std::fmt::Write as _;

use lotus_model::{ColumnarResultSet, WIKIDATA_REFERENCE_BASE, WIKIDATA_STATEMENT_BASE};

use super::tabular::{format_mass, write_quoted_literal};

pub(super) const TURTLE_PREAMBLE: &str = concat!(
    "@prefix wd: <http://www.wikidata.org/entity/> .\n",
    "@prefix wdt: <http://www.wikidata.org/prop/direct/> .\n",
    "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n",
    "@prefix prov: <http://www.w3.org/ns/prov#> .\n",
    "@prefix p: <http://www.wikidata.org/prop/> .\n",
    "@prefix ps: <http://www.wikidata.org/prop/statement/> .\n",
    "@prefix pr: <http://www.wikidata.org/prop/reference/> .\n",
    "@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n\n",
);

fn write_triple(out: &mut String, subj: &str, pred: &str, obj: &str) {
    if !subj.is_empty() && !obj.is_empty() {
        let _ = writeln!(out, "{subj} {pred} {obj} .");
    }
}

fn write_literal_triple(out: &mut String, subj: &str, pred: &str, value: Option<&str>) {
    let Some(trimmed) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    if subj.is_empty() {
        return;
    }
    let _ = write!(out, "{subj} {pred} ");
    write_quoted_literal(out, trimmed);
    out.push_str(" .\n");
}

fn format_iri(base: &str, raw: &str) -> String {
    let prefix = if raw.starts_with("http://") || raw.starts_with("https://") {
        ""
    } else {
        base
    };
    let mut iri = String::with_capacity(prefix.len() + raw.len() + 2);
    iri.push('<');
    iri.push_str(prefix);
    for ch in raw.chars() {
        if ch <= '\u{20}' || matches!(ch, '<' | '>' | '"' | '{' | '}' | '|' | '^' | '`' | '\\') {
            let _ = write!(iri, "%{:02X}", u32::from(ch));
        } else {
            iri.push(ch);
        }
    }
    iri.push('>');
    iri
}

fn trimmed_non_empty(value: Option<String>) -> Option<String> {
    value.and_then(|s| {
        let t = s.trim();
        (!t.is_empty()).then(|| t.to_owned())
    })
}

pub(super) fn write_turtle_row(out: &mut String, set: &ColumnarResultSet, row: usize) {
    let Some(compound) = trimmed_non_empty(set.compound_qid_text(row)) else {
        return;
    };
    let subj = format!("wd:{compound}");
    write_literal_triple(out, &subj, "wdt:P235", set.inchikey(row));
    if let Some(smiles) = set.smiles(row) {
        let pred = if smiles.contains(['@', '/', '\\']) {
            "wdt:P2017"
        } else {
            "wdt:P233"
        };
        write_literal_triple(out, &subj, pred, Some(smiles));
    }
    let mass_str = format_mass(set.mass(row));
    if !mass_str.is_empty() {
        let typed = format!("\"{mass_str}\"^^xsd:decimal");
        write_triple(out, &subj, "wdt:P2067", &typed);
    }
    write_literal_triple(out, &subj, "wdt:P274", set.formula(row));
    write_literal_triple(out, &subj, "rdfs:label", set.compound_label(row));

    let taxon = trimmed_non_empty(set.taxon_qid_text(row));
    let stmt_uri =
        trimmed_non_empty(set.statement_text(row)).map(|s| format_iri(WIKIDATA_STATEMENT_BASE, &s));

    if let Some(taxon_qid) = &taxon {
        let taxon_curie = format!("wd:{taxon_qid}");
        if let Some(stmt) = &stmt_uri {
            write_triple(out, &subj, "p:P703", stmt);
            write_triple(out, stmt, "ps:P703", &taxon_curie);
        } else {
            write_triple(out, &subj, "wdt:P703", &taxon_curie);
        }
        write_literal_triple(out, &taxon_curie, "wdt:P225", set.taxon_label(row));
    }

    let ref_node = trimmed_non_empty(set.reference_node_text(row))
        .map(|hash| format_iri(WIKIDATA_REFERENCE_BASE, &hash));
    let pub_curie = trimmed_non_empty(set.reference_qid_text(row)).map(|q| format!("wd:{q}"));

    if let Some(stmt) = &stmt_uri
        && let Some(derived) = ref_node.as_deref().or(pub_curie.as_deref())
    {
        write_triple(out, stmt, "prov:wasDerivedFrom", derived);
    }
    if let (Some(node), Some(pub_uri)) = (&ref_node, &pub_curie) {
        write_triple(out, node, "pr:P248", pub_uri);
    }
    if let Some(pub_uri) = &pub_curie {
        write_literal_triple(out, pub_uri, "wdt:P1476", set.reference_title(row));
        write_literal_triple(out, pub_uri, "wdt:P356", set.reference_doi(row));
        if let Some(year) = set.pub_year(row) {
            let year_lit = if year < 0 {
                format!("\"-{:04}\"^^xsd:gYear", year.unsigned_abs())
            } else {
                format!("\"{year:04}\"^^xsd:gYear")
            };
            write_triple(out, pub_uri, "wdt:P577", &year_lit);
        }
    }
}
