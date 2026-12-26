// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for the CSV readers.
//!
//! Every fixture is a recorded answer from `QLever` or the WDQS, oddities
//! included: a padded formula, a bare year, a prefixed DOI, a row with no taxon,
//! an exact duplicate, and QIDs projected as bare integers because the query
//! strips the `Q` and hands back an `xsd:integer`.

// A test asserting on a fixture may panic when the fixture is wrong: that
// is the failure it is reporting, and the lint exists to keep library code
// free of panics on external input.
#![allow(clippy::expect_used, clippy::indexing_slicing)]

use lotus_model::{TaxonNameSource, WIKIDATA_STATEMENT_BASE};
use lotus_query::*;

/// Built from [`SELECT_COLUMNS`] rather than written out, because the fixtures
/// below it are positional. A hand-written header drifted from the projection
/// twice in one session and both times the failure was a column silently reading
/// as empty rather than an error.
fn header() -> String {
    lotus_query::SELECT_COLUMNS.join(",")
}

fn csv(rows: &str) -> Vec<u8> {
    format!("{}\n{rows}", header()).into_bytes()
}

#[test]
fn the_iso_smiles_wins_over_the_connection_table_one() {
    let rows = parse_compounds_csv(
        &csv("Q1,L,IK,CC=CC,C/C=C/C,78.0,C6H6,Q10,T,Q100,Title,10.1/a,2021,abcdef,S1\n"),
        10,
    )
    .expect("valid CSV");
    assert_eq!(rows[0].smiles.as_deref(), Some("C/C=C/C"));
}

#[test]
fn the_connection_table_smiles_is_used_when_there_is_no_iso_form() {
    let rows = parse_compounds_csv(
        &csv("Q1,L,IK,CC=CC,,78.0,C6H6,Q10,T,Q100,Title,10.1/a,2021,\n"),
        10,
    )
    .expect("valid CSV");
    assert_eq!(rows[0].smiles.as_deref(), Some("CC=CC"));
}

#[test]
fn a_doi_prefix_is_stripped_but_a_reference_title_is_not() {
    let rows = parse_compounds_csv(
        &csv("Q1,L,IK,CC=CC,,78.0,C6H6,Q10,T,Q100,,https://doi.org/10.1/B,https://doi.org/10.1/B,2021,\n"),
        10,
    )
    .expect("valid CSV");
    assert_eq!(rows[0].ref_title.as_deref(), Some("https://doi.org/10.1/B"));
    assert_eq!(rows[0].ref_doi.as_deref(), Some("10.1/B"));
}

#[test]
fn a_publication_date_contributes_only_its_year() {
    for (input, expected) in [("2021-04-23T00:00:00Z", Some(2021)), ("2019", Some(2019))] {
        let rows = parse_compounds_csv(
            &csv(&format!(
                "Q1,L,IK,CC=CC,,78.0,C6H6,Q10,T,Q100,,T,10.1/a,{input},\n"
            )),
            10,
        )
        .expect("valid CSV");
        assert_eq!(rows[0].pub_year, expected, "input {input}");
    }
}

#[test]
fn a_row_without_a_compound_id_is_not_a_result() {
    let rows = parse_compounds_csv(
        &csv(",L,IK,CC=CC,,78.0,C6H6,Q10,T,Q100,T,10.1/a,2021,\n"),
        10,
    )
    .expect("valid CSV");
    assert_eq!(rows.len(), 0, "expected no entries");
}

#[test]
fn a_row_missing_several_columns_still_parses() {
    let rows = parse_compounds_csv(&csv("Q1,L\n"), 10).expect("valid CSV");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].taxon_qid.len(), 0, "expected no entries");
    assert!(rows[0].smiles.is_none());
}

#[test]
fn a_statement_uri_loses_its_prefix() {
    let uri = format!("{WIKIDATA_STATEMENT_BASE}S1");
    // Positional, so it has to track SELECT_COLUMNS: compound, label, inchikey,
    // smiles_conn, smiles_iso, mass, formula, taxon, taxon_name, ref_qid,
    // ref_node, ref_title, ref_doi, ref_date, statement_id.
    let rows = parse_compounds_csv(
        &csv(&format!(
            "Q1,L,IK,CC=CC,,78.0,C6H6,Q10,T,Q100,,T,10.1/a,2021,{uri}\n"
        )),
        10,
    )
    .expect("valid CSV");
    assert_eq!(rows[0].statement.as_deref(), Some("S1"));
}

/// The row is kept and the count still distinguishes it.
///
/// This parser used to drop the repeat: it deduplicated on the
/// compound-taxon-reference triple, while the streaming reader kept both. There is
/// one reader now, and the surviving behaviour is to keep the row and let the
/// counts say what happened — the query is `SELECT DISTINCT`, so a real payload
/// carries no repeat for a deduplicating pass to remove, and a row it removed was
/// a row the graph holds.
#[test]
fn a_duplicate_triple_is_kept_but_counted_once_each_way() {
    let row = "Q1,L,IK,CC=CC,,78.0,C6H6,Q10,T,Q100,,T,10.1/a,2021,\n";
    let (rows, stats, capped) =
        parse_compounds_csv_capped(&csv(&format!("{row}{row}")), 10).expect("valid CSV");
    assert_eq!(rows.len(), 2, "both rows are the graph's to give");
    assert_eq!(stats.n_entries, 2, "raw rows");
    assert_eq!(stats.n_entries_unique, 1, "distinct triples");
    assert!(!capped);
}

#[test]
fn capping_hides_rows_but_not_counts() {
    use std::fmt::Write as _;

    // Five distinct compounds, so the cap hides rows rather than duplicates.
    let mut rows = String::new();
    for i in 1..=5 {
        let _ = writeln!(rows, "Q{i},L,IK,CC=CC,,78.0,C6H6,Q10,T,Q100,T,10.1/a,2021,");
    }
    let (kept, stats, capped) = parse_compounds_csv_capped(&csv(&rows), 2).expect("valid CSV");
    assert_eq!(kept.len(), 2);
    assert!(
        capped,
        "the caller must be able to say the table is partial"
    );
    assert_eq!(stats.n_entries, 5);
    assert_eq!(stats.n_compounds, 5);
}

#[test]
fn a_zero_unique_count_falls_back_to_the_entry_count() {
    let bytes = b"n_entries,n_entries_unique,n_compounds,n_taxa,n_references\n10,0,3,2,4\n";
    let stats = parse_counts_csv(bytes).expect("valid CSV");
    assert_eq!(stats.n_entries_unique, 10);
}

#[test]
fn a_count_query_with_no_row_is_an_error() {
    // Unlike a row payload, there is nothing to fall back on: a total
    // cannot be invented.
    let err = parse_counts_csv(b"n_entries\n").expect_err("header only");
    assert!(err.message().contains("count"), "{err}");
}

#[test]
fn taxon_rows_need_both_an_id_and_a_name() {
    let bytes = b"taxon,taxon_name\nhttp://www.wikidata.org/entity/Q1,A\nQ2,\n,Q3\n";
    let matches = parse_taxon_csv(bytes).expect("valid CSV");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].qid, "Q1");
}

#[test]
fn an_empty_payload_is_an_empty_result_not_an_error() {
    assert_eq!(
        parse_compounds_csv(b"", 10).expect("empty is valid").len(),
        0,
        "an empty document yields no rows, and is not an error"
    );
}

//
// Both read a small result set whose columns are named, not positional, and
// both are looked up by name so that a query gaining or reordering a projection
// does not silently shift every field. These fixtures put the wanted columns
// somewhere other than first on purpose: a reader that took the first column it
// recognised, or the wrong one of several, would still produce rows here and only
// the values would be wrong.

#[test]
fn a_taxon_row_carries_which_property_answered() {
    // The notice about a common name is only worth showing when the endpoint
    // actually said so, so the token has to survive parsing rather than being
    // normalised away into "scientific".
    let bytes = b"taxon,taxon_name,matched_by\nQ1,bitterwort,common\n";
    let matches = parse_taxon_csv(bytes).expect("valid CSV");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].source, TaxonNameSource::Common);
}

#[test]
fn a_taxon_row_without_the_token_is_a_scientific_name() {
    // The query binds the token, so a row without one is an older or hand-made
    // fixture. Scientific is the safe reading: it is the claim that needs no
    // caveat.
    let bytes = b"taxon,taxon_name\nQ1,Gentiana lutea\n";
    let matches = parse_taxon_csv(bytes).expect("valid CSV");
    assert_eq!(matches[0].source, TaxonNameSource::Scientific);
}

#[test]
fn an_unrecognised_token_is_a_scientific_name() {
    let bytes = b"taxon,taxon_name,matched_by\nQ1,x,vernacular\n";
    let matches = parse_taxon_csv(bytes).expect("valid CSV");
    assert_eq!(
        matches[0].source,
        TaxonNameSource::Scientific,
        "only the one token the query binds may claim a common name"
    );
}

#[test]
fn taxon_columns_are_found_by_name_and_not_by_position() {
    // `taxon_name` is second and `taxon` third, so a positional reader would
    // swap them and report the wrong name against the wrong item.
    let bytes = b"taxon_name,matched_by,taxon\nGentiana lutea,scientific,Q1\n";
    let matches = parse_taxon_csv(bytes).expect("valid CSV");
    assert_eq!(matches[0].qid, "Q1");
    assert_eq!(matches[0].name, "Gentiana lutea");
}

#[test]
fn a_compound_lookup_row_carries_its_id_label_and_structure() {
    // The structure is what the two IDSM modes hand to the service, so a reader
    // that dropped it would leave a resolved compound with nothing to search.
    let bytes =
        b"compound_qid,compound_label,canonical_smiles\n18216,aspirin,CC(=O)OC1=CC=CC=C1C(=O)O\n";
    let matches = parse_compound_lookup_csv(bytes).expect("valid CSV");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].qid, "Q18216", "the bare integer regains its Q");
    assert_eq!(matches[0].label, "aspirin");
    assert_eq!(matches[0].canonical_smiles, "CC(=O)OC1=CC=CC=C1C(=O)O");
}

#[test]
fn compound_lookup_columns_are_found_by_name_and_not_by_position() {
    // Same reason as the taxon reader: three named columns, none of them first.
    let bytes = b"canonical_smiles,compound_qid,compound_label\nCC(=O)O,18216,aspirin\n";
    let matches = parse_compound_lookup_csv(bytes).expect("valid CSV");
    assert_eq!(matches[0].qid, "Q18216");
    assert_eq!(matches[0].label, "aspirin");
    assert_eq!(matches[0].canonical_smiles, "CC(=O)O");
}

#[test]
fn batch_and_count_csv_parsers_refuse_qlever_truncation_notices() {
    let notice = "!!!!>># An error has occurred while exporting the query result. The error message was:\nOperation timed out.\n";
    let cases: [(&str, Result<(), ParseError>); 4] = [
        (
            "taxon",
            parse_taxon_csv(format!("taxon,taxon_name,matched_by\n{notice}").as_bytes())
                .map(|_| ()),
        ),
        (
            "reference",
            parse_reference_lookup_csv(format!("ref\n{notice}").as_bytes()).map(|_| ()),
        ),
        (
            "compound",
            parse_compound_lookup_csv(
                format!("compound_qid,compound_label,canonical_smiles\n{notice}").as_bytes(),
            )
            .map(|_| ()),
        ),
        (
            "counts",
            parse_counts_csv(format!("n_entries\n{notice}").as_bytes()).map(|_| ()),
        ),
    ];
    for (name, result) in cases {
        let err = result.expect_err(&format!("{name} parser must refuse truncation notice"));
        assert_eq!(
            err.truncation_reason(),
            Some("Operation timed out"),
            "{name} parser lost truncation reason: {err}"
        );
    }
}

#[test]
fn a_compound_row_with_no_id_is_not_a_match() {
    // A row the endpoint could not project an item for. Counting it would put a
    // compound in the candidate list that has no identity to search.
    let bytes = b"compound_qid,compound_label,canonical_smiles\n,orphan,\nQ18216,aspirin,CC(=O)O\n";
    let matches = parse_compound_lookup_csv(bytes).expect("valid CSV");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].qid, "Q18216");
}

#[test]
fn a_compound_with_no_label_or_structure_still_parses() {
    // Both are `OPTIONAL` in the query, so both are legitimately absent. The row
    // is still a match, and the caller falls back rather than dropping the
    // compound.
    let bytes = b"compound_qid,compound_label,canonical_smiles\n18216,,\n";
    let matches = parse_compound_lookup_csv(bytes).expect("valid CSV");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].label, "");
    assert_eq!(matches[0].canonical_smiles, "");
}

#[test]
fn a_lookup_payload_with_none_of_the_columns_is_no_rows() {
    // The reader is `flexible(true)` and finds each column by name, so bytes
    // that are not a lookup result parse to nothing rather than to an error.
    let bytes = b"something,else\n1,2\n";
    assert_eq!(
        parse_compound_lookup_csv(bytes).expect("valid CSV").len(),
        0,
        "no recognised column, so nothing to read"
    );
    assert_eq!(parse_taxon_csv(bytes).expect("valid CSV").len(), 0);
}

#[test]
fn csv_columnar_reader_tracks_untaxonomised_compounds() {
    let mut reader = lotus_query::CsvColumnarReader::new();
    reader
        .feed(b"compound,taxon,taxon_name,ref_qid\n1,10,Taxon,\n")
        .expect("feed taxonomised");
    assert!(!reader.has_untaxonomised_compounds());

    reader.feed(b"2,,,\n").expect("feed untaxonomised");
    assert!(reader.has_untaxonomised_compounds());
}

/// A payload that is not a result set is refused, not read as an empty one.
///
/// This test used to assert the opposite, and it said why: the CSV reader was
/// built `flexible(true)` with a column detector returning `None` per unplaceable
/// column, so bytes that are not a result set parsed to zero rows -- which is right
/// for a truncated export and wrong for a file that is not an export, because the
/// caller cannot tell "this database has no compounds" from "this file is not a
/// database". Its own comment recorded that the streaming reader took the opposite
/// position on the same input.
///
/// There is one reader now, and it is the loud one. A search that found nothing is
/// a claim worth being able to make, so a payload we cannot read is reported rather
/// than turned into a quiet zero. An *empty* payload is still an empty result --
/// that is a different case and is handled before the reader is asked to parse it.
#[test]
fn a_header_with_no_recognisable_columns_is_refused_rather_than_read_as_empty() {
    let bytes = b"\0\0\0not a result set at all\n".to_vec();
    let err = parse_compounds_csv_capped(&bytes, 10).expect_err("refused");
    assert!(
        err.to_string().contains("none of the expected columns"),
        "the refusal says why: {err}"
    );
}

#[test]
fn a_reference_lookup_reads_the_qid_out_of_the_item_uri() {
    // The query projects `?ref` as a URI, so the reader has to take the local name
    // off `http://www.wikidata.org/entity/` before it is a QID.
    let csv = b"ref\nhttp://www.wikidata.org/entity/Q23118\n";
    let matches = parse_reference_lookup_csv(csv).expect("reads");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].qid, "Q23118");
}

#[test]
fn a_reference_lookup_reads_every_row_in_order() {
    // Not the first row only. The resolver takes the first match, so the parser
    // has to hand them all over rather than stopping early: a DOI scan against
    // the scholarly subgraph can answer with more than one item.
    let csv = b"ref\n\
        http://www.wikidata.org/entity/Q23118\n\
        http://www.wikidata.org/entity/Q42\n";
    let matches = parse_reference_lookup_csv(csv).expect("reads");
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0].qid, "Q23118");
    assert_eq!(matches[1].qid, "Q42");
}

#[test]
fn an_empty_reference_lookup_is_an_answer_rather_than_a_parse_error() {
    // "Wikidata does not have this reference" arrives as zero rows under a
    // perfectly good header, and it has to read as no match -- that is what the
    // resolver turns into "not found", as distinct from a transport failure that
    // would send the reader off to retry instead of to correct their DOI.
    let with_no_rows = parse_reference_lookup_csv(b"ref\n").expect("reads");
    assert_eq!(with_no_rows.len(), 0, "a header and no rows is no match");
    let with_no_header_rows = parse_reference_lookup_csv(b"ref").expect("reads");
    assert_eq!(with_no_header_rows.len(), 0, "a bare header is no match");
}

#[test]
fn a_reference_row_with_no_usable_uri_is_dropped() {
    // An empty or unparsable cell is not a reference, and offering it as one
    // would put an empty QID into the `VALUES` that constrains the search.
    let csv = b"ref\n\nnot-a-uri\nhttp://www.wikidata.org/entity/Q23118\n";
    let matches = parse_reference_lookup_csv(csv).expect("reads");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].qid, "Q23118");
}

#[test]
fn a_reference_lookup_tolerates_a_padded_header_and_extra_columns() {
    // `?ref` comes back padded, or renamed by whichever service answered, and the
    // scholarly subgraph projects columns the main one does not. Neither should
    // cost the QID.
    let csv = b" ref ,other\n  http://www.wikidata.org/entity/Q23118  ,ignored\n";
    let matches = parse_reference_lookup_csv(csv).expect("reads");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].qid, "Q23118");
}

#[test]
fn a_reference_lookup_without_a_ref_column_is_an_empty_answer() {
    // Nothing to read the QID from, so no rows. An error would be right only if a
    // missing column meant a broken query, and it does not: it is a lookup that
    // matched nothing, wearing a header that is not the one we asked for.
    let matches =
        parse_reference_lookup_csv(b"something_else\nhttp://www.wikidata.org/entity/Q1\n")
            .expect("reads");
    assert_eq!(matches.len(), 0, "no ref column means nothing to read");
}

#[test]
fn utf8_bom_is_stripped_by_all_small_csv_parsers() {
    let bom = b"\xEF\xBB\xBF";
    let counts = [
        bom.as_slice(),
        b"n_entries,n_entries_unique,n_compounds,n_taxa,n_references\n10,8,3,2,4\n",
    ]
    .concat();
    let stats = parse_counts_csv(&counts).expect("counts CSV with BOM");
    assert_eq!(stats.n_entries, 10, "counts header must survive BOM");

    let taxon = [
        bom.as_slice(),
        b"taxon,taxon_name,matched_by\nQ1,Gentiana,scientific\n",
    ]
    .concat();
    let taxa = parse_taxon_csv(&taxon).expect("taxon CSV with BOM");
    assert_eq!(taxa.len(), 1, "taxon header must survive BOM");
    assert_eq!(taxa[0].qid, "Q1");

    let reference = [
        bom.as_slice(),
        b"ref\nhttp://www.wikidata.org/entity/Q23118\n",
    ]
    .concat();
    let refs = parse_reference_lookup_csv(&reference).expect("reference CSV with BOM");
    assert_eq!(refs.len(), 1, "reference header must survive BOM");
    assert_eq!(refs[0].qid, "Q23118");

    let compound = [
        bom.as_slice(),
        b"compound_qid,compound_label,canonical_smiles\n18216,aspirin,CC(=O)O\n",
    ]
    .concat();
    let compounds = parse_compound_lookup_csv(&compound).expect("compound CSV with BOM");
    assert_eq!(compounds.len(), 1, "compound header must survive BOM");
    assert_eq!(compounds[0].qid, "Q18216");
}

#[test]
fn counts_csv_rejects_missing_n_entries_and_invalid_values() {
    let missing_col =
        parse_counts_csv(b"n_compounds\n5\n").expect_err("missing n_entries must fail");
    assert!(missing_col.message().contains("n_entries"), "{missing_col}");

    let bad_val =
        parse_counts_csv(b"n_entries,n_compounds\nabc,5\n").expect_err("non-numeric must fail");
    assert!(bad_val.message().contains("n_entries"), "{bad_val}");
    assert_eq!(bad_val.truncation_reason(), None);

    let bad_opt = parse_counts_csv(b"n_entries,n_compounds\n5,xyz\n")
        .expect_err("bad optional count must fail");
    assert!(bad_opt.message().contains("n_compounds"), "{bad_opt}");
}

#[test]
fn stream_reader_handles_bce_years_unknown_truncation_bom_whitespace_and_quote_eof() {
    use lotus_query::{CsvColumnarReader, CsvSplitter};

    let bce = b"compound,taxon,ref_qid,ref_year\nQ1,Q2,Q3,-0300-01-01T00:00:00Z\nQ4,Q2,Q5,-45\n";
    let set = lotus_query::parse_compounds_columnar(&bce[..]).expect("BCE years parse");
    assert_eq!(set.pub_year(0), Some(-300));
    assert_eq!(set.pub_year(1), Some(-45));

    let unknown_trunc = b"compound,taxon\nQ1,Q2\n!!!!>># Custom failure reason\n";
    let err = lotus_query::parse_compounds_columnar(&unknown_trunc[..])
        .expect_err("unknown !!!!>># notice must still fail");
    assert!(err.message().contains("endpoint"), "{err}");
    assert_eq!(
        err.truncation_reason(),
        Some("the endpoint truncated the response")
    );

    let bom_ws = b"\xEF\xBB\xBF compound,taxon\nQ1,Q2\n";
    let bom_set =
        lotus_query::parse_compounds_columnar(&bom_ws[..]).expect("BOM+space header parses");
    assert_eq!(bom_set.row_count(), 1);

    let mut reader = CsvColumnarReader::new();
    let count = reader.feed(b"compound,taxon\n,Q2\nQ1,Q2\n").expect("feeds");
    assert_eq!(count, 1, "feed count matches skipped empty-compound row");
    assert_eq!(reader.row_count(), 1);

    let mut splitter = CsvSplitter::new();
    let mut records = Vec::new();
    splitter.feed(b"\"", &mut records);
    assert!(
        splitter.is_mid_record(),
        "open quote at start must count as mid-record"
    );
    assert!(
        splitter.end_of_input(&mut records),
        "open quote at EOF is truncated"
    );
    assert_eq!(records.len(), 1);
}

#[test]
fn parse_compounds_columnar_handles_wide_headers_and_retries_interrupted_reads() {
    use std::io::{Error, ErrorKind, Read, Result as IoResult};

    struct InterruptOnce<'a> {
        interrupted: bool,
        rest: &'a [u8],
    }
    impl Read for InterruptOnce<'_> {
        fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
            if !self.interrupted {
                self.interrupted = true;
                return Err(Error::new(ErrorKind::Interrupted, "retry me"));
            }
            let n = buf.len().min(self.rest.len());
            if let (Some(dst), Some(src)) = (buf.get_mut(..n), self.rest.get(..n)) {
                dst.copy_from_slice(src);
            }
            self.rest = self.rest.get(n..).unwrap_or_default();
            Ok(n)
        }
    }
    struct BrokenReader {
        calls: usize,
    }
    impl Read for BrokenReader {
        fn read(&mut self, _buf: &mut [u8]) -> IoResult<usize> {
            self.calls += 1;
            if self.calls <= 3 {
                Err(Error::new(ErrorKind::BrokenPipe, "pipe broke"))
            } else {
                Ok(0)
            }
        }
    }

    // 17 columns forces ColumnarSink::ingest off the 16-slot stack fast path.
    let mut header = vec!["compound", "taxon", "ref_qid"];
    header.extend(std::iter::repeat_n("ignored", 13));
    header.push("ref_year");
    let mut row = vec!["Q1", "Q2", "Q3"];
    row.extend(std::iter::repeat_n("x", 13));
    row.push("2026");
    let wide_csv = format!("{}\n{}\n", header.join(","), row.join(","));
    let set = lotus_query::parse_compounds_columnar(wide_csv.as_bytes()).expect("17-col CSV");
    assert_eq!(set.pub_year(0), Some(2026));

    let set = lotus_query::parse_compounds_columnar(InterruptOnce {
        interrupted: false,
        rest: b"compound,taxon\nQ1,Q2\n",
    })
    .expect("EINTR must be retried");
    assert_eq!(set.row_count(), 1);

    let err = lotus_query::parse_compounds_columnar(BrokenReader { calls: 0 })
        .expect_err("non-EINTR read error must surface");
    assert!(err.message().contains("pipe broke"), "{err}");
}
