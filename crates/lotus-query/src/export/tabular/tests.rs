// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `export::tabular` helper formatting.

use super::*;

#[test]
fn format_mass_omits_non_finite_and_formats_integers_with_decimal() {
    assert_eq!(format_mass(None), "");
    assert_eq!(format_mass(Some(f64::NAN)), "");
    assert_eq!(format_mass(Some(f64::INFINITY)), "");
    assert_eq!(format_mass(Some(f64::NEG_INFINITY)), "");
    assert_eq!(format_mass(Some(180.0)), "180.0");
    assert_eq!(format_mass(Some(194.19)), "194.19");
}

fn csv_cell(cell: &str) -> String {
    let mut out = String::new();
    write_csv_cell(&mut out, cell);
    out
}

fn literal(value: &str) -> String {
    let mut out = String::new();
    write_quoted_literal(&mut out, value);
    out
}

#[test]
fn a_csv_cell_is_quoted_only_when_it_must_be_and_its_quotes_are_doubled() {
    assert_eq!(csv_cell("plain text"), "plain text");
    assert_eq!(csv_cell("a,b"), "\"a,b\"");
    assert_eq!(csv_cell("two\nlines"), "\"two\nlines\"");
    assert_eq!(csv_cell("\""), "\"\"\"\"");
    assert_eq!(csv_cell("say \"hi\" now"), "\"say \"\"hi\"\" now\"");
}

#[test]
fn an_ascii_literal_escapes_exactly_what_json_requires() {
    assert_eq!(literal(""), "\"\"");
    assert_eq!(literal("plain text"), "\"plain text\"");
    assert_eq!(literal("\""), "\"\\\"\"");
    assert_eq!(literal("\\"), "\"\\\\\"");
    assert_eq!(literal("\n"), "\"\\n\"");
    assert_eq!(literal("\r"), "\"\\r\"");
    assert_eq!(literal("\t"), "\"\\t\"");
    assert_eq!(literal("\u{1}"), "\"\\u0001\"");
    assert_eq!(literal("\u{10}"), "\"\\u0010\"");
    assert_eq!(literal("\u{1f}"), "\"\\u001f\"");
    assert_eq!(literal("\u{7f}"), "\"\\u007f\"");
    assert_eq!(
        literal("a \"b\" \\ c\n\u{1}d"),
        "\"a \\\"b\\\" \\\\ c\\n\\u0001d\""
    );
}

/// Text holding a `0xC2` lead byte -- `µ` (U+00B5) or a C1 control such as
/// U+0085 -- goes through the char-by-char path, which must escape the same
/// characters as the byte path and the C1 controls too.
#[test]
fn a_literal_with_latin1_supplement_text_escapes_c1_controls_too() {
    assert_eq!(literal("µ"), "\"µ\"");
    assert_eq!(literal("\u{85}"), "\"\\u0085\"");
    assert_eq!(
        literal("µ\"µ\\µ\nµ\rµ\tµ\u{1}µ\u{85}µ"),
        "\"µ\\\"µ\\\\µ\\nµ\\rµ\\tµ\\u0001µ\\u0085µ\""
    );
}

#[test]
fn a_json_row_carries_its_statement() {
    let mut entry = lotus_model::testing::empty_row();
    entry.compound_qid = std::sync::Arc::from("Q1");
    entry.statement = Some(std::sync::Arc::from("Q1-ABC"));
    let set = ColumnarResultSet::from_entries(&[entry]);
    let mut out = String::new();
    write_json_row(&mut out, &set, 0, &mut String::new());
    let statement = set.statement_text(0).unwrap_or_default();
    assert_ne!(statement, "");
    assert!(
        out.ends_with(&format!(
            ",\"statement\":{{\"type\":\"literal\",\"value\":\"{statement}\"}}}}"
        )),
        "the statement is exported: {out}"
    );
}
