// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Splitting a response body into records without assembling it.
//!
//! The property under test throughout is that **a record is a record regardless
//! of where the chunks fall**. Every case below is a payload fed one byte at a
//! time as well as in one piece, because a splitter that is correct only when the
//! transport happens to align is not correct.

// The panic lints keep library code free of panics on external input. A test
// that fails on a bad fixture is reporting, not panicking.
#![allow(unused_crate_dependencies, clippy::expect_used, clippy::panic)]

use lotus_query::{CsvColumnarReader, CsvSplitter, parse_compounds_columnar};

fn split_in_one_go(payload: &[u8]) -> Vec<Vec<Vec<u8>>> {
    let mut splitter = CsvSplitter::new();
    let mut out = Vec::new();
    splitter.feed(payload, &mut out);
    out
}

/// Split `payload` one byte at a time, which is the worst case a chunk boundary
/// can produce.
fn split_one_byte_at_a_time(payload: &[u8]) -> Vec<Vec<Vec<u8>>> {
    let mut splitter = CsvSplitter::new();
    let mut out = Vec::new();
    for byte in payload {
        splitter.feed(std::slice::from_ref(byte), &mut out);
    }
    out
}

fn as_strings(records: &[Vec<Vec<u8>>]) -> Vec<Vec<String>> {
    records
        .iter()
        .map(|record| {
            record
                .iter()
                .map(|f| String::from_utf8_lossy(f).into_owned())
                .collect()
        })
        .collect()
}

fn assert_splits_the_same_way(payload: &[u8]) {
    assert_eq!(
        as_strings(&split_in_one_go(payload)),
        as_strings(&split_one_byte_at_a_time(payload)),
        "the split must not depend on where the chunk boundaries fall:\n{}",
        String::from_utf8_lossy(payload)
    );
}

#[test]
fn a_simple_payload_splits_into_records_and_fields() {
    assert_eq!(
        as_strings(&split_in_one_go(b"a,b\nc,d\n")),
        vec![vec!["a", "b"], vec!["c", "d"]]
    );
}

#[test]
fn a_quoted_field_keeps_its_delimiters() {
    // Reference titles contain commas and quotes. A splitter that does not honour
    // quoting shifts every column to the right of the title.
    let payload = b"Q1,\"a, b\",Q3\nQ4,\"say \"\"hi\"\"\",Q6\n";

    assert_eq!(
        as_strings(&split_in_one_go(payload)),
        vec![vec!["Q1", "a, b", "Q3"], vec!["Q4", r#"say "hi""#, "Q6"],]
    );
    assert_splits_the_same_way(payload);
}

#[test]
fn a_newline_inside_a_quoted_field_is_not_a_record_boundary() {
    let payload = b"Q1,\"line one\nline two\",Q3\n";

    assert_eq!(
        as_strings(&split_in_one_go(payload)),
        vec![vec!["Q1", "line one\nline two", "Q3"]]
    );
    assert_splits_the_same_way(payload);
}

#[test]
fn a_quote_split_across_two_chunks_is_still_a_quote() {
    let mut splitter = CsvSplitter::new();
    let mut out = Vec::new();

    splitter.feed(b"Q1,\"say ", &mut out);
    assert!(out.is_empty(), "the record is not finished");
    splitter.feed(b"\"", &mut out);
    assert!(
        out.is_empty(),
        "one quote is ambiguous: it is either an escape or the end of the field"
    );
    splitter.feed(b"\" still\",Q3\n", &mut out);

    assert_eq!(
        as_strings(&out),
        vec![vec!["Q1", r#"say " still"#, "Q3"]],
        "the escaped quote survived the boundary"
    );
}

#[test]
fn a_payload_ending_inside_a_quote_still_yields_its_record() {
    // An unterminated quote is *reported*, not tolerated. This used to be flushed as if
    // it were a complete row, which is how a response that died mid-body came back as a
    // shorter result set rather than as an error.
    let mut splitter = CsvSplitter::new();
    let mut out = Vec::new();
    splitter.feed(b"Q1,\"unterminated", &mut out);

    assert!(out.is_empty(), "the record is genuinely incomplete");

    let truncated = splitter.end_of_input(&mut out);
    assert!(
        truncated,
        "ending inside a quoted field must be reported as truncation"
    );
    // The bytes are still flushed, because the flag is what the caller acts on.
    assert_eq!(as_strings(&out), vec![vec!["Q1", "unterminated"]]);
}

#[test]
fn a_final_row_without_a_trailing_newline_is_not_truncation() {
    // The other half of the contract, and the reason truncation is only detectable
    // inside a quote: CSV lets the last record omit its terminator, so a body ending on
    // a complete row is indistinguishable from a body cut between fields -- and treating
    // it as truncated would reject well-formed responses from an endpoint that
    // omits the trailing newline.
    let mut splitter = CsvSplitter::new();
    let mut out = Vec::new();
    splitter.feed(b"Q1,name\nQ2,other", &mut out);

    assert!(
        !splitter.end_of_input(&mut out),
        "a clean ending is not truncation"
    );
    assert_eq!(
        as_strings(&out),
        vec![vec!["Q1", "name"], vec!["Q2", "other"]]
    );
}

#[test]
fn a_quoted_final_field_is_not_truncation() {
    // A body ending on the closing quote of a quoted field leaves the quote pending, and
    // a pending quote is not an open one.
    let mut splitter = CsvSplitter::new();
    let mut out = Vec::new();
    splitter.feed(b"Q1,\"a name\"", &mut out);

    assert!(
        !splitter.end_of_input(&mut out),
        "a closed quoted field is a complete row"
    );
}

#[test]
fn carriage_returns_do_not_end_up_in_the_last_field() {
    assert_eq!(
        as_strings(&split_in_one_go(b"a,b\r\nc,d\r\n")),
        vec![vec!["a", "b"], vec!["c", "d"]]
    );
    assert_splits_the_same_way(b"a,b\r\nc,d\r\n");
}

#[test]
fn an_empty_field_is_a_field_not_a_missing_one() {
    assert_eq!(
        as_strings(&split_in_one_go(b"a,,c\n")),
        vec![vec!["a", "", "c"]]
    );
    assert_splits_the_same_way(b"a,,c\n");
}

#[test]
fn a_utf8_character_split_across_chunks_is_not_corrupted() {
    // The splitter matches only ASCII delimiters and copies everything else
    // through, so a multi-byte character is reassembled by the record, not by
    // the chunk boundary.
    let payload = "a,café,z\n".as_bytes();

    assert_eq!(
        as_strings(&split_in_one_go(payload)),
        vec![vec!["a", "café", "z"]]
    );
    assert_splits_the_same_way(payload);
}

#[test]
fn the_splitter_reports_whether_it_is_mid_record() {
    let mut splitter = CsvSplitter::new();
    let mut out = Vec::new();

    splitter.feed(b"a,b\n", &mut out);
    assert!(
        !splitter.is_mid_record(),
        "a finished record leaves nothing pending"
    );

    splitter.feed(b"c,d", &mut out);
    assert!(splitter.is_mid_record());
}

const HEADER: &str = "compound,compoundLabel,compound_inchikey,compound_mass,compound_formula,taxon,taxon_name,ref_qid,statement\n";

#[test]
fn a_whole_payload_becomes_a_columnar_set_with_exact_counts() {
    let payload = format!(
        "{HEADER}\
         Q1,first,,120.5,C2H6O,Q10,Homo,Q100,http://www.wikidata.org/entity/statement/Q1-0D8245CF-C1C0-45AA-8994-6BEBFF6B15EE\n\
         Q2,second,,300,C6H12O6,Q10,Homo,Q100,\n\
         Q1,first,,120.5,C2H6O,Q10,Homo,Q100,\n"
    );
    let set = parse_compounds_columnar(payload.as_bytes()).expect("the payload is well formed");
    let stats = set.stats();

    assert_eq!(stats.n_entries, 3, "every row is kept, duplicates included");
    assert_eq!(
        stats.n_entries_unique, 2,
        "the first and third rows are the same triple"
    );
    assert_eq!(stats.n_compounds, 2);
    assert_eq!(stats.n_taxa, 1);
    assert_eq!(stats.n_references, 1);
}

#[cfg(not(miri))]
#[test]
fn streaming_a_payload_in_arbitrary_chunks_gives_the_same_set() {
    let payload = format!(
        "{HEADER}\
         Q1,\"first, compound\",ABCDEF-1,120.5,C2H6O,Q10,\"Homo, sapiens\",Q100,http://www.wikidata.org/entity/statement/Q1-0D8245CF-C1C0-45AA-8994-6BEBFF6B15EE\n\
         Q2,second,ZZZZZZ-2,300,C6H12O6,Q11,Plant,Q200,\n"
    );
    let whole = parse_compounds_columnar(payload.as_bytes()).expect("whole payload parses");

    // Every chunk size, from one byte upwards, must land on the same set. The
    // sizes that matter are the ones that split a quote, a comma and a multi-byte
    // character.
    for size in 1..=payload.len() {
        let mut reader = CsvColumnarReader::new();
        let bytes = payload.as_bytes();
        for chunk in bytes.chunks(size) {
            reader
                .feed(chunk)
                .expect("every chunk size is a valid split");
        }
        let streamed = reader.finish().expect("the stream finishes");

        assert_eq!(
            streamed.stats(),
            whole.stats(),
            "chunk size {size} changed the counts"
        );
        assert_eq!(
            streamed.entry(0),
            whole.entry(0),
            "chunk size {size} changed row 0"
        );
        assert_eq!(
            streamed.entry(1),
            whole.entry(1),
            "chunk size {size} changed row 1"
        );
    }
}

#[test]
fn the_reader_reports_progress_and_the_header_it_saw() {
    let payload = format!("{HEADER}Q1,first,,120.5,C2H6O,Q10,Homo,Q100,\n");
    let mut reader = CsvColumnarReader::new();

    assert_eq!(reader.row_count(), 0);
    reader
        .feed(payload.as_bytes())
        .expect("the payload is well formed");

    assert_eq!(reader.row_count(), 1);
    assert_eq!(reader.byte_count(), payload.len());
    assert_eq!(
        reader.header().map(<[String]>::len),
        Some(9),
        "the header names every column the query selects"
    );
}

#[test]
fn a_payload_with_no_header_is_refused_rather_than_read_as_empty() {
    // Every column would resolve to absent and the set would come back empty
    // with no rows in it, which is indistinguishable from a search that found
    // nothing. That is a wrong answer the reader cannot see is wrong.
    let error = parse_compounds_columnar(&b"Q1,first\n"[..]).expect_err("a header is required");

    assert!(
        error.to_string().contains("expected columns"),
        "the error should say what was missing: {error}"
    );
}

#[test]
fn a_row_shorter_than_its_header_reads_as_missing_trailing_columns() {
    // The forgiving contract the row-at-a-time parser has: a payload that reads
    // but has the wrong shape degrades to fewer columns rather than failing.
    let payload = format!("{HEADER}Q1,only-a-name\n");
    let set = parse_compounds_columnar(payload.as_bytes()).expect("a short row is not an error");

    assert_eq!(set.row_count(), 1);
    assert_eq!(set.compound_qid_text(0).as_deref(), Some("Q1"));
    assert_eq!(set.taxon_qid(0), None);
    assert_eq!(set.stats().n_taxa, 0);
}

#[test]
fn a_row_with_no_compound_is_dropped() {
    let payload = format!("{HEADER},nameless,,,,,,\nQ1,first,,,,Q10,Homo,Q100,\n");
    let set = parse_compounds_columnar(payload.as_bytes()).expect("the payload is well formed");

    assert_eq!(set.row_count(), 1, "a row with no compound cannot be shown");
}

#[test]
fn a_bare_integer_qid_is_read_as_a_qid() {
    // The query projects QIDs as `xsd:integer(STRAFTER(STR(?x), "Q"))`, so a real
    // response holds `16521` where the item is Q16521.
    let payload = format!("{HEADER}16521,first,,,,16521,Homo,100,\n");
    let set = parse_compounds_columnar(payload.as_bytes()).expect("the payload is well formed");

    assert_eq!(
        set.compound_qid_text(0).as_deref(),
        Some("Q16521"),
        "a bare integer is projected back as the QID it stands for"
    );
    assert_eq!(set.taxon_qid_text(0).as_deref(), Some("Q16521"));
}

#[test]
fn the_isomeric_smiles_wins_over_the_connection_table() {
    let header = "compound,compound_smiles_iso,compound_smiles_conn\n";
    let payload = format!("{header}Q1,C/C=C/C,CC=CC\nQ2,,CCC\n");

    let mut reader = CsvColumnarReader::new();
    reader
        .feed(payload.as_bytes())
        .expect("the payload is well formed");
    let set = reader.finish().expect("the stream finishes");

    assert_eq!(
        set.entry(0).and_then(|e| e.smiles.map(|s| s.to_string())),
        Some("C/C=C/C".to_string()),
    );
    assert_eq!(
        set.entry(1).and_then(|e| e.smiles.map(|s| s.to_string())),
        Some("CCC".to_string()),
        "a compound with only the connection-table SMILES still has one"
    );
}

/// A header naming exactly **one** known column is enough.
///
/// The reader refuses a payload whose header resolves to nothing, because a query and parser
/// that have drifted apart otherwise produce an empty set reading as "found nothing". The check
/// is `any` of the four identity columns, not `all`: a response carrying only taxa, or only
/// references, is a real shape -- what a projection with no compound column hands back -- and
/// refusing it would refuse a partial answer rather than an unrecognisable one.
///
/// Two headers rather than one, because `taxon` and `ref_qid` sit at different positions in
/// the `||` chain and a single-column case pins only the position it happens to occupy.
/// Mutation testing found both: `||` weakened to `&&` survives a header naming only
/// `compound`.
#[test]
fn a_header_naming_one_known_column_is_enough_to_parse() {
    for header in ["taxon", "ref_qid", "statement_id", "ref_node", "compound"] {
        let payload = format!("{header}\nQ1\n");
        // The property is that the header is *recognised*, not that the row
        // survives: a row with no compound is dropped by a separate rule, so only
        // the `compound` case carries one through.
        parse_compounds_columnar(payload.as_bytes())
            .unwrap_or_else(|e| panic!("a `{header}`-only header must parse, not be refused: {e}"));
    }

    let set = parse_compounds_columnar(&b"compound\nQ1\n"[..])
        .expect("a compound-only header is a well formed payload");
    assert_eq!(
        set.row_count(),
        1,
        "a compound-only header must yield its row"
    );
}

/// A header naming no known column is still refused.
///
/// The other half of the same `any`: a payload that resolves to none of the four
/// is the drift case, and the two tests together are what make the `||` chain
/// mean "any of these" rather than something looser or tighter.
#[test]
fn a_header_naming_no_known_column_is_refused() {
    let error = parse_compounds_columnar(&b"compoundLabel,compound_mass\nQuercetin,180.16\n"[..])
        .expect_err("no identity column is present");

    assert!(
        error.to_string().contains("expected columns"),
        "the error should say what was missing: {error}"
    );
}

/// Each of the three things that make a record unfinished is enough on its own.
///
/// One input per disjunct, each with the other two false: a field already closed
/// (`a,`), bytes of an open field (`a`), and a quote whose meaning waits for the
/// next byte (`""`, an empty quoted field that may yet turn out to be `"""`).
#[test]
fn any_one_unfinished_part_makes_the_splitter_mid_record() {
    for partial in [&b"a,"[..], b"a", b"\"\""] {
        let mut splitter = CsvSplitter::new();
        let mut out = Vec::new();
        splitter.feed(partial, &mut out);
        assert!(out.is_empty(), "{partial:?} completes no record");
        assert!(
            splitter.is_mid_record(),
            "{partial:?} leaves a record unfinished"
        );
    }
}

/// A quote that does not open its field is a literal character.
///
/// Read as an opening quote, it would swallow the rest of the payload into one
/// field, and the comma and newline after it would stop being delimiters.
#[test]
fn a_quote_in_the_middle_of_a_field_is_kept_as_a_character() {
    let payload = b"a\"b,c\nd,e\n";
    assert_eq!(
        as_strings(&split_in_one_go(payload)),
        vec![vec!["a\"b", "c"], vec!["d", "e"]]
    );
    assert_splits_the_same_way(payload);
}

/// The notice `QLever` appends to a body it could not finish, as captured from
/// `qlever.dev`.
const TRUNCATION_NOTICE: &str = "!!!!>># An error has occurred while exporting the query result. \
Unfortunately due to limitations in the HTTP 1.1 protocol, there is no better way to report \
this than to append it to the incomplete result. The error message was:\n\
Operation timed out.\n";

/// A body ending in the truncation notice is refused, naming the endpoint's reason.
///
/// Fed whole and a byte at a time, with enough rows ahead of the notice that the
/// kept tail has had to drop its oldest bytes: the notice must be found however
/// the body arrived.
#[test]
fn a_body_ending_in_the_truncation_notice_is_refused_with_its_reason() {
    let rows = "Q1,first,,120.5,C2H6O,Q10,Homo,Q100,\n".repeat(40);
    let body = format!("{HEADER}{rows}{TRUNCATION_NOTICE}");
    assert!(body.len() > 1024, "the body outgrows the kept tail");
    let expected = "the endpoint stopped sending before the result was complete, so these \
                    rows are only part of the answer and are not being reported as if they \
                    were all of it (the endpoint said: Operation timed out); re-run the \
                    search, or narrow it";

    let whole = parse_compounds_columnar(body.as_bytes()).expect_err("the body was cut short");
    assert_eq!(whole.message(), expected);

    let mut reader = CsvColumnarReader::new();
    for byte in body.as_bytes() {
        reader
            .feed(std::slice::from_ref(byte))
            .expect("every byte decodes");
    }
    let bytewise = reader.finish().expect_err("the body was cut short");
    assert_eq!(bytewise.message(), expected);
}

/// The same rows without the notice are a complete answer.
#[test]
fn a_body_without_the_truncation_notice_is_accepted() {
    let body = format!("{HEADER}Q1,first,,120.5,C2H6O,Q10,Homo,Q100,\n");
    let set = parse_compounds_columnar(body.as_bytes()).expect("the body is complete");
    assert_eq!(set.row_count(), 1);
}

/// When `QLever` times out inside a quoted field (such as a compound label or
/// reference title), the opening `"` is never closed before the `!!!!>>#`
/// truncation notice is appended. The reader must still report the endpoint's
/// truncation reason rather than masking it with the generic incomplete-row
/// message.
#[test]
fn a_body_cut_inside_a_quoted_field_with_the_truncation_notice_reports_the_endpoint_reason() {
    let body = format!("{HEADER}Q1,\"unclosed quoted label\n {TRUNCATION_NOTICE}");
    let expected = "the endpoint stopped sending before the result was complete, so these \
                    rows are only part of the answer and are not being reported as if they \
                    were all of it (the endpoint said: Operation timed out); re-run the \
                    search, or narrow it";

    let whole = parse_compounds_columnar(body.as_bytes()).expect_err("the body was cut short");
    assert_eq!(whole.message(), expected);
}

#[test]
fn enrichment_streams_seed_and_capture_extra_entities() {
    let full_reader = {
        let mut r = CsvColumnarReader::new();
        r.feed(format!("{HEADER}Q1,first,,120.5,C2H6O,Q10,Homo,Q100,\n").as_bytes())
            .expect("feed full");
        r
    };
    assert!(!full_reader.needs_enrichment());

    let mut first = CsvColumnarReader::new();
    first
        .feed(b"compound,taxon,taxon_name,ref_qid\n1,10,Plantae,100\n")
        .expect("feed first occurrences");
    assert!(first.needs_enrichment());
    assert!(first.take_extra_entities().is_none());

    first.next_enrichment_stream().expect("switch to enrich");
    first
        .feed(
            b"compound,compoundLabel,compound_inchikey,compound_smiles_iso,compound_mass,compound_formula,ref_qid,ref_title,ref_doi,ref_year\n\
              1,Plant Compound,KEY-1,C,16,CH4,,,,\n\
              2,Fungi Compound,KEY-2,CC,30,C2H6,,,,\n\
              ,,,,,,100,Plant Paper,10.1000/p1,2020\n\
              ,,,,,,200,Fungi Paper,10.1000/f1,2022\n",
        )
        .expect("feed global dictionary");
    let extra = first
        .take_extra_entities()
        .expect("non-occurring Fungi entities captured in extra set");
    let first_set = first.finish().expect("finish first set");
    assert_eq!(first_set.compound_label(0), Some("Plant Compound"));
    assert_eq!(first_set.reference_title(0), Some("Plant Paper"));

    let mut second = CsvColumnarReader::new();
    second
        .feed(b"compound,taxon,taxon_name,ref_qid\n2,20,Fungi,200\n3,30,Algae,300\n")
        .expect("feed second occurrences");
    second.seed_from(&first_set);
    second.seed_from(&extra);

    assert_eq!(second.compound_qids().collect::<Vec<_>>(), vec![3]);
    assert_eq!(second.reference_qids().collect::<Vec<_>>(), vec![300]);
}

/// A byte-order mark is not part of the first column's name. Read as one, the
/// `compound` column went unrecognised and every row was dropped for lacking a
/// compound, with no error: an empty result for a full payload.
#[test]
fn a_byte_order_mark_before_the_header_keeps_every_row() {
    let set = lotus_query::parse_compounds_columnar(&b"\xEF\xBB\xBFcompound,taxon\nQ1,Q2\n"[..])
        .expect("the payload parses");
    assert_eq!(set.row_count(), 1);
}

#[test]
fn bom_only_payload_parses_as_empty_result_set() {
    let (entries, _stats, truncated) =
        lotus_query::parse_compounds_csv_capped(b"\xEF\xBB\xBF  \n", 10)
            .expect("BOM-only is empty");
    assert_eq!(entries, []);
    assert!(!truncated);
}

#[test]
fn invalid_utf8_in_header_or_data_rows_returns_parse_error() {
    let mut bad_header = CsvColumnarReader::new();
    let header_err = bad_header
        .feed(b"compound\xFF,taxon\nQ1,Q2\n")
        .expect_err("invalid UTF-8 in header must error");
    assert!(
        header_err.to_string().contains("header"),
        "header UTF-8 error must identify header, got: {header_err}"
    );

    let mut bad_row = CsvColumnarReader::new();
    let row_err = bad_row
        .feed(b"compound,compoundLabel\nQ1,bad\xFFlabel\n")
        .expect_err("invalid UTF-8 in data row must error");
    assert!(
        row_err.to_string().contains("payload"),
        "payload UTF-8 error must identify payload, got: {row_err}"
    );
}

#[test]
fn flush_stream_flushes_trailing_row_without_newline_and_is_idempotent() {
    let mut reader = CsvColumnarReader::new();
    reader
        .feed(b"compound,taxon,taxon_name,ref_qid\n1,10,Plantae,100")
        .expect("feed occurrence without trailing newline");
    assert_eq!(
        reader.row_count(),
        0,
        "row without trailing newline stays buffered until flush_stream"
    );

    reader.flush_stream().expect("flush_stream succeeds");
    assert_eq!(
        reader.row_count(),
        1,
        "flush_stream must materialize the trailing occurrence row"
    );
    assert_eq!(
        reader.compound_qids().collect::<Vec<_>>(),
        vec![1],
        "compound_qids must include the flushed trailing row"
    );
    assert_eq!(
        reader.reference_qids().collect::<Vec<_>>(),
        vec![100],
        "reference_qids must include the flushed trailing row"
    );

    reader
        .flush_stream()
        .expect("second flush_stream must be idempotent");
    let set = reader.finish().expect("finish succeeds after flush_stream");
    assert_eq!(
        set.row_count(),
        1,
        "finish must retain the single flushed row without duplicating it"
    );
}

/// The public check a caller runs on the tail it held back.
#[test]
fn the_held_back_tail_names_the_endpoint_reason() {
    assert_eq!(lotus_query::truncation_notice(b"Q1,a\n"), None);
    assert_eq!(
        lotus_query::truncation_notice(b"Q1,a\n!!!!>>#\nOperation timed out.\n"),
        Some("Operation timed out")
    );
    assert_eq!(
        lotus_query::truncation_notice(b"Q1,a\n!!!!>>#\nsomething else\n"),
        Some("the endpoint truncated the response")
    );
}

#[test]
fn flush_stream_persists_unclosed_quote_error_until_next_feed() {
    let mut reader = CsvColumnarReader::new();
    reader
        .feed(b"compound,compoundLabel\nQ1,\"unterminated")
        .expect("feed incomplete quoted field");

    let first = reader
        .flush_stream()
        .expect_err("first flush_stream must reject unclosed quote");
    let second = reader
        .flush_stream()
        .expect_err("second flush_stream must still reject unclosed quote");
    assert_eq!(first.message(), second.message());
}
