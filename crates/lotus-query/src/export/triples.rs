// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! RDF Turtle preamble and provenance triple serialization.

use std::fmt::Write as _;

use lotus_model::{ColumnarResultSet, WIKIDATA_REFERENCE_BASE, WIKIDATA_STATEMENT_BASE};

use super::tabular::{write_finite_mass, write_quoted_literal};

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

pub(super) const TURTLE_PREAMBLE: &str = concat!(
    "@prefix wd: <http://www.wikidata.org/entity/> .\n",
    "@prefix wdt: <http://www.wikidata.org/prop/direct/> .\n",
    "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n",
    "@prefix prov: <http://www.w3.org/ns/prov#> .\n",
    "@prefix p: <http://www.wikidata.org/prop/> .\n",
    "@prefix ps: <http://www.wikidata.org/prop/statement/> .\n",
    "@prefix pr: <http://www.wikidata.org/prop/reference/> .\n",
    "@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n",
    "@prefix lotus: <https://lotus-initiative.github.io/lotus-explore-rs/ns#> .\n\n",
);

/// Whether a SMILES uses a feature only an isomeric SMILES (`P2017`) may
/// carry: stereo marks (`@`, `/`, `\\`) or an isotope label (`[13C]`, `[2H]`).
/// A canonical SMILES (`P233`) has neither.
fn is_isomeric_smiles(smiles: &str) -> bool {
    smiles.contains(['@', '/', '\\'])
        || smiles
            .split('[')
            .skip(1)
            .any(|atom| atom.starts_with(|ch: char| ch.is_ascii_digit()))
}

/// Writes `formula` in the form Wikidata stores in `P274`: atom/group counts
/// as subscripts, leaving multipliers (`·5H2O`) and trailing charges (`Fe2+`,
/// `SO42-`, `C5H6N+`) unsubscripted.
fn write_wikidata_formula(formula: &str, out: &mut String) {
    out.clear();
    out.reserve(formula.len() * 2);
    // Count trailing ASCII charge digits immediately before a final `+`/`-`/`−`.
    let trailing_charge_start =
        formula
            .strip_suffix(['+', '-', '−'])
            .map_or(formula.len(), |stem| {
                let trimmed = stem.trim_end_matches(|ch: char| ch.is_ascii_digit());
                if trimmed.len() == stem.len() {
                    formula.len()
                } else {
                    // Keep a single digit on a single-atom/group tail only when preceded by another digit
                    // (e.g. `SO42-` -> subscript `4`, leave `2-`) or a charge marker; for `Fe2+` leave `2+`.
                    let digit_run = stem.len() - trimmed.len();
                    if digit_run >= 2 {
                        stem.len() - 1
                    } else {
                        trimmed.len()
                    }
                }
            });
    let mut counting = false;
    let mut in_charge = false;
    for (idx, ch) in formula.char_indices() {
        if matches!(ch, '^' | '+' | '-' | '−' | '⁺' | '⁻') || idx >= trailing_charge_start {
            in_charge = true;
            counting = false;
            out.push(ch);
            continue;
        }
        if matches!(ch, '.' | '·' | '•' | '⋅' | '*') {
            in_charge = false;
            counting = false;
            out.push(ch);
            continue;
        }
        if in_charge {
            out.push(ch);
            continue;
        }
        match ch.to_digit(10) {
            Some(digit) if counting => {
                out.push(char::from_u32(u32::from('₀') + digit).unwrap_or(ch));
            }
            _ => {
                counting = ch.is_ascii_alphabetic() || matches!(ch, ')' | ']');
                out.push(ch);
            }
        }
    }
}

#[cfg(test)]
fn wikidata_formula(formula: &str) -> String {
    let mut out = String::new();
    write_wikidata_formula(formula, &mut out);
    out
}

fn wd_curie(qid: u32, buf: &mut [u8; 19]) -> &str {
    let Some((prefix, rest)) = buf.split_at_mut_checked(3) else {
        return "";
    };
    prefix.copy_from_slice(b"wd:");
    let Ok(qid_buf) = <&mut [u8; 16]>::try_from(rest) else {
        return "";
    };
    let len = lotus_model::write_qid(qid, qid_buf);
    std::str::from_utf8(buf.get(..3 + len).unwrap_or_default()).unwrap_or("")
}

fn write_triple(out: &mut String, subj: &str, pred: &str, obj: &str) {
    let _ = writeln!(out, "{subj} {pred} {obj} .");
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

fn write_iri_into(out: &mut String, base: &str, raw: &str) {
    out.clear();
    let prefix = if raw.starts_with("http://") || raw.starts_with("https://") {
        ""
    } else {
        base
    };
    out.push('<');
    out.push_str(prefix);
    let mut plain_start = 0usize;
    for (idx, ch) in raw.char_indices() {
        if ch <= '\u{20}' || matches!(ch, '<' | '>' | '"' | '{' | '}' | '|' | '^' | '`' | '\\') {
            if let Some(plain) = raw.get(plain_start..idx) {
                out.push_str(plain);
            }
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
            plain_start = idx + ch.len_utf8();
        }
    }
    if let Some(tail) = raw.get(plain_start..) {
        out.push_str(tail);
    }
    out.push('>');
}

pub(super) fn write_turtle_row(
    out: &mut String,
    set: &ColumnarResultSet,
    row: usize,
    stmt_iri: &mut String,
    ref_node_iri: &mut String,
    scratch: &mut String,
) {
    let Some(compound_id) = set.compound_qid(row) else {
        return;
    };
    let mut subj_buf = [0u8; 19];
    let subj = wd_curie(compound_id, &mut subj_buf);

    write_literal_triple(out, subj, "wdt:P235", set.inchikey(row));
    if let Some(smiles) = set.smiles(row) {
        let pred = if is_isomeric_smiles(smiles) {
            "wdt:P2017"
        } else {
            "wdt:P233"
        };
        write_literal_triple(out, subj, pred, Some(smiles));
    }
    if let Some(mass) = set.mass(row).filter(|m| m.is_finite()) {
        let _ = write!(out, "{subj} wdt:P2067 \"");
        write_finite_mass(out, mass);
        out.push_str("\"^^xsd:decimal .\n");
    }
    if let Some(formula) = set.formula(row) {
        write_wikidata_formula(formula, scratch);
        write_literal_triple(out, subj, "wdt:P274", Some(scratch.as_str()));
    }
    write_literal_triple(out, subj, "rdfs:label", set.compound_label(row));

    scratch.clear();
    let has_stmt = if set.write_statement(row, scratch) {
        let trimmed = scratch.trim();
        if trimmed.is_empty() {
            false
        } else {
            write_iri_into(stmt_iri, WIKIDATA_STATEMENT_BASE, trimmed);
            true
        }
    } else {
        false
    };

    if let Some(taxon_id) = set.taxon_qid(row) {
        let mut taxon_buf = [0u8; 19];
        let taxon_curie = wd_curie(taxon_id, &mut taxon_buf);
        if has_stmt {
            write_triple(out, subj, "p:P703", stmt_iri);
            write_triple(out, stmt_iri, "ps:P703", taxon_curie);
        } else {
            write_triple(out, subj, "wdt:P703", taxon_curie);
        }
        write_literal_triple(out, taxon_curie, "wdt:P225", set.taxon_label(row));
    }

    let has_ref_node = set
        .reference_node(row)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some_and(|hash| {
            write_iri_into(ref_node_iri, WIKIDATA_REFERENCE_BASE, hash);
            true
        });

    let mut pub_buf = [0u8; 19];
    let pub_curie = set
        .reference_qid(row)
        .map(|ref_id| wd_curie(ref_id, &mut pub_buf));

    if has_stmt
        && let Some(derived) = if has_ref_node {
            Some(ref_node_iri.as_str())
        } else {
            pub_curie
        }
    {
        write_triple(out, stmt_iri, "prov:wasDerivedFrom", derived);
    }
    if has_ref_node && let Some(pub_uri) = pub_curie {
        write_triple(out, ref_node_iri, "pr:P248", pub_uri);
    }
    if let Some(pub_uri) = pub_curie {
        write_literal_triple(out, pub_uri, "wdt:P1476", set.reference_title(row));
        write_literal_triple(out, pub_uri, "wdt:P356", set.reference_doi(row));
        // Wikidata's `P577` is a full `xsd:dateTime`; the year is all the
        // search keeps, so it is stated as a year, under this project's own
        // predicate, rather than as a `P577` value Wikidata does not hold.
        if let Some(year) = set.pub_year(row) {
            if year < 0 {
                let _ = writeln!(
                    out,
                    "{pub_uri} lotus:publicationYear \"-{:04}\"^^xsd:gYear .",
                    year.unsigned_abs()
                );
            } else {
                let _ = writeln!(
                    out,
                    "{pub_uri} lotus:publicationYear \"{year:04}\"^^xsd:gYear ."
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "triples/tests.rs"]
mod tests;
