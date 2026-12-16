// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Row cell extraction and CSV/JSON field writers for exports.

use std::fmt::Write as _;

use lotus_model::ColumnarResultSet;

pub(super) fn write_finite_mass(out: &mut String, mass: f64) {
    if mass.fract() == 0.0 {
        let _ = write!(out, "{mass:.1}");
    } else {
        let _ = write!(out, "{mass}");
    }
}

#[cfg(test)]
pub(super) fn format_mass(value: Option<f64>) -> String {
    let mut out = String::new();
    if let Some(mass) = value.filter(|m| m.is_finite()) {
        write_finite_mass(&mut out, mass);
    }
    out
}

fn write_qid_into(out: &mut String, qid: u32) {
    let mut buf = [0u8; 16];
    let len = lotus_model::write_qid(qid, &mut buf);
    if let Ok(text) = std::str::from_utf8(buf.get(..len).unwrap_or_default()) {
        out.push_str(text);
    }
}

fn write_csv_cell(out: &mut String, cell: &str) {
    let bytes = cell.as_bytes();
    if !bytes
        .iter()
        .any(|&b| matches!(b, b',' | b'"' | b'\n' | b'\r'))
    {
        out.push_str(cell);
        return;
    }
    out.push('"');
    let mut plain_start = 0usize;
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'"' {
            if let Some(plain) = cell.get(plain_start..idx) {
                out.push_str(plain);
            }
            out.push_str("\"\"");
            plain_start = idx + 1;
        }
    }
    if let Some(tail) = cell.get(plain_start..) {
        out.push_str(tail);
    }
    out.push('"');
}

pub(super) fn write_csv_row(
    out: &mut String,
    set: &ColumnarResultSet,
    row: usize,
    scratch: &mut String,
) {
    if let Some(id) = set.compound_qid(row) {
        write_qid_into(out, id);
    }
    out.push(',');
    write_csv_cell(out, set.compound_label(row).unwrap_or_default());
    out.push(',');
    write_csv_cell(out, set.inchikey(row).unwrap_or_default());
    out.push(',');
    write_csv_cell(out, set.smiles(row).unwrap_or_default());
    out.push(',');
    if let Some(mass) = set.mass(row).filter(|m| m.is_finite()) {
        write_finite_mass(out, mass);
    }
    out.push(',');
    write_csv_cell(out, set.formula(row).unwrap_or_default());
    out.push(',');
    if let Some(id) = set.taxon_qid(row) {
        write_qid_into(out, id);
    }
    out.push(',');
    write_csv_cell(out, set.taxon_label(row).unwrap_or_default());
    out.push(',');
    if let Some(id) = set.reference_qid(row) {
        write_qid_into(out, id);
    }
    out.push(',');
    write_csv_cell(out, set.reference_title(row).unwrap_or_default());
    out.push(',');
    write_csv_cell(out, set.reference_doi(row).unwrap_or_default());
    out.push(',');
    if let Some(year) = set.pub_year(row) {
        let _ = write!(out, "{year}");
    }
    out.push(',');
    scratch.clear();
    if set.write_statement(row, scratch) {
        write_csv_cell(out, scratch);
    }
    out.push('\n');
}

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

pub(super) fn write_quoted_literal(out: &mut String, value: &str) {
    let bytes = value.as_bytes();
    // `0xC2` leads every U+0080..=U+00BF char, the C1 controls among them.
    let needs_escape = bytes
        .iter()
        .any(|&b| matches!(b, 0x00..=0x1F | b'"' | b'\\' | 0x7F | 0xC2));
    if !needs_escape {
        out.push('"');
        out.push_str(value);
        out.push('"');
        return;
    }

    out.push('"');
    let mut plain_start = 0usize;
    if !bytes.contains(&0xC2) {
        for (idx, &b) in bytes.iter().enumerate() {
            let escaped = match b {
                b'"' => "\\\"",
                b'\\' => "\\\\",
                b'\n' => "\\n",
                b'\r' => "\\r",
                b'\t' => "\\t",
                b if b < 0x20 || b == 0x7F => {
                    if let Some(plain) = value.get(plain_start..idx) {
                        out.push_str(plain);
                    }
                    out.push_str("\\u00");
                    if let (Some(&hi), Some(&lo)) = (
                        HEX_LOWER.get(usize::from(b >> 4)),
                        HEX_LOWER.get(usize::from(b & 0x0F)),
                    ) {
                        out.push(char::from(hi));
                        out.push(char::from(lo));
                    }
                    plain_start = idx + 1;
                    continue;
                }
                _ => continue,
            };
            if let Some(plain) = value.get(plain_start..idx) {
                out.push_str(plain);
            }
            out.push_str(escaped);
            plain_start = idx + 1;
        }
        if let Some(tail) = value.get(plain_start..) {
            out.push_str(tail);
        }
        out.push('"');
        return;
    }

    for (idx, ch) in value.char_indices() {
        let escaped = match ch {
            '"' => "\\\"",
            '\\' => "\\\\",
            '\n' => "\\n",
            '\r' => "\\r",
            '\t' => "\\t",
            ctrl if ctrl.is_control() => {
                if let Some(plain) = value.get(plain_start..idx) {
                    out.push_str(plain);
                }
                let _ = write!(out, "\\u{:04x}", u32::from(ctrl));
                plain_start = idx + ch.len_utf8();
                continue;
            }
            _ => continue,
        };
        if let Some(plain) = value.get(plain_start..idx) {
            out.push_str(plain);
        }
        out.push_str(escaped);
        plain_start = idx + ch.len_utf8();
    }
    if let Some(tail) = value.get(plain_start..) {
        out.push_str(tail);
    }
    out.push('"');
}

fn write_json_field_prefix(out: &mut String, emitted: &mut bool, col: &str) {
    if *emitted {
        out.push(',');
    }
    *emitted = true;
    out.push('"');
    out.push_str(col);
    out.push_str("\":{\"type\":\"literal\",\"value\":");
}

fn emit_json_str(out: &mut String, emitted: &mut bool, col: &str, value: Option<&str>) {
    let Some(text) = value.filter(|s| !s.is_empty()) else {
        return;
    };
    write_json_field_prefix(out, emitted, col);
    write_quoted_literal(out, text);
    out.push('}');
}

fn emit_json_qid(out: &mut String, emitted: &mut bool, col: &str, qid: Option<u32>) {
    let Some(id) = qid else {
        return;
    };
    write_json_field_prefix(out, emitted, col);
    out.push('"');
    write_qid_into(out, id);
    out.push_str("\"}");
}

pub(super) fn write_json_row(
    out: &mut String,
    row_index: usize,
    set: &ColumnarResultSet,
    row: usize,
    scratch: &mut String,
) {
    if row_index > 0 {
        out.push(',');
    }
    out.push('{');
    let mut emitted = false;
    emit_json_qid(out, &mut emitted, "compound", set.compound_qid(row));
    emit_json_str(out, &mut emitted, "compoundLabel", set.compound_label(row));
    emit_json_str(out, &mut emitted, "compound_inchikey", set.inchikey(row));
    emit_json_str(out, &mut emitted, "compound_smiles", set.smiles(row));
    if let Some(mass) = set.mass(row).filter(|m| m.is_finite()) {
        write_json_field_prefix(out, &mut emitted, "compound_mass");
        out.push('"');
        write_finite_mass(out, mass);
        out.push_str("\"}");
    }
    emit_json_str(out, &mut emitted, "compound_formula", set.formula(row));
    emit_json_qid(out, &mut emitted, "taxon", set.taxon_qid(row));
    emit_json_str(out, &mut emitted, "taxon_name", set.taxon_label(row));
    emit_json_qid(out, &mut emitted, "ref", set.reference_qid(row));
    emit_json_str(out, &mut emitted, "ref_title", set.reference_title(row));
    emit_json_str(out, &mut emitted, "ref_doi", set.reference_doi(row));
    if let Some(year) = set.pub_year(row) {
        write_json_field_prefix(out, &mut emitted, "ref_year");
        let _ = write!(out, "\"{year}\"}}");
    }
    scratch.clear();
    // An empty statement is skipped by `emit_json_str` itself.
    if set.write_statement(row, scratch) {
        emit_json_str(out, &mut emitted, "statement", Some(scratch.as_str()));
    }
    out.push('}');
}

#[cfg(test)]
mod tests;
