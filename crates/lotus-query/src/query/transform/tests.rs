// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use super::mask_string_literals;

#[test]
fn the_contents_of_short_literals_become_spaces() {
    assert_eq!(mask_string_literals("x \"ab\" y"), "x \"  \" y");
    assert_eq!(mask_string_literals("'SERVICE' ?s"), "'       ' ?s");
    assert_eq!(mask_string_literals("\"\" ?s"), "\"\" ?s");
    assert_eq!(
        mask_string_literals("\"a\" SERVICE \"b\""),
        "\" \" SERVICE \" \""
    );
}

#[test]
fn the_other_quote_does_not_close_a_literal() {
    assert_eq!(mask_string_literals("\"it's\" ?s"), "\"    \" ?s");
    assert_eq!(mask_string_literals("'say \"x\"' ?s"), "'       ' ?s");
}

#[test]
fn an_escape_is_masked_with_the_character_it_escapes() {
    assert_eq!(mask_string_literals("\"a\\\"b\" ?s"), "\"    \" ?s");
    assert_eq!(mask_string_literals("\"a\\"), "\"  ");
}

#[test]
fn long_literals_run_to_three_quotes_and_across_lines() {
    assert_eq!(
        mask_string_literals("\"\"\"a\"b\"\"\" ?s"),
        "\"\"\"   \"\"\" ?s"
    );
    assert_eq!(mask_string_literals("'''x''' ?s"), "''' ''' ?s");
    assert_eq!(
        mask_string_literals("\"\"\"a\nb\"\"\" ?s"),
        "\"\"\" \n \"\"\" ?s"
    );
}

#[test]
fn a_short_literal_ends_at_a_line_break() {
    assert_eq!(mask_string_literals("\"ab\nSERVICE"), "\"  \nSERVICE");
    assert_eq!(mask_string_literals("'ab\rSERVICE"), "'  \rSERVICE");
}

#[test]
fn every_byte_keeps_its_place() {
    assert_eq!(mask_string_literals("é\"é\" ?s"), "é\"  \" ?s");
    let query = "SELECT ?ref WHERE { ?ref wdt:P356 \"10.1109/SERVICES.2008.31\" . }";
    let masked = mask_string_literals(query);
    assert_eq!(masked.len(), query.len());
    assert!(!masked.contains("SERVICE"), "{masked}");
}

#[test]
fn iris_are_skipped_until_closing_bracket_or_newline() {
    assert_eq!(
        mask_string_literals("<http://example.org/it's> \"ab\""),
        "<http://example.org/it's> \"  \""
    );
    assert_eq!(
        mask_string_literals("<http://example.org/unclosed\n'SERVICE' ?s"),
        "<http://example.org/unclosed\n'       ' ?s"
    );
}

#[test]
fn rewrite_reference_by_qid_fallback_requires_both_select_and_exists() {
    let missing_exists = "SELECT ?ref WHERE {\n  VALUES ?ref { wd:Q20001 }\n}";
    assert_eq!(
        super::rewrite_reference_by_qid_fallback(missing_exists),
        None
    );

    let wrong_select = "SELECT ?ref ?ref_title WHERE {\n  VALUES ?ref { wd:Q20001 }\n  FILTER EXISTS { ?ref ?_p ?_o }\n}";
    assert_eq!(super::rewrite_reference_by_qid_fallback(wrong_select), None);
}
