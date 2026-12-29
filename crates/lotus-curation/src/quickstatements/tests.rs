// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `quickstatements`, in their own file.

use super::*;
use crate::{CurationInputRow, CurationStatus};

#[test]
fn escape_keeps_quotes_as_written() {
    // V1 reads a string as everything between a column's first and last
    // quote and has no escape sequence, so a backslash would be stored.
    assert_eq!(
        escape_quickstatements(r#"kaempferol 3-O-(6"-O-acetyl)glucoside"#),
        r#"kaempferol 3-O-(6"-O-acetyl)glucoside"#
    );
}

#[test]
fn escape_flattens_whitespace_that_would_break_the_line() {
    // A newline inside a scalar ends the statement, so it becomes a space.
    assert_eq!(escape_quickstatements("a\nb"), "a b");
    assert_eq!(escape_quickstatements("a\rb"), "a b");
    assert_eq!(escape_quickstatements("a\tb"), "a b");
    assert_eq!(
        escape_quickstatements("line one\nline two\n"),
        "line one line two ",
        "each control character is replaced, including trailing ones"
    );
    assert_eq!(
        escape_quickstatements("foo|P31|Q1\x00bar"),
        "foo P31 Q1 bar",
        "pipes and control characters must become spaces so they cannot split QuickStatements fields"
    );
}

#[test]
fn escape_leaves_ordinary_values_untouched() {
    assert_eq!(escape_quickstatements("Quercetin"), "Quercetin");
    assert_eq!(escape_quickstatements("CCO"), "CCO");
    assert_eq!(escape_quickstatements(""), "");
    assert_eq!(
        escape_quickstatements("Voacanga africana"),
        "Voacanga africana",
        "spaces are not control characters and must survive"
    );
}

#[test]
fn deduplicates_dependencies_and_joins_sections() {
    let rows = vec![
        CurationResultRow {
            input: CurationInputRow {
                name: "A".into(),
                smiles: "C".into(),
                taxon: None,
                doi: None,
                status: None,
            },
            canonical_smiles: None,
            isomeric_smiles: None,
            inchikey: None,
            inchi: None,
            formula: None,
            exact_mass: None,
            mass_warning: None,
            wikidata_qid: None,
            status: CurationStatus::NewCompound,
            note: String::new(),
            dependency_blocks: vec!["DEP-1".into(), "DEP-1".into()],
            quickstatements: vec!["MAIN-1A".into(), "MAIN-1B".into()],
        },
        CurationResultRow {
            input: CurationInputRow {
                name: "B".into(),
                smiles: "N".into(),
                taxon: None,
                doi: None,
                status: None,
            },
            canonical_smiles: None,
            isomeric_smiles: None,
            inchikey: None,
            inchi: None,
            formula: None,
            exact_mass: None,
            mass_warning: None,
            wikidata_qid: None,
            status: CurationStatus::NewCompound,
            note: String::new(),
            dependency_blocks: vec!["DEP-1".into(), "DEP-2".into()],
            quickstatements: vec!["MAIN-2".into()],
        },
    ];

    let bundle = build_quickstatements_bundle(&rows);
    assert_eq!(bundle.dependencies.as_ref(), "DEP-1\n\nDEP-2");
    assert_eq!(bundle.main.as_ref(), "MAIN-1A\nMAIN-1B\n\nMAIN-2");
}

#[test]
fn bundle_handles_empty_input_prefix_dependencies_and_silent_rows() {
    assert_eq!(
        build_quickstatements_bundle(&[]),
        QuickStatementsBundle::default()
    );

    let mut first = new_compound("A", "KEY-A", &[]);
    first.dependency_blocks = vec!["CREATE".into()];
    let mut second = new_compound("B", "KEY-B", &["B1"]);
    second.dependency_blocks = vec!["CREATE\nLAST|P31|Q16521".into()];

    let bundle = build_quickstatements_bundle(&[first, second]);
    assert_eq!(
        bundle.dependencies.as_ref(),
        "CREATE\n\nCREATE\nLAST|P31|Q16521"
    );
    assert_eq!(bundle.main.as_ref(), "B1");
}

/// The bundle is what gets pasted into `QuickStatements` V1, which has no `#`
/// comment lines: a heading pasted as-is is a malformed command.
#[test]
fn the_bundle_is_plain_v1_commands() {
    let mut row = new_compound(
        "Ethanol",
        "KEY",
        &["## Ethanol\nCREATE\n  LAST|Len|\"Ethanol\"\n  LAST|P703|Q1|S248|Q9"],
    );
    row.dependency_blocks = vec!["## Q1 — taxon\nCREATE\n  LAST|Len|\"Q1\"".into()];
    let bundle = build_quickstatements_bundle(&[row]);

    assert_eq!(
        bundle.main.as_ref(),
        "CREATE\nLAST|Len|\"Ethanol\"\nLAST|P703|Q1|S248|Q9"
    );
    assert_eq!(bundle.dependencies.as_ref(), "CREATE\nLAST|Len|\"Q1\"");
    for text in [bundle.main.as_ref(), bundle.dependencies.as_ref()] {
        for line in text.lines() {
            assert!(!line.starts_with('#') && !line.starts_with(' '), "{line:?}");
        }
    }
}

fn new_compound(name: &str, inchikey: &str, quickstatements: &[&str]) -> CurationResultRow {
    CurationResultRow {
        input: CurationInputRow {
            name: name.into(),
            smiles: "CCO".into(),
            taxon: None,
            doi: None,
            status: None,
        },
        canonical_smiles: Some("CCO".into()),
        isomeric_smiles: None,
        inchikey: Some(inchikey.into()),
        inchi: None,
        formula: None,
        exact_mass: None,
        mass_warning: None,
        wikidata_qid: None,
        status: CurationStatus::NewCompound,
        note: String::new(),
        dependency_blocks: vec![],
        quickstatements: quickstatements.iter().map(|s| (*s).to_string()).collect(),
    }
}

/// One new compound found in two taxa is two rows, and each row made its own
/// `CREATE`: pasted, that is two items with one `InChIKey`. The first row keeps
/// its `CREATE` and gains the second row's occurrence; the second keeps none.
#[test]
fn one_new_compound_in_two_taxa_is_created_once_in_block_form() {
    let mut rows = vec![
        new_compound(
            "Ethanol",
            "LFQSCWFLJHTTHZ-UHFFFAOYSA-N",
            &["## Ethanol\nCREATE\n  LAST|Len|\"Ethanol\"\n  LAST|P703|Q1|S248|Q9"],
        ),
        new_compound(
            "Ethanol again",
            "LFQSCWFLJHTTHZ-UHFFFAOYSA-N",
            &["## Ethanol again\nCREATE\n  LAST|Len|\"Ethanol again\"\n  LAST|P703|Q2|S248|Q9"],
        ),
    ];

    merge_new_compound_creates(&mut rows);
    let bundle = build_quickstatements_bundle(&rows);

    assert_eq!(bundle.main.matches("CREATE").count(), 1, "{}", bundle.main);
    assert!(
        bundle.main.contains("LAST|P703|Q1|S248|Q9"),
        "{}",
        bundle.main
    );
    assert!(
        bundle.main.contains("LAST|P703|Q2|S248|Q9"),
        "{}",
        bundle.main
    );
    let later = rows.get(1);
    assert_eq!(
        later.map(|r| r.quickstatements.len()),
        Some(0),
        "the second row keeps no statements"
    );
    assert!(
        later.is_some_and(|r| r.note.contains("\"Ethanol\"")),
        "the second row says where its occurrence went: {later:?}"
    );
}

/// The web app writes one line per element rather than one block, and the
/// moved occurrence has to land inside the first row's run of `LAST` lines,
/// before anything that could create another item.
#[test]
fn one_new_compound_in_two_taxa_is_created_once_in_line_form() {
    let mut rows = vec![
        new_compound(
            "A",
            "KEY",
            &[
                "CREATE",
                "LAST|Len|\"A\"",
                "LAST|P703|Q1",
                "# trailing note",
            ],
        ),
        new_compound("B", "KEY", &["CREATE", "LAST|Len|\"B\"", "LAST|P703|Q2"]),
    ];

    merge_new_compound_creates(&mut rows);

    let statements = |idx: usize| rows.get(idx).map(|r| r.quickstatements.clone());
    assert_eq!(
        statements(0),
        Some(vec![
            "CREATE".to_owned(),
            "LAST|Len|\"A\"".to_owned(),
            "LAST|P703|Q1".to_owned(),
            "LAST|P703|Q2".to_owned(),
            "# trailing note".to_owned(),
        ]),
        "the occurrence joins the run of LAST lines"
    );
    assert_eq!(statements(1), Some(vec![]), "the second row keeps none");
}

#[test]
fn different_compounds_and_existing_items_are_left_alone() {
    let mut existing = new_compound("C", "KEY1", &["Q5|P703|Q3"]);
    existing.status = CurationStatus::ExistingNeedsUpdates;
    let mut rows = vec![
        new_compound("A", "KEY1", &["CREATE", "LAST|P703|Q1"]),
        new_compound("B", "KEY2", &["CREATE", "LAST|P703|Q2"]),
        existing,
    ];
    let before = rows.clone();

    merge_new_compound_creates(&mut rows);

    assert_eq!(rows, before);
}

#[test]
fn pending_dependencies_rows_for_same_new_compound_still_merge_creates() {
    let mut first = new_compound(
        "A",
        "LFQSCWFLJHTTHZ-UHFFFAOYSA-N",
        &["## A", "CREATE\n  LAST|Len|\"A\"\n  LAST|P703|Q1"],
    );
    first.status = CurationStatus::PendingDependencies;
    first.wikidata_qid = None;

    let mut second = new_compound(
        "B",
        "LFQSCWFLJHTTHZ-UHFFFAOYSA-N",
        &["## B", "CREATE\n  LAST|Len|\"B\"\n  LAST|P703|Q2"],
    );
    second.status = CurationStatus::PendingDependencies;
    second.wikidata_qid = None;

    let mut rows = vec![first, second];
    merge_new_compound_creates(&mut rows);

    let bundle = build_quickstatements_bundle(&rows);
    assert_eq!(bundle.main.matches("CREATE").count(), 1, "{}", bundle.main);
    assert!(bundle.main.contains("LAST|P703|Q2"), "{}", bundle.main);
}

/// A row with no `InChIKey` has nothing to be the same compound by, so two
/// such rows are never merged, however alike their statements look.
#[test]
fn rows_without_a_key_are_never_merged() {
    let mut rows = vec![
        new_compound("A", "", &["CREATE", "LAST|P703|Q1"]),
        new_compound("B", "  ", &["CREATE", "LAST|P703|Q2"]),
    ];
    let before = rows.clone();

    merge_new_compound_creates(&mut rows);

    assert_eq!(rows, before);
}

/// The `CREATE` need not be the first element: the moved occurrence goes after
/// the `LAST` lines that follow it, not after whatever comes first.
#[test]
fn a_create_after_a_heading_still_receives_the_occurrence() {
    let mut rows = vec![
        new_compound("A", "KEY", &["## A", "CREATE", "LAST|P703|Q1"]),
        new_compound("B", "KEY", &["## B", "CREATE", "LAST|P703|Q2"]),
    ];

    merge_new_compound_creates(&mut rows);

    assert_eq!(
        rows.first().map(|r| r.quickstatements.clone()),
        Some(vec![
            "## A".to_owned(),
            "CREATE".to_owned(),
            "LAST|P703|Q1".to_owned(),
            "LAST|P703|Q2".to_owned(),
        ])
    );
}

/// The redirect is added to whatever the row already says, separated, and is
/// the whole note when there was none.
#[test]
fn the_redirect_note_joins_an_existing_note() {
    let mut with_note = new_compound("B", "KEY", &["CREATE", "LAST|P703|Q2"]);
    with_note.note = "the taxon is a genus".into();
    let mut rows = vec![
        new_compound("A", "KEY", &["CREATE", "LAST|P703|Q1"]),
        with_note,
        new_compound("C", "KEY", &["CREATE", "LAST|P703|Q3"]),
    ];

    merge_new_compound_creates(&mut rows);

    let redirect = "the same new compound as \"A\"; its occurrence is in that row's statements";
    assert_eq!(
        rows.get(1).map(|r| r.note.clone()),
        Some(format!("the taxon is a genus; {redirect}"))
    );
    assert_eq!(
        rows.get(2).map(|r| r.note.clone()),
        Some(redirect.to_owned())
    );
}

#[test]
fn quickstatements_statements_preserve_smiles_and_escape_delimiters() {
    // SMILES with backslashes (stereochemistry) must NOT be double-escaped
    // See https://www.wikidata.org/wiki/Q140985706
    let smiles = r"C/C(=C\CC/C=C(\C)CC/C=C(\C)CCC(=O)O)CC/C=C(\C)CCC(=O)O";
    assert_eq!(
        qs_canonical_smiles_statement("LAST", smiles, false),
        format!(r#"LAST|P233|"{smiles}""#),
        "stereochemical SMILES backslashes must not be double-escaped"
    );

    // Pipe and control characters are flattened to spaces.
    assert_eq!(
        qs_isomeric_smiles_statement("LAST", "CC|P31\nQ1\tX"),
        r#"LAST|P2017|"CC P31 Q1 X""#,
        "QuickStatements delimiters must flatten to spaces"
    );

    // InChI with slashes must survive untouched
    let inchi = "InChI=1S/C8H10N4O2/c1-10-4-9-6-5(10)7(13)12(3)8(14)11(6)2/h4-6H,1-3H3";
    assert_eq!(
        qs_inchi_statement("LAST", inchi),
        format!(r#"LAST|P234|"{inchi}"|S887|Q113907573"#),
        "InChI statement preserves slashes and appends S887"
    );
    assert_eq!(
        qs_inchikey_statement("LAST", "BSYNRYMUTXBXSQ-UHFFFAOYSA-N"),
        r#"LAST|P235|"BSYNRYMUTXBXSQ-UHFFFAOYSA-N"|S887|Q113907573"#,
        "InChIKey statement emits P235 with S887 reference"
    );
}

#[test]
fn qs_mass_statement_includes_smiles_reference() {
    let stmt = qs_mass_statement("LAST", 495.20268);
    assert_eq!(
        stmt, "LAST|P2067|+495.202680U483261|S887|Q113907573",
        "mass statement must format 6 decimals with Da unit and S887 reference"
    );
}

#[test]
fn escape_quickstatements_removes_pipes_and_controls() {
    const DIRTY: &[char] = &[
        'a', 'Z', '0', '"', '|', '\n', '\r', '\t', '\0', 'α', '-', ' ',
    ];
    const CLEAN: &[char] = &['Q', 'u', 'e', 'r', 'c', 'i', 't', 'n', ' ', '-', 'α'];

    for case in 0..256_usize {
        let len = (case % 19) + 1;
        let sample: String = (0..len)
            .map(|pos| {
                let idx = (case * 31 + pos * 17) % DIRTY.len();
                DIRTY.get(idx).copied().unwrap_or('a')
            })
            .collect();
        let escaped = escape_quickstatements(&sample);

        assert!(!escaped.contains('|'), "pipe leaked in {escaped:?}");
        assert!(
            !escaped.chars().any(char::is_control),
            "control char leaked in {escaped:?}"
        );
        assert!(!escaped.contains('\\'), "backslash added in {escaped:?}");

        let clean: String = (0..len)
            .map(|pos| {
                let idx = (case * 13 + pos * 7) % CLEAN.len();
                CLEAN.get(idx).copied().unwrap_or('a')
            })
            .collect();
        assert_eq!(
            escape_quickstatements(&clean),
            clean,
            "clean QuickStatements scalar must round-trip untouched"
        );
    }
}

#[test]
fn non_new_or_already_linked_rows_with_create_are_never_merged() {
    let mut error_a = new_compound("A", "KEY", &["CREATE", "LAST|P703|Q1"]);
    error_a.status = CurationStatus::Error;
    let mut error_b = new_compound("B", "KEY", &["CREATE", "LAST|P703|Q2"]);
    error_b.status = CurationStatus::Error;
    let mut non_new = vec![error_a, error_b];
    let expected_non_new = non_new.clone();
    merge_new_compound_creates(&mut non_new);
    assert_eq!(
        non_new, expected_non_new,
        "rows whose status is not NewCompound or PendingDependencies must never merge even with None QID"
    );

    let mut qid_a = new_compound("C", "KEY2", &["CREATE", "LAST|P703|Q1"]);
    qid_a.wikidata_qid = Some("Q111".to_owned());
    let mut qid_b = new_compound("D", "KEY2", &["CREATE", "LAST|P703|Q2"]);
    qid_b.wikidata_qid = Some("Q222".to_owned());
    let mut with_qid = vec![qid_a, qid_b];
    let expected_with_qid = with_qid.clone();
    merge_new_compound_creates(&mut with_qid);
    assert_eq!(
        with_qid, expected_with_qid,
        "rows that already have a Wikidata QID must never merge even with NewCompound status"
    );
}

#[test]
fn non_finite_or_negative_mass_produces_empty_statement_and_merge_without_occurrence_note_is_accurate()
 {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0] {
        assert_eq!(qs_mass_statement("LAST", bad), "");
    }

    let mut rows = vec![
        new_compound("A", "KEY", &["CREATE", "LAST|Len|\"A\""]),
        new_compound("B", "KEY", &["CREATE", "LAST|Len|\"B\""]),
    ];
    merge_new_compound_creates(&mut rows);
    assert_eq!(
        rows.iter()
            .map(|r| r.quickstatements.len())
            .collect::<Vec<_>>(),
        vec![2, 0]
    );
    assert!(
        !rows.iter().any(|r| r
            .note
            .contains("its occurrence is in that row's statements")),
        "row with no moved occurrence must not claim one was moved: {:?}",
        rows.iter().map(|r| &r.note).collect::<Vec<_>>()
    );
}
