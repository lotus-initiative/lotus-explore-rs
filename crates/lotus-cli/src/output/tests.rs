// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for the output writers, in their own file.
//!
//! These cover the encoding decisions rather than the output text: a table that
//! wraps a column at the wrong width, or a CSV that quotes a field containing a
//! comma, is a file no spreadsheet reads correctly and nothing downstream reports.

// The panic lints keep shipped code free of panics on external input. A test
// that fails on a malformed fixture is reporting, not panicking.
#![allow(clippy::expect_used, clippy::panic)]

use super::*;
use std::sync::Arc;

fn entry() -> CompoundEntry {
    CompoundEntry {
        compound_qid: Arc::from("Q16521"),
        name: Arc::from("Quercetin"),
        formula: Some(Arc::from("C15H10O7")),
        mass: Some(302.24),
        taxon_name: Arc::from("Gentiana lutea"),
        ..CompoundEntry::default()
    }
}

fn render(
    f: impl Fn(&mut Vec<u8>, &[CompoundEntry]) -> anyhow::Result<()>,
    rows: &[CompoundEntry],
) -> String {
    let mut out = Vec::new();
    f(&mut out, rows).expect("writing to a Vec cannot fail");
    String::from_utf8(out).expect("output is UTF-8 by construction")
}

#[test]
fn a_value_containing_the_separator_is_quoted_so_the_file_still_parses() {
    // The whole point of quoting: a taxon name with a comma in it would
    // otherwise split into two columns and every column after it shifts.
    assert_eq!(quote("a,b", b','), r#""a,b""#);
    assert_eq!(quote("a\tb", b'\t'), "\"a\tb\"");
}

#[test]
fn a_quote_inside_a_value_is_doubled_not_dropped() {
    // RFC 4180. A single `"` would end the field early and the rest of the
    // value would be read as the next field.
    assert_eq!(quote(r#"say "hi""#, b','), r#""say ""hi""""#);
}

#[test]
fn a_newline_inside_a_value_is_quoted() {
    assert_eq!(quote("two\nlines", b','), "\"two\nlines\"");
    assert_eq!(quote("two\r\nlines", b','), "\"two\r\nlines\"");
}

#[test]
fn an_ordinary_value_is_left_alone() {
    // Quoting everything is valid CSV but not valid TSV, where a consumer
    // that splits on tabs would keep the quotes.
    for plain in ["Gentiana lutea", "302.24", "C15H10O7", ""] {
        assert_eq!(quote(plain, b','), plain, "{plain:?}");
        assert_eq!(quote(plain, b'\t'), plain, "{plain:?}");
    }
}

#[test]
fn the_csv_header_names_every_column() {
    let out = render(|o, r| write_delimited(o, r, b','), &[entry()]);
    let header = out.lines().next().expect("a header line");
    assert_eq!(header, COLUMNS.map(Column::header).join(","));
}

#[test]
fn a_csv_row_carries_the_values_the_query_returned() {
    let out = render(|o, r| write_delimited(o, r, b','), &[entry()]);
    let row = out.lines().nth(1).expect("one data row");
    assert!(row.contains("Q16521"), "{row}");
    assert!(row.contains("Quercetin"), "{row}");
    assert!(row.contains("Gentiana lutea"), "{row}");
}

#[test]
fn tsv_is_delimited_by_tabs_and_not_commas() {
    // A TSV whose cells contain commas must not gain quote characters, or
    // the first column of every row arrives wrapped in them.
    let out = render(|o, r| write_delimited(o, r, b'\t'), &[entry()]);
    let header = out.lines().next().expect("a header line");
    assert!(header.contains('\t'), "{header:?}");
    assert!(
        !header.contains('"'),
        "TSV headers are not quoted: {header:?}"
    );
}

#[test]
fn an_empty_result_set_says_so_rather_than_printing_an_empty_table() {
    // The default format. A header with no rows reads as a broken query.
    assert_eq!(render(write_table, &[]).trim(), "no matches");
}

#[test]
fn a_table_column_starts_where_the_header_above_it_does() {
    // Alignment is the reason this format exists, so it is worth pinning: the
    // next column begins past the widest cell above it. Compared by byte
    // position rather than by slicing, so a short row reports a mismatch
    // instead of panicking.
    let out = render(write_table, &[entry()]);
    let mut lines = out.lines();
    let header = lines.next().expect("a header line");
    let row = lines.next().expect("a data row");
    let column = header.find("formula").expect("the formula column");

    let Some(at) = row.as_bytes().get(column).copied() else {
        panic!("row is shorter than the header: header {header:?} row {row:?}");
    };
    assert_eq!(at, b'C', "misaligned: header {header:?} row {row:?}");
}

#[test]
fn an_absent_optional_value_renders_as_nothing_rather_than_null() {
    // A row with no DOI must not print "None" or "null" into a column a
    // person is about to read.
    let out = render(write_table, &[entry()]);
    assert!(!out.contains("None"), "{out}");
    assert!(!out.contains("null"), "{out}");
}

/// A row with every optional field filled in, so a column that reads the
/// wrong field is visible rather than indistinguishable from an absent one.
fn full_entry() -> CompoundEntry {
    CompoundEntry {
        compound_qid: Arc::from("Q1234"),
        name: Arc::from("Quercetin"),
        inchikey: Some(Arc::from("IIYFPWUAQGXNF-FGGY-VCPS-NA-NSA")),
        smiles: Some(Arc::from("O=c1c(O)c(-c2ccc(O)c(O)c2)oc2cc(O)cc(O)c12")),
        smiles_isomeric: false,
        mass: Some(302.24),
        formula: Some(Arc::from("C15H10O7")),
        taxon_qid: Arc::from("Q9999"),
        taxon_name: Arc::from("Gentiana lutea"),
        reference_qid: Arc::from("Q8888"),
        reference_node: Arc::from(""),
        ref_title: Some(Arc::from("A paper")),
        ref_doi: Some(Arc::from("10.1000/paper")),
        pub_year: Some(2021),
        statement: Some(Arc::from("Q1234$11111111-1111-1111-1111-111111111111")),
    }
}

#[test]
fn every_column_reads_the_field_of_that_name() {
    // `cell` is a lookup by column name, so a mistyped arm returns an empty
    // cell rather than failing: a `--columns` typo gave a table full of
    // blanks and no error. Each arm therefore asserts the value it is
    // supposed to read.
    let entry = full_entry();
    for (column, expected) in [
        ("compound_qid", "Q1234"),
        ("compound_name", "Quercetin"),
        ("inchikey", "IIYFPWUAQGXNF-FGGY-VCPS-NA-NSA"),
        ("smiles", "O=c1c(O)c(-c2ccc(O)c(O)c2)oc2cc(O)cc(O)c12"),
        ("formula", "C15H10O7"),
        ("taxon_qid", "Q9999"),
        ("taxon_name", "Gentiana lutea"),
        ("reference_qid", "Q8888"),
        ("reference_title", "A paper"),
        ("reference_doi", "10.1000/paper"),
        ("pub_year", "2021"),
        ("statement", "Q1234$11111111-1111-1111-1111-111111111111"),
    ] {
        assert_eq!(cell(&entry, column), expected, "column {column}");
    }
    // A mass is a float and renders through `Display`, so it has to come out
    // spelled the way the endpoint spelled it rather than rounded.
    assert_eq!(cell(&entry, "mass"), "302.24");
}

#[test]
fn an_unknown_column_is_empty_rather_than_an_error() {
    // The name is a command-line value, so a typo is a blank column, not a
    // failure -- which is why each real column needs its own test above.
    assert_eq!(cell(&full_entry(), "nonsense"), "");
}

#[test]
fn an_absent_optional_value_is_an_empty_cell() {
    // Every optional field absent at once. `None` rendered as "null" or
    // "None" would be read as data by whatever consumes the table.
    let bare = CompoundEntry {
        compound_qid: Arc::from("Q1"),
        ..CompoundEntry::default()
    };
    for column in [
        "inchikey",
        "smiles",
        "mass",
        "formula",
        "reference_title",
        "reference_doi",
        "pub_year",
        "statement",
    ] {
        assert_eq!(
            cell(&bare, column),
            "",
            "column {column} of an absent value"
        );
    }
    // The two that are not optional still read.
    assert_eq!(cell(&bare, "compound_qid"), "Q1");
    assert_eq!(cell(&bare, "compound_name"), "");
}

#[test]
fn no_line_of_a_table_ends_in_whitespace() {
    // Padding the final cell leaves trailing whitespace on every row, which
    // breaks a line-oriented diff of the output and reads as a defect in a
    // file that is otherwise fine.
    let mut out = Vec::new();
    write_table(&mut out, &[full_entry(), entry()]).expect("a table");
    let table = String::from_utf8(out).expect("utf-8");
    assert!(
        table.lines().filter(|line| !line.trim().is_empty()).count() >= 3,
        "a header and two rows:\n{table}"
    );
    for line in table.lines() {
        assert_eq!(line, line.trim_end(), "trailing whitespace in {line:?}");
    }
}

#[test]
fn a_table_line_ends_where_the_value_ends() {
    // The column widths come from the values, so a row whose last value is
    // the longest has no padding and a row whose is shorter is still one
    // line. Both matter: a wrapped row is read as two rows.
    let mut out = Vec::new();
    write_table(&mut out, &[full_entry(), entry()]).expect("a table");
    let table = String::from_utf8(out).expect("utf-8");
    // Header, rule, then one line per row.
    let rows: Vec<&str> = table
        .lines()
        .filter(|line| line.contains("Quercetin"))
        .collect();
    let [first, second] = rows.as_slice() else {
        panic!("one line per row:\n{table}");
    };
    assert!(first.contains("Q1234"), "got {first:?}");
    assert!(second.contains("Q16521"), "got {second:?}");
}

/// A writer that fails every operation, so the error paths are reachable
/// without a real disk or socket.
struct Failing;

impl std::io::Write for Failing {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("the pipe closed"))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("the pipe closed"))
    }
}

/// A writer that accepts everything and then fails to flush.
///
/// Distinct from [`Failing`] because the two failures are separate: a run
/// that buffers its whole output can write successfully and still fail to
/// hand it over, and only a writer like this can tell the two apart.
struct FailsToFlush(Vec<u8>);

impl std::io::Write for FailsToFlush {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("the pipe closed on flush"))
    }
}

const FORMATS: [Format; 9] = [
    Format::Table,
    Format::Tsv,
    Format::Csv,
    Format::Json,
    Format::Jsonl,
    Format::Jsonld,
    Format::Rdf,
    Format::Candidates,
    Format::Query,
];

fn result() -> SearchResult {
    SearchResult {
        rows: vec![full_entry()],
        stats: None,
        input_notes: Vec::new(),
        taxon: None,
        query: "SELECT ?compound WHERE { ?compound wdt:P31 wd:Q11388 . }".to_owned(),
        truncated: false,
    }
}

#[test]
fn every_format_reports_a_failing_writer_instead_of_dropping_it() {
    // A write error swallowed here is a search that appeared to succeed and
    // produced a truncated file, which is the outcome nobody checks for.
    for format in FORMATS {
        assert!(
            write_rows(Failing, &result(), format).is_err(),
            "{format:?} reported success on a closed pipe"
        );
    }
}

#[test]
fn every_format_writes_something_for_a_result_with_a_row() {
    // The other half of the same thing: a format whose writer returns early
    // without writing produces no error either, so a run looks successful and
    // the file is empty. Asserting the bytes are there catches that where an
    // error check cannot.
    for format in FORMATS {
        let mut out = Vec::new();
        write_rows(&mut out, &result(), format).expect("writing to a Vec");
        let written = String::from_utf8(out).expect("utf-8");
        assert!(!written.trim().is_empty(), "{format:?} wrote nothing");
        if format != Format::Query {
            // Every other format is rows. `--query` is the one that writes
            // the SPARQL instead, and the test above already covers it.
            assert!(
                written.contains("Q1234") || written.contains("Quercetin"),
                "{format:?} wrote no row: {written:?}"
            );
        }
    }
}

#[test]
fn write_rows_flushes_and_surfaces_flush_errors() {
    let failing = FailsToFlush(Vec::new());
    assert!(
        write_rows(failing, &result(), Format::Csv).is_err(),
        "a flush failure has to surface, not vanish into a buffer"
    );
}

#[test]
fn streaming_json_hash_matches_buffered_serde_json_sha256() {
    let sample = result();
    let expected = hash(&serde_json::to_string(&sample.rows).expect("serialize rows"));
    let streamed = hash_json(&sample.rows).expect("stream hash");
    assert_eq!(streamed, expected);
}

#[test]
fn the_dataset_hash_is_stable_and_says_something() {
    // It is part of a dataset URL, so it has to be a function of the name
    // and the query and nothing else. An empty or constant hash would put
    // two different result sets at the same address.
    let first = super::hash("quercetin|SELECT 1");
    assert_eq!(
        first,
        super::hash("quercetin|SELECT 1"),
        "the same input, the same hash"
    );
    assert_eq!(first.len(), 64, "a full sha-256 in hex");
    assert!(
        first
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "lowercase hex, got {first:?}"
    );
    assert_ne!(
        first,
        super::hash("quercetin|SELECT 2"),
        "the query is part of it"
    );
    assert_ne!(
        first,
        super::hash("rutin|SELECT 1"),
        "the name is part of it"
    );
}

/// The Turtle output had no test at all -- `write_rdf` was 43 regions of
/// uncovered code, the whole path from a result set to a `.ttl` file on disk.
///
/// Every other format in this module is asserted on its encoding decisions. The
/// Turtle writer has one of its own: it streams records through `RowExporter` rather
/// than assembling the full Turtle document in memory, so the thing worth pinning is that streaming produces
/// the same document a single-shot writer would.
fn rdf_of(rows: &[CompoundEntry]) -> String {
    let mut out = Vec::new();
    write_rdf(&mut out, &result_with(rows)).expect("the writer does not fail");
    String::from_utf8(out).expect("Turtle is UTF-8")
}

fn result_with(rows: &[CompoundEntry]) -> SearchResult {
    SearchResult {
        rows: rows.to_vec(),
        stats: None,
        input_notes: Vec::new(),
        taxon: None,
        query: "SELECT ?compound WHERE { ?compound wdt:P31 wd:Q11388 . }".to_owned(),
        truncated: false,
    }
}

#[test]
fn the_turtle_output_is_a_document_with_the_prefixes_and_the_rows() {
    let turtle = rdf_of(&[full_entry()]);

    assert!(
        turtle.contains("@prefix wd:"),
        "a Turtle file without prefixes is not loadable: {turtle}"
    );
    assert!(
        turtle.contains("@prefix wdt:"),
        "the writer must declare what it uses: {turtle}"
    );
    assert!(
        turtle.contains("wd:Q1234"),
        "the compound must appear as a Wikidata entity, not a bare string: {turtle}"
    );
    assert!(
        turtle.trim_end().ends_with('.'),
        "every statement ends in a full stop: {turtle}"
    );
}

#[test]
fn the_turtle_output_is_written_in_chunks_and_is_still_one_document() {
    // `write_rdf` walks `RowExporter::next_chunk` rather than building a string,
    // so a large export does not also exist as one allocation. Streaming and
    // correctness are separate claims and the first is the reason the function
    // looks the way it does; this asserts the second, which is what streaming
    // can lose.
    let many: Vec<CompoundEntry> = (0..200)
        .map(|n| CompoundEntry {
            compound_qid: Arc::from(format!("Q{n}")),
            ..full_entry()
        })
        .collect();

    let turtle = rdf_of(&many);
    for n in 0..200 {
        assert!(
            turtle.contains(&format!("wd:Q{n} ")),
            "row {n} is missing from a streamed export: the chunk boundary dropped it"
        );
    }
    assert_eq!(
        turtle.matches("@prefix wd:").count(),
        1,
        "the preamble is emitted once however many chunks it took"
    );
}

#[test]
fn a_result_set_with_no_rows_still_produces_a_valid_turtle_document() {
    // An empty export is a real outcome -- a search that matched nothing -- and
    // a zero-byte file is not a Turtle file. A parser asked to load it says so.
    let turtle = rdf_of(&[]);
    assert!(
        turtle.contains("@prefix"),
        "an empty result set must still declare its prefixes: {turtle:?}"
    );
}

#[test]
fn a_value_that_would_break_the_document_is_escaped() {
    // A quote in a compound name is the same hazard as in CSV, and Turtle is the
    // format where it is easiest to forget: the value goes inside a quoted
    // literal and a bare `"` ends it.
    let awkward = CompoundEntry {
        name: Arc::from(r#"He said "hello", loudly"#),
        ..full_entry()
    };
    let turtle = rdf_of(&[awkward]);

    // The label is a literal on the compound, so it is where an unescaped quote
    // would land. Asserted on that line rather than over the whole document: a
    // structural check over every line also fires on healthy ones, because every
    // literal in the file opens and closes with a quote.
    // Found by the value rather than by a predicate: `P225` is the taxon's name,
    // not the compound's, and guessing the predicate is how this assertion came
    // to be wrong the first time.
    let label_line = turtle
        .lines()
        .find(|line| line.contains("He said"))
        .unwrap_or_else(|| panic!("no line carries the name in:\n{turtle}"));

    assert!(
        label_line.contains(r#"\"hello\""#),
        "the embedded quotes must be escaped, not bare: {label_line:?}"
    );
    assert!(
        !label_line.contains(r#""hello""#),
        "a bare quote inside the literal would end it early: {label_line:?}"
    );
    // And the value is still there, escaped rather than dropped -- a parser
    // reading it gets back the text the user typed.
    assert!(
        label_line.contains("He said"),
        "the value must survive escaping: {label_line:?}"
    );
}

#[test]
fn write_jsonld_uses_supplied_and_live_rfc3339_timestamps() {
    let result = SearchResult {
        query: "SELECT ?c WHERE {}".into(),
        rows: vec![full_entry()],
        input_notes: Vec::new(),
        taxon: None,
        stats: None,
        truncated: false,
    };

    let mut pinned = Vec::new();
    write_jsonld_at(&mut pinned, &result, "2026-07-08T09:10:11Z").expect("jsonld");
    let doc: serde_json::Value = serde_json::from_slice(&pinned).expect("valid json");
    let root_keys: std::collections::BTreeSet<&str> = doc
        .as_object()
        .expect("root object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        root_keys,
        std::collections::BTreeSet::from(["@context", "@graph"]),
        "W3C JSON-LD 1.1 default graph must not carry sibling properties on the @graph object"
    );
    let graph = doc
        .get("@graph")
        .and_then(serde_json::Value::as_array)
        .expect("@graph array");
    assert_eq!(
        graph.len(),
        3,
        "ResultSet + LOTUS Dataset + 1 MolecularEntity"
    );
    assert_eq!(
        graph
            .get(2)
            .and_then(|node| node.get("@type"))
            .and_then(serde_json::Value::as_str),
        Some("MolecularEntity")
    );
    assert_eq!(
        doc.pointer("/@graph/0/datePublished")
            .and_then(serde_json::Value::as_str),
        Some("2026-07-08T09:10:11Z")
    );

    let mut live = Vec::new();
    write_jsonld(&mut live, &result).expect("jsonld");
    let live_doc: serde_json::Value = serde_json::from_slice(&live).expect("valid json");
    let stamp = live_doc
        .pointer("/@graph/0/datePublished")
        .and_then(serde_json::Value::as_str)
        .expect("datePublished string");
    lotus_model::utc::UtcDateTime::parse_rfc3339_utc(stamp).expect("RFC 3339 UTC timestamp");
}

#[test]
fn write_jsonld_deduplicates_molecular_entity_per_compound_and_merges_citations() {
    let row = |taxon: &str, doi: Option<&str>| CompoundEntry {
        compound_qid: Arc::from("Q60235"),
        name: Arc::from("caffeine"),
        inchikey: Some(Arc::from("RYYVLZVUVIJVGH-UHFFFAOYSA-N")),
        smiles: Some(Arc::from("CN1C=NC2=C1C(=O)N(C(=O)N2C)C")),
        taxon_qid: Arc::from(taxon),
        ref_doi: doi.map(Arc::from),
        ..CompoundEntry::default()
    };
    let result = SearchResult {
        query: "SELECT ?c WHERE {}".into(),
        rows: vec![
            row("Q10", Some("10.1000/first")),
            row("Q11", Some("10.1000/first")),
            row("Q12", Some("10.1000/second")),
        ],
        input_notes: Vec::new(),
        taxon: None,
        stats: None,
        truncated: false,
    };
    let mut out = Vec::new();
    write_jsonld_at(&mut out, &result, "2026-07-08T09:10:11Z").expect("jsonld");
    let doc: serde_json::Value = serde_json::from_slice(&out).expect("valid json");
    let graph = doc
        .get("@graph")
        .and_then(serde_json::Value::as_array)
        .expect("@graph array");
    assert_eq!(
        graph.len(),
        3,
        "ResultSet + LOTUS Dataset + 1 deduplicated MolecularEntity"
    );
    let entity = graph.get(2).expect("MolecularEntity node");
    let issues = lotus_jsonld::check(entity, lotus_jsonld::Profile::MolecularEntity);
    assert!(
        !issues
            .iter()
            .any(|i| i.severity == lotus_jsonld::Severity::Violation),
        "MolecularEntity must have zero violations: {issues:?}"
    );
    assert_eq!(
        entity.get("citation"),
        Some(&serde_json::json!([
            "https://doi.org/10.1000/first",
            "https://doi.org/10.1000/second"
        ])),
        "distinct citation DOIs must be preserved in first-seen order"
    );

    let single = SearchResult {
        rows: vec![row("Q10", Some("10.1000/only"))],
        ..result
    };
    let mut single_out = Vec::new();
    write_jsonld_at(&mut single_out, &single, "2026-07-08T09:10:11Z").expect("jsonld");
    let single_doc: serde_json::Value = serde_json::from_slice(&single_out).expect("valid json");
    assert_eq!(
        single_doc.pointer("/@graph/2/citation"),
        Some(&serde_json::json!("https://doi.org/10.1000/only")),
        "single citation DOI stays a JSON string"
    );
}

#[test]
fn delimited_and_table_outputs_match_exact_golden_bytes() {
    let row_one = CompoundEntry {
        compound_qid: Arc::from("Q10"),
        name: Arc::from("Acid \"alpha\", pure"),
        inchikey: Some(Arc::from("AAAAAAAAAAAAAA-BBBBBBBBBB-N")),
        smiles: Some(Arc::from("CCO")),
        smiles_isomeric: false,
        mass: Some(46.041_865),
        formula: Some(Arc::from("C2H6O")),
        taxon_qid: Arc::from("Q20"),
        taxon_name: Arc::from("Rosa\tcanina"),
        reference_qid: Arc::from("Q30"),
        reference_node: Arc::from(""),
        ref_title: Some(Arc::from("Line1\nLine2")),
        ref_doi: Some(Arc::from("10.1000/abc")),
        pub_year: Some(2020),
        statement: Some(Arc::from("Q10$11111111-1111-1111-1111-111111111111")),
    };
    let row_two = CompoundEntry {
        compound_qid: Arc::from("Q11"),
        name: Arc::from("Simple"),
        inchikey: None,
        smiles: None,
        smiles_isomeric: false,
        mass: None,
        formula: None,
        taxon_qid: Arc::from("Q21"),
        taxon_name: Arc::from("Gentiana lutea"),
        reference_qid: Arc::from("Q31"),
        reference_node: Arc::from(""),
        ref_title: None,
        ref_doi: None,
        pub_year: None,
        statement: None,
    };
    let rows = [row_one, row_two];

    let csv = render(|o, r| write_delimited(o, r, b','), &rows);
    assert_eq!(
        csv,
        concat!(
            "compound_qid,compound_name,inchikey,smiles,mass,formula,taxon_qid,taxon_name,reference_qid,reference_title,reference_doi,pub_year\n",
            "Q10,\"Acid \"\"alpha\"\", pure\",AAAAAAAAAAAAAA-BBBBBBBBBB-N,CCO,46.041865,C2H6O,Q20,Rosa\tcanina,Q30,\"Line1\nLine2\",10.1000/abc,2020\n",
            "Q11,Simple,,,,,Q21,Gentiana lutea,Q31,,,\n"
        ),
        "exact CSV bytes changed"
    );

    let tsv = render(|o, r| write_delimited(o, r, b'\t'), &rows);
    assert_eq!(
        tsv,
        concat!(
            "compound_qid\tcompound_name\tinchikey\tsmiles\tmass\tformula\ttaxon_qid\ttaxon_name\treference_qid\treference_title\treference_doi\tpub_year\n",
            "Q10\t\"Acid \"\"alpha\"\", pure\"\tAAAAAAAAAAAAAA-BBBBBBBBBB-N\tCCO\t46.041865\tC2H6O\tQ20\t\"Rosa\tcanina\"\tQ30\t\"Line1\nLine2\"\t10.1000/abc\t2020\n",
            "Q11\tSimple\t\t\t\t\tQ21\tGentiana lutea\tQ31\t\t\t\n"
        ),
        "exact TSV bytes changed"
    );

    let table = render(
        write_table,
        std::slice::from_ref(rows.get(1).expect("row two")),
    );
    assert_eq!(
        table,
        concat!(
            "compound_qid  compound_name  formula  mass  taxon_name      reference_doi  pub_year  inchikey  reference_title  statement\n",
            "Q11           Simple                        Gentiana lutea\n",
            "\n",
            "1 row(s)\n"
        ),
        "exact aligned table bytes changed"
    );
}

#[test]
fn candidates_are_one_row_per_compound_with_the_mz_of_each_ion() {
    let caffeine = |taxon: &str, reference: &str| CompoundEntry {
        compound_qid: Arc::from("Q60235"),
        name: Arc::from("caffeine"),
        formula: Some(Arc::from("C8H10N4O2")),
        mass: Some(194.080_376),
        taxon_qid: Arc::from(taxon),
        reference_qid: Arc::from(reference),
        ..CompoundEntry::default()
    };
    let unmeasured = CompoundEntry {
        compound_qid: Arc::from("Q1"),
        name: Arc::from("no mass"),
        ..CompoundEntry::default()
    };
    let rows = [
        caffeine("Q10", "Q100"),
        caffeine("Q11", "Q100"),
        caffeine("Q10", "Q101"),
        unmeasured,
    ];
    let text = render(write_candidates, &rows);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "a header and two compounds: {text}");
    let header = lines.first().expect("a header");
    assert!(header.contains("mz [M+H]+"), "{header}");
    assert!(header.contains("mz [M-H]-"), "{header}");

    let row = lines
        .iter()
        .find(|line| line.starts_with("Q60235,"))
        .expect("caffeine is a row");
    let cells: Vec<&str> = row.split(',').collect();
    assert_eq!(
        cells.get(6..8),
        Some(&["2", "2"][..]),
        "two taxa, two references: {row}"
    );
    // [M+H]+ of caffeine is 195.0877 (mass + 1.007276).
    assert!(row.contains("195.08765"), "{row}");

    let empty = lines
        .iter()
        .find(|line| line.starts_with("Q1,"))
        .expect("a compound without a mass is kept");
    assert!(empty.ends_with(",,"), "{empty}");
}

#[test]
fn candidates_omit_non_finite_and_negative_mz_values() {
    let rows = [
        CompoundEntry {
            compound_qid: Arc::from("Q10"),
            name: Arc::from("tiny"),
            mass: Some(0.5),
            ..CompoundEntry::default()
        },
        CompoundEntry {
            compound_qid: Arc::from("Q11"),
            name: Arc::from("nan"),
            mass: Some(f64::NAN),
            ..CompoundEntry::default()
        },
    ];
    let text = render(write_candidates, &rows);
    let tiny = text
        .lines()
        .find(|line| line.starts_with("Q10,"))
        .expect("tiny row");
    assert!(
        !tiny.contains(",-"),
        "candidates must never emit negative m/z: {tiny}"
    );
    let nan = text
        .lines()
        .find(|line| line.starts_with("Q11,"))
        .expect("nan row");
    assert!(
        !nan.contains("NaN") && !nan.contains("inf"),
        "candidates must never emit NaN/inf m/z: {nan}"
    );
}

#[test]
fn candidates_omit_zero_mass_and_zero_adduct_mz_cells() {
    let zero_mh_mass = lotus_model::Adduct::named("[M-H]-")
        .expect("[M-H]- adduct exists")
        .neutral_mass(0.0);
    let rows = [
        CompoundEntry {
            compound_qid: Arc::from("Q20"),
            name: Arc::from("zero-mass"),
            mass: Some(0.0),
            ..CompoundEntry::default()
        },
        CompoundEntry {
            compound_qid: Arc::from("Q21"),
            name: Arc::from("zero-mz"),
            mass: Some(zero_mh_mass),
            ..CompoundEntry::default()
        },
    ];
    let text = render(write_candidates, &rows);
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().expect("header").split(',').collect();
    let mh_idx = header
        .iter()
        .position(|h| *h == "mz [M-H]-")
        .expect("mz [M-H]- column");
    let first_adduct_idx = header
        .iter()
        .position(|h| h.starts_with("mz "))
        .expect("first adduct column");
    let zero_mass: Vec<&str> = text
        .lines()
        .find(|line| line.starts_with("Q20,"))
        .expect("Q20 row")
        .split(',')
        .collect();
    assert!(
        zero_mass
            .get(first_adduct_idx..)
            .expect("adduct columns")
            .iter()
            .all(|cell| cell.is_empty()),
        "zero mass must emit no adduct m/z cells: {zero_mass:?}"
    );
    let zero_mz: Vec<&str> = text
        .lines()
        .find(|line| line.starts_with("Q21,"))
        .expect("Q21 row")
        .split(',')
        .collect();
    assert_eq!(
        zero_mz.get(mh_idx).copied(),
        Some(""),
        "exact zero adduct m/z must be omitted: {zero_mz:?}"
    );
}

/// Berberine, as Wikidata holds it: `P274` carries the charge and `P2067` is
/// the mass of the cation itself.
#[test]
fn candidates_give_a_cation_only_its_own_mz() {
    let by_formula = CompoundEntry {
        compound_qid: Arc::from("Q176525"),
        name: Arc::from("berberine"),
        formula: Some(Arc::from("C20H18NO4⁺")),
        mass: Some(336.123_034_476),
        ..CompoundEntry::default()
    };
    let by_smiles = CompoundEntry {
        formula: Some(Arc::from("C20H18NO4")),
        smiles: Some(Arc::from("COc1ccc2cc3-c4cc5OCOc5cc4CC[n+]3cc2c1OC")),
        ..by_formula.clone()
    };
    for berberine in [by_formula, by_smiles] {
        let text = render(write_candidates, &[berberine]);
        let mut lines = text.lines().map(|line| line.split(',').collect::<Vec<_>>());
        let header = lines.next().expect("a header");
        let row = lines.next().expect("berberine is a row");
        let ions: Vec<(&str, &str)> = header
            .into_iter()
            .zip(row)
            .filter(|(column, cell)| column.starts_with("mz ") && !cell.is_empty())
            .collect();
        assert_eq!(ions, [("mz [M]+", "336.12303")], "{text}");
    }
}
