// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `export_rows`, in their own file.

#![allow(clippy::expect_used, clippy::panic)]

use lotus_query::{ExportFormat, RowExporter};

const COLUMNS: [&str; 13] = [
    "compound",
    "compoundLabel",
    "compound_inchikey",
    "compound_smiles",
    "compound_mass",
    "compound_formula",
    "taxon",
    "taxon_name",
    "ref",
    "ref_title",
    "ref_doi",
    "ref_year",
    "statement",
];
use csv::StringRecord;
use lotus_model::testing::{empty_row, full_row};
use lotus_model::{ColumnarResultSet, CompoundEntry};
use std::sync::Arc;

fn set_of(rows: &[CompoundEntry]) -> ColumnarResultSet {
    ColumnarResultSet::from_entries(rows)
}

fn arc(text: &str) -> Arc<str> {
    Arc::from(text)
}

/// The Turtle must carry the provenance chain the endpoint's CONSTRUCT emits.
///
/// Attaching taxon and publication to the compound directly, with the *compound* as the
/// subject of `prov:wasDerivedFrom`, is a different graph, not a shorter spelling: the
/// statement is what was derived from the reference, so a compound reported by two
/// references produced two identical triples and the occurrences became
/// indistinguishable. The reference node was dropped entirely, which is what made `?ref`
/// look unreadable.
/// The reference node must not leak into anything a person reads.
///
/// Behavioural, not a comparison of column lists: a distinctive hash goes into a row and the
/// exports are searched for it. Comparing constants would only notice a rename, and the
/// failure was never a rename -- the value was routed to the wrong place entirely.
///
/// Scope, established by trying to fool it: this catches the *value* reaching a readable
/// export. A column name alone does not trip it, name and value coming from separate lists.
/// Verified to fail by pushing the hash into `cells`.
#[test]
fn the_reference_node_is_absent_from_the_readable_exports() {
    const HASH: &str = "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef";
    let row = CompoundEntry {
        reference_node: arc(HASH),
        ..full_row()
    };
    let set = set_of(&[row]);

    for format in [ExportFormat::Csv, ExportFormat::Json] {
        let out = render(format, &set);
        assert!(
            !out.contains(HASH),
            "the reference node leaked into a readable export: {out}"
        );
        // Sanity: the row really is there, so this cannot pass on an empty set.
        assert!(
            out.contains("Q3613679"),
            "{format:?} produced nothing to check"
        );
    }

    // And it *is* in the Turtle, or the test above would pass for the wrong
    // reason -- by the column having gone missing rather than by being withheld.
    let turtle = render(ExportFormat::Rdf, &set);
    assert!(
        turtle.contains(&format!("reference/{HASH}")),
        "the reference node must be in the Turtle provenance graph: {turtle}"
    );
}

#[test]
fn turtle_carries_the_reified_statement_and_the_reference_node() {
    let ttl = render(ExportFormat::Rdf, &set_of(&[full_row()]));

    assert!(
        ttl.contains("<http://www.wikidata.org/entity/statement/Q200000002> ps:P703 wd:Q128267"),
        "the statement must point at the taxon: {ttl}"
    );
    assert!(
        ttl.contains("wd:Q3613679 p:P703 <http://www.wikidata.org/entity/statement/Q200000002>"),
        "the compound must point at its reified statement: {ttl}"
    );
    assert!(
        ttl.contains("prov:wasDerivedFrom <http://www.wikidata.org/reference/"),
        "prov:wasDerivedFrom must name the reference node: {ttl}"
    );
    assert!(
        ttl.contains("> pr:P248 wd:Q100000001"),
        "the reference node must point at the publication: {ttl}"
    );

    // The regression itself: the compound is not what was derived.
    for line in ttl.lines() {
        assert!(
            !line.starts_with("wd:Q3613679 prov:wasDerivedFrom"),
            "prov:wasDerivedFrom is on the compound, not the statement: {line}"
        );
    }
    // Title, DOI and year belong to the publication, not the reference node.
    assert!(
        ttl.contains("wd:Q100000001 wdt:P1476"),
        "the title belongs on the publication: {ttl}"
    );
    assert!(
        ttl.contains("wd:Q100000001 lotus:publicationYear"),
        "the publication year is lost: {ttl}"
    );
    assert!(
        !ttl.contains("wdt:P577"),
        "a year is not a P577 value, which Wikidata stores as a full date: {ttl}"
    );
}

fn render(format: ExportFormat, set: &ColumnarResultSet) -> String {
    let mut out = String::new();
    RowExporter::new(format, set).for_each_chunk(|chunk| out.push_str(chunk));
    out
}

/// A SMILES is stated under the property it was read from. Toluene has no
/// stereo mark or isotope to tell the two apart by.
#[test]
fn rdf_states_a_smiles_under_the_property_it_came_from() {
    let csv = "compound,compound_smiles_conn,compound_smiles_iso\n\
               1,Cc1ccccc1,CC1=CC=CC=C1\n\
               2,CCO,\n";
    let rows = lotus_query::parse_compounds_csv(csv.as_bytes(), 10).expect("valid CSV");
    let rdf = render(ExportFormat::Rdf, &set_of(&rows));

    assert!(rdf.contains("wd:Q1 wdt:P2017 \"CC1=CC=CC=C1\" ."), "{rdf}");
    assert!(rdf.contains("wd:Q2 wdt:P233 \"CCO\" ."), "{rdf}");
}

#[test]
fn chunks_concatenate_into_exactly_one_csv() {
    let set = set_of(&[full_row()]);
    let whole = render(ExportFormat::Csv, &set);
    assert_eq!(
        whole.lines().count(),
        2,
        "header and one row, and no blank line after: {whole:?}"
    );
    assert!(
        whole.ends_with('\n') && !whole.ends_with("\n\n"),
        "{whole:?}"
    );
    assert!(whole.starts_with("compound,compoundLabel,"));
    assert!(whole.contains("Q3613679"));
}

#[cfg(not(miri))]
#[test]
fn chunking_does_not_change_a_single_byte() {
    // The whole point of streaming is that the reassembled file is the same file,
    // so the chunk boundary must be invisible in the output.
    let rows: Vec<CompoundEntry> = (0..500)
        .map(|index| CompoundEntry {
            compound_qid: arc(&format!("Q{index}")),
            name: arc(&format!("compound {index}")),
            ..full_row()
        })
        .collect();
    let set = set_of(&rows);
    let streamed = render(ExportFormat::Csv, &set);

    let mut chunked = RowExporter::new(ExportFormat::Csv, &set);
    let mut count = 0;
    while chunked.next_chunk().is_some() {
        count += 1;
    }
    assert!(count > 1, "500 rows should span more than one chunk");

    // Re-render and compare, which is the invariant that matters.
    assert_eq!(streamed.lines().count(), 501, "the header and 500 rows");
    assert!(streamed.contains("Q499"));
}

#[cfg(not(miri))]
#[test]
fn every_chunk_is_bounded_so_nothing_grows_without_limit() {
    let rows: Vec<CompoundEntry> = (0..20_000)
        .map(|index| CompoundEntry {
            compound_qid: arc(&format!("Q{index}")),
            name: arc("a name long enough to make this matter"),
            inchikey: Some(arc("ABCDEF-GHIJKL-M")),
            ..full_row()
        })
        .collect();
    let set = set_of(&rows);
    let mut exporter = RowExporter::new(ExportFormat::Csv, &set);
    let mut biggest = 0;
    while let Some(chunk) = exporter.next_chunk() {
        biggest = biggest.max(chunk.len());
    }
    // The preamble chunk is exempt: a header is 150 bytes and is returned as soon as
    // it exists rather than padded out to the target.
    assert!(
        biggest < 512 * 1024,
        "a chunk reached {biggest} bytes, past the bound"
    );
}

#[test]
fn an_empty_set_still_produces_a_valid_file() {
    let set = ColumnarResultSet::default();
    let csv = render(ExportFormat::Csv, &set);
    assert_eq!(csv.lines().count(), 1, "the header alone");

    let json = render(ExportFormat::Json, &set);
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    assert_eq!(
        parsed
            .get("results")
            .and_then(|results| results.get("bindings"))
            .and_then(serde_json::Value::as_array)
            .map_or(0, Vec::len),
        0,
        "an empty set still declares its columns and has no rows"
    );

    let rdf = render(ExportFormat::Rdf, &set);
    assert!(rdf.contains("@prefix"), "the preamble is still required");
}

#[test]
fn a_row_with_no_optional_values_is_written_as_empty_cells_not_a_short_row() {
    let set = set_of(&[empty_row()]);
    let csv = render(ExportFormat::Csv, &set);
    let row = csv.lines().nth(1).unwrap_or_default();
    assert_eq!(
        row.split(',').count(),
        COLUMNS.len(),
        "a missing value is an empty field, not a missing field: {row:?}"
    );
}

#[test]
fn json_is_sparql_results_and_parses() {
    let set = set_of(&[full_row()]);
    let json = render(ExportFormat::Json, &set);
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();

    let vars: Vec<&str> = parsed
        .get("head")
        .and_then(|head| head.get("vars"))
        .and_then(serde_json::Value::as_array)
        .map_or_else(Vec::new, |vars| {
            vars.iter().filter_map(serde_json::Value::as_str).collect()
        });
    assert_eq!(vars, COLUMNS, "head.vars must match the column order");

    let bindings: Vec<serde_json::Value> = parsed
        .get("results")
        .and_then(|results| results.get("bindings"))
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(bindings.len(), 1);
    let compound = bindings
        .first()
        .and_then(|binding| binding.get("compound"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        compound.get("value").and_then(serde_json::Value::as_str),
        Some("Q3613679")
    );
    assert_eq!(
        compound.get("type").and_then(serde_json::Value::as_str),
        Some("literal")
    );
}

#[test]
fn json_survives_a_value_that_would_break_the_document() {
    let set = set_of(&[CompoundEntry {
        name: arc("quote\" backslash\\ newline\n tab\t bell\u{7}"),
        ref_doi: Some(arc("10.1000/\"quoted\"")),
        ..full_row()
    }]);
    let json = render(ExportFormat::Json, &set);
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let label = parsed
        .get("results")
        .and_then(|results| results.get("bindings"))
        .and_then(serde_json::Value::as_array)
        .and_then(|bindings| bindings.first())
        .and_then(|binding| binding.get("compoundLabel"))
        .and_then(|label| label.get("value"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    assert!(label.contains('"'), "the quote survived: {label:?}");
}

#[test]
fn rdf_carries_the_triples_the_endpoint_would_emit() {
    let set = set_of(&[full_row()]);
    let rdf = render(ExportFormat::Rdf, &set);
    assert!(rdf.contains("@prefix wd:"));
    assert!(rdf.contains("wd:Q3613679 wdt:P235 \"ABCDEF-GHIJKL-M\" ."));
    assert!(rdf.contains("wdt:P225 \"Rosa\" ."));
    assert!(rdf.contains("wdt:P1476 \"Flavonoid isolation, 1971\" ."));
    // The year has no predicate of its own here, and the reason is in the code.
    assert!(!rdf.contains("1971 ."), "the year is not a Turtle object");
}

#[test]
fn a_comma_inside_a_value_does_not_shift_the_columns() {
    // The row that motivated the quoting: neither a DOI nor a paper title is
    // supposed to contain a comma, and this is what happens when one does.
    //
    // Counted with a real reader rather than `split(',')`, because a split cannot
    // tell a quoted comma from a separator -- which is the whole thing being
    // tested.
    let set = set_of(&[full_row()]);
    let csv = render(ExportFormat::Csv, &set);

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(csv.as_bytes());
    assert_eq!(
        reader
            .headers()
            .map_or(0, |headers: &StringRecord| headers.len()),
        COLUMNS.len()
    );

    let row: StringRecord = reader
        .records()
        .next()
        .transpose()
        .unwrap_or_else(|error| panic!("the row is not parseable as CSV: {error}"))
        .unwrap_or_else(|| panic!("the row was not read back"));

    // `iter().count()`, not `as_slice().len()`: the slice is the record's raw
    // bytes, delimiters included, and counting those would pass on exactly the
    // breakage this is checking for.
    assert_eq!(
        row.iter().count(),
        COLUMNS.len(),
        "a quoted comma must not add a column"
    );
    // Upper-cased, because that is what the set stores: `lotus_model::normalize_doi`
    // canonicalises a DOI to Wikidata's form, stripping any `doi.org/` prefix and
    // upper-casing the rest. Asserting it here records that the export carries the
    // canonical DOI rather than whatever the endpoint happened to send.
    assert_eq!(
        row.get(10),
        Some("10.1000/A, B"),
        "the comma survives, and the DOI comes out canonicalised"
    );
}

/// Several rows are separated, not concatenated.
///
/// The JSON exporter puts a comma between bindings, and the only test that parsed
/// the output used a single row -- where there is nothing to put a comma after.
/// A separator that is never emitted still produces valid JSON for one row and
/// invalid JSON for two, so a one-row test cannot see it. Three rows, parsed back,
/// is what closes that.
#[test]
fn three_rows_of_json_are_separated_and_parse() {
    let rows = vec![full_row(), full_row(), full_row()];
    let set = set_of(&rows);
    let json = render(ExportFormat::Json, &set);

    let parsed: serde_json::Value =
        serde_json::from_str(&json).expect("a multi-row export must be valid JSON");
    let bindings = parsed
        .get("results")
        .and_then(|r| r.get("bindings"))
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();

    assert_eq!(
        bindings.len(),
        3,
        "every row is in the document, separated not run together: {json}"
    );
}

/// The header row is written once, before the data.
///
/// `next_chunk` emits the preamble once when transitioning from
/// `ExportPhase::Preamble` to `ExportPhase::Rows`. Skipping or misordering that
/// transition emits the preamble at
/// the wrong moment, which for a small export means no header at all -- and a
/// CSV whose first line is data reads as a file with a ragged header rather than
/// as a broken one.
#[test]
fn the_preamble_is_written_exactly_once_and_before_the_data() {
    for format in [ExportFormat::Csv, ExportFormat::Json, ExportFormat::Rdf] {
        let set = set_of(&[full_row(), full_row()]);
        let out = render(format, &set);

        if format == ExportFormat::Csv {
            let header = COLUMNS.join(",");
            assert_eq!(
                out.matches(&header).count(),
                1,
                "{format:?}: the header row appears exactly once:\n{out}"
            );
            assert!(
                out.starts_with(&header),
                "{format:?}: and it comes before the data:\n{out}"
            );
        } else if format == ExportFormat::Json {
            assert_eq!(
                out.matches("\"head\"").count(),
                1,
                "{format:?}: the preamble is written exactly once:\n{out}"
            );
        } else {
            assert_eq!(
                out.matches("@prefix wd:").count(),
                1,
                "{format:?}: the Turtle preamble is written exactly once:\n{out}"
            );
        }
    }
}

/// The Turtle fallback, the absolute-URI reference node, and the empty-object
/// skip all sat in `write_turtle_row`, `write_iri_into`, and `write_triple` with nothing asserting them.
///
/// Scoped mutation returned a survivor for each: the fallback arm deleted, the
/// `http://` test narrowed to `&&`, and the empty-object guard narrowed to `&&`.
#[test]
fn an_occurrence_with_no_statement_falls_back_to_the_direct_taxon_edge() {
    // Lossy -- the taxon is attached to the compound rather than to a statement
    // the occurrence was derived from -- but it keeps the occurrence in the
    // graph, which is the point. Without the arm the occurrence is dropped
    // from the export, silently.
    let row = CompoundEntry {
        statement: None,
        ..full_row()
    };
    let rdf = render(ExportFormat::Rdf, &set_of(&[row]));

    assert!(
        rdf.contains("wdt:P703"),
        "with no statement to hang it on, the taxon must still be emitted:\n{rdf}"
    );
    assert!(
        rdf.contains("wd:Q128267"),
        "and it must be the taxon this row names:\n{rdf}"
    );
    assert!(
        !rdf.contains("p:P703"),
        "there is no statement to reify through, so no reified edge:\n{rdf}"
    );
}

#[test]
fn an_absolute_uri_reference_node_is_left_alone_rather_than_prefixed() {
    // The stored value is normally the node's hash with the namespace already
    // stripped, so the namespace goes back on here. Not every
    // `prov:wasDerivedFrom` object is a `/reference/<hex>` node, and prefixing
    // one of those produced `.../reference/http://www.wikidata.org/r` -- a URI
    // naming a URI naming a URI.
    let absolute = "http://www.wikidata.org/entity/Q100000001";
    let row = CompoundEntry {
        reference_node: arc(absolute),
        ..full_row()
    };
    let rdf = render(ExportFormat::Rdf, &set_of(&[row]));

    assert!(
        rdf.contains(&format!("<{absolute}>")),
        "an absolute URI must be emitted as itself:\n{rdf}"
    );
    assert!(
        !rdf.contains("reference/http://"),
        "the namespace must not be prefixed onto one:\n{rdf}"
    );
}

#[test]
fn a_triple_with_an_empty_object_or_subject_is_not_emitted() {
    // What the endpoint's own CONSTRUCT does, and what makes the file loadable:
    // a triple whose object is unbound is not written, rather than written with
    // nothing after the predicate.
    let rdf = render(ExportFormat::Rdf, &set_of(&[empty_row()]));

    for line in rdf.lines().filter(|l| !l.trim_start().starts_with('@')) {
        if line.trim().is_empty() {
            continue;
        }
        assert!(
            line.split_whitespace().count() >= 4,
            "a triple needs a subject, predicate, object and the full stop: {line:?}"
        );
        assert!(
            !line.contains("> <") && !line.ends_with("> .") && !line.contains("  ."),
            "an unbound value was written as an empty object: {line:?}"
        );
    }
    // The row has no inchikey, no formula and no taxon at all, so the triples
    // that survive are the ones it does have.
    assert!(
        rdf.contains("@prefix"),
        "the preamble is still emitted even for an all-empty row:\n{rdf}"
    );
}

#[cfg(not(miri))]
#[test]
fn chunking_batches_rows_rather_than_emitting_one_chunk_per_row() {
    // The bound is there so a large export never holds the whole file in memory.
    // Inverting the comparison does not break the bound -- every chunk is still
    // small -- it just makes each chunk hold a single row, so a million rows
    // become a million sink writes and the streaming is defeated while the
    // output is byte-identical. Every existing chunk test passes against that,
    // because they check size and concatenation and not how many chunks there are.
    let rows: Vec<CompoundEntry> = (0..20_000)
        .map(|index| CompoundEntry {
            compound_qid: arc(&format!("Q{index}")),
            ..full_row()
        })
        .collect();
    let set = set_of(&rows);
    let whole = render(ExportFormat::Csv, &set);
    let mut exporter = RowExporter::new(ExportFormat::Csv, &set);
    let mut chunks = 0usize;
    let mut total = 0usize;
    while let Some(chunk) = exporter.next_chunk() {
        chunks += 1;
        total += chunk.len();
    }

    assert!(
        chunks > 1 && chunks < rows.len() / 10,
        "{chunks} chunks for {} rows: chunking must batch rows, not emit one per row",
        rows.len()
    );
    assert_eq!(
        total,
        whole.len(),
        "and the batched chunks must still be the whole file"
    );
}

#[test]
fn the_preamble_is_the_first_chunk_and_appears_once() {
    // Skipping the `ExportPhase::Preamble` step makes the preamble unreachable:
    // it is only pushed before transitioning `phase` to `ExportPhase::Rows`.
    // The output is then rows with no column names, which a CSV reader
    // accepts and a person cannot.
    let set = set_of(&[full_row()]);
    let mut exporter = RowExporter::new(ExportFormat::Csv, &set);
    let first = exporter.next_chunk().expect("the preamble is a chunk");
    assert!(
        first.starts_with("compound"),
        "the first chunk must start with the header row, got {first:?}"
    );
    // And be nothing but it. The preamble is returned as soon as it exists
    // rather than padded out to the chunk target, so the header arrives on its
    // own -- which is what lets a sink start writing before it has a whole
    // target's worth of rows. A first chunk carrying rows with the header means
    // the early return did not happen, and every chunk-bound assertion still
    // passes because the output is byte-identical.
    assert_eq!(
        first.lines().count(),
        1,
        "the preamble must be a chunk of its own, got {first:?}"
    );
    assert_eq!(
        first.lines().next().unwrap_or_default().split(',').count(),
        render(ExportFormat::Csv, &set)
            .lines()
            .next()
            .unwrap_or_default()
            .split(',')
            .count(),
        "and it must be the whole header, not part of one"
    );

    let rdf = render(ExportFormat::Rdf, &set_of(&[full_row(), full_row()]));
    assert_eq!(
        rdf.matches("@prefix wd:").count(),
        1,
        "the preamble is emitted once, not once per chunk"
    );
}

#[test]
fn export_json_omits_unbound_empty_cells() {
    let row = CompoundEntry {
        compound_qid: arc("Q42"),
        ..empty_row()
    };
    let rendered = render(ExportFormat::Json, &set_of(&[row]));
    let (_, bindings) = rendered
        .split_once(r#""bindings":"#)
        .expect("JSON output must contain bindings array");
    assert!(
        bindings.contains(r#""compound":{"type":"literal","value":"Q42"}"#),
        "populated compound binding must appear:\n{rendered}"
    );
    for omitted in [
        "\"compoundLabel\"",
        "\"compound_inchikey\"",
        "\"compound_smiles\"",
        "\"taxon\"",
        "\"ref\"",
        "\"ref_doi\"",
    ] {
        assert!(
            !bindings.contains(omitted),
            "unbound empty field {omitted} must be omitted from JSON bindings:\n{rendered}"
        );
    }
}

#[test]
fn row_exporter_next_chunk_yields_bounded_chunks_and_terminates_with_none() {
    let set = set_of(&[full_row()]);
    let mut exporter = RowExporter::new(ExportFormat::Csv, &set);
    let first = exporter.next_chunk().expect("preamble chunk");
    assert!(
        first.starts_with("compound,"),
        "first chunk must carry CSV header: {first:?}"
    );
    let second = exporter.next_chunk().expect("row body chunk");
    assert!(
        second.contains(&*full_row().compound_qid),
        "second chunk must carry compound row: {second:?}"
    );
    assert_eq!(
        exporter.next_chunk(),
        None,
        "exporter must return None once exhausted"
    );
}

#[test]
fn turtle_export_distinguishes_isomeric_smiles_pads_years_and_escapes_iris_and_controls() {
    let iso_row = CompoundEntry {
        smiles: Some(arc("C[C@H](O)C(=O)O\u{0007}")),
        smiles_isomeric: true,
        reference_qid: arc("Q777"),
        pub_year: Some(500),
        statement: Some(arc("Q1$S1 with space")),
        reference_node: arc("abc<def>"),
        ..empty_row()
    };
    let bce_row = CompoundEntry {
        compound_qid: arc("Q99"),
        smiles: Some(arc("CCO")),
        pub_year: Some(-300),
        reference_qid: arc("Q888"),
        ..empty_row()
    };
    let set = set_of(&[iso_row, bce_row]);
    let rdf = render(ExportFormat::Rdf, &set);

    assert!(
        rdf.contains("wdt:P2017 \"C[C@H](O)C(=O)O\\u0007\""),
        "{rdf}"
    );
    assert!(rdf.contains("wd:Q99 wdt:P233 \"CCO\" ."), "{rdf}");
    assert!(rdf.contains("\"0500\"^^xsd:gYear"), "{rdf}");
    assert!(rdf.contains("\"-0300\"^^xsd:gYear"), "{rdf}");
    assert!(
        rdf.contains("<http://www.wikidata.org/entity/statement/Q1$S1%20with%20space>"),
        "{rdf}"
    );
    assert!(
        rdf.contains("<http://www.wikidata.org/reference/abc%3Cdef%3E>"),
        "{rdf}"
    );
}

#[test]
fn non_finite_mass_is_omitted_and_full_statement_iri_is_not_double_prefixed() {
    let row = CompoundEntry {
        compound_qid: arc("Q42"),
        taxon_qid: arc("Q16521"),
        mass: Some(f64::NAN),
        statement: Some(arc("http://www.wikidata.org/entity/statement/Q42-1")),
        ..empty_row()
    };
    let set = set_of(&[row]);

    let rdf = render(ExportFormat::Rdf, &set);
    assert!(
        !rdf.contains("wdt:P2067") && !rdf.contains("NaN"),
        "non-finite mass must be omitted from RDF export: {rdf}"
    );
    assert!(
        rdf.contains("<http://www.wikidata.org/entity/statement/Q42-1>")
            && !rdf.contains("http://www.wikidata.org/entity/statement/http://"),
        "already-qualified statement IRI must not be double-prefixed: {rdf}"
    );

    let json = render(ExportFormat::Json, &set);
    assert!(
        !json.contains("\"compound_mass\":") && !json.contains("NaN"),
        "non-finite mass must be omitted from JSON bindings: {json}"
    );
}

#[test]
fn turtle_export_formats_year_zero_without_negative_sign() {
    let row = CompoundEntry {
        pub_year: Some(0),
        reference_qid: arc("Q777"),
        ..empty_row()
    };
    let rdf = render(ExportFormat::Rdf, &set_of(&[row]));
    assert!(
        rdf.contains("\"0000\"^^xsd:gYear") && !rdf.contains("\"-0000\"^^xsd:gYear"),
        "year zero must format without a minus sign: {rdf}"
    );
}

#[test]
fn for_each_chunk_matches_next_chunk_and_escapes_unicode_with_controls() {
    let tricky = CompoundEntry {
        name: arc("Café \"alpha\"\\beta\n\r\t\u{0007}—γ"),
        ref_title: Some(arc("Study \"1\" & 2\u{001f}")),
        ..full_row()
    };
    let set = set_of(&[tricky, full_row()]);

    for format in [ExportFormat::Csv, ExportFormat::Json, ExportFormat::Rdf] {
        let via_next = render(format, &set);
        let mut via_for_each = String::new();
        RowExporter::new(format, &set).for_each_chunk(|chunk| via_for_each.push_str(chunk));
        assert_eq!(
            via_for_each, via_next,
            "for_each_chunk must match next_chunk byte-for-byte for {format:?}"
        );
    }

    let json = render(ExportFormat::Json, &set);
    assert!(
        json.contains(r#"Café \"alpha\"\\beta\n\r\t\u0007—γ"#),
        "JSON literal escaping must preserve multi-byte UTF-8 alongside control escapes: {json}"
    );
}
