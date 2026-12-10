// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Row cell extraction and CSV/JSON field writers for exports.

use std::borrow::Cow;
use std::fmt::Write as _;

use lotus_model::ColumnarResultSet;

use super::EXPORT_COLUMNS;

pub(super) fn format_mass(value: Option<f64>) -> String {
    match value {
        Some(mass) if mass.is_finite() => {
            if mass.fract() == 0.0 {
                format!("{mass:.1}")
            } else {
                format!("{mass}")
            }
        }
        _ => String::new(),
    }
}

fn non_blank_qid(value: Option<String>) -> Cow<'static, str> {
    match value {
        Some(text) if !text.trim().is_empty() => Cow::Owned(text),
        _ => Cow::Borrowed(""),
    }
}

pub(super) fn row_cells(set: &ColumnarResultSet, row: usize) -> [Cow<'_, str>; 13] {
    [
        non_blank_qid(set.compound_qid_text(row)),
        Cow::Borrowed(set.compound_label(row).unwrap_or_default()),
        Cow::Borrowed(set.inchikey(row).unwrap_or_default()),
        Cow::Borrowed(set.smiles(row).unwrap_or_default()),
        Cow::Owned(format_mass(set.mass(row))),
        Cow::Borrowed(set.formula(row).unwrap_or_default()),
        non_blank_qid(set.taxon_qid_text(row)),
        Cow::Borrowed(set.taxon_label(row).unwrap_or_default()),
        non_blank_qid(set.reference_qid_text(row)),
        Cow::Borrowed(set.reference_title(row).unwrap_or_default()),
        Cow::Borrowed(set.reference_doi(row).unwrap_or_default()),
        Cow::Owned(
            set.pub_year(row)
                .map_or_else(String::new, |y| y.to_string()),
        ),
        Cow::Owned(set.statement_text(row).unwrap_or_default()),
    ]
}

fn write_csv_cell(out: &mut String, cell: &str) {
    if !cell.contains([',', '"', '\n', '\r']) {
        out.push_str(cell);
        return;
    }
    out.push('"');
    for ch in cell.chars() {
        if ch == '"' {
            out.push('"');
        }
        out.push(ch);
    }
    out.push('"');
}

pub(super) fn write_csv_row(out: &mut String, cells: &[Cow<'_, str>]) {
    for (idx, cell) in cells.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        write_csv_cell(out, cell.as_ref());
    }
    out.push('\n');
}

pub(super) fn write_quoted_literal(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ctrl if ctrl.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(ctrl));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

pub(super) fn write_json_row(out: &mut String, row_index: usize, cells: &[Cow<'_, str>]) {
    if row_index > 0 {
        out.push(',');
    }
    out.push('{');
    let mut emitted = false;
    for (col, cell) in EXPORT_COLUMNS.iter().zip(cells) {
        let text = cell.as_ref();
        if text.is_empty() {
            continue;
        }
        if emitted {
            out.push(',');
        }
        emitted = true;
        let _ = write!(out, "\"{col}\":{{\"type\":\"literal\",\"value\":");
        write_quoted_literal(out, text);
        out.push('}');
    }
    out.push('}');
}
