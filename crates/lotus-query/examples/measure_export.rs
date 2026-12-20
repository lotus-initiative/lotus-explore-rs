// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Measures per-row output byte size across CSV, JSON, and RDF export formats.

#![allow(
    unused_crate_dependencies,
    clippy::cast_precision_loss,
    reason = "example links unused dev-dependencies and computes B/row ratios as f64"
)]

use std::error::Error;
use std::fmt::Write as _;

use lotus_query::{ExportFormat, RowExporter, parse_compounds_columnar};

const SAMPLE_ROWS: usize = 200_000;
const CSV_HEADER: &str = concat!(
    "compound,compoundLabel,compound_inchikey,compound_smiles_conn,compound_smiles_iso,",
    "compound_mass,compound_formula,taxon,taxon_name,ref_qid,ref_node,ref_title,ref_doi,",
    "ref_year,statement_id\n",
);

fn append_sample_row(buf: &mut String, idx: usize) {
    let compound_id = 100_000_000 + idx / 2;
    let taxon_id = 200_000 + (idx % 37_771);
    let ref_id = 300_000 + (idx % 91_706);
    let node_hash = u64::try_from(idx.wrapping_mul(2_654_435_761)).unwrap_or_default();

    let _ = write!(buf, "http://www.wikidata.org/entity/Q{compound_id},");
    if !idx.is_multiple_of(7) {
        let _ = write!(buf, "Compound-name-{idx:06}-padding-to-width");
    }
    buf.push(',');
    if idx.is_multiple_of(5) {
        let _ = write!(buf, "ABCDEF-{idx:06}-GH");
    }
    buf.push(',');
    if idx % 7 == 2 {
        let _ = write!(buf, "C1=CC=CC=C1CCN{idx:06}CCCCO");
    }
    buf.push_str(",,");
    if idx % 10 == 3 {
        let offset = u16::try_from(idx % 400).unwrap_or_default();
        let _ = write!(buf, "{}", 100.0 + f64::from(offset));
    }
    buf.push(',');
    if idx % 12 == 4 {
        let _ = write!(buf, "C{}H{}O", idx % 30, idx % 60);
    }
    let _ = write!(buf, ",http://www.wikidata.org/entity/Q{taxon_id},");
    if idx % 16 != 5 {
        let _ = write!(buf, "Taxon-name-{idx:06}-of-the-group");
    }
    let _ = write!(
        buf,
        ",http://www.wikidata.org/entity/Q{ref_id},{node_hash:040x},"
    );
    if idx % 11 != 4 {
        let _ = write!(buf, "\"A paper about the compound, part {idx:06}\"");
    }
    buf.push(',');
    if idx % 13 != 6 {
        let _ = write!(buf, "10.10{idx:04}/abcd");
    }
    buf.push(',');
    if idx % 18 != 9 {
        let _ = write!(buf, "{}", 1990 + (idx % 36));
    }
    let _ = writeln!(buf, ",{ref_id}-{idx:06}");
}

fn generate_csv(count: usize) -> String {
    let mut csv = String::with_capacity(CSV_HEADER.len() + count * 300);
    csv.push_str(CSV_HEADER);
    for idx in 0..count {
        append_sample_row(&mut csv, idx);
    }
    csv
}

fn main() -> Result<(), Box<dyn Error>> {
    let csv = generate_csv(SAMPLE_ROWS);
    let dataset = parse_compounds_columnar(csv.as_bytes())?;
    if dataset.row_count() != SAMPLE_ROWS {
        return Err(format!(
            "expected {SAMPLE_ROWS} parsed rows, got {}",
            dataset.row_count()
        )
        .into());
    }

    println!(
        "=== {SAMPLE_ROWS} rows, source CSV {} bytes ({:.0} B/row) ===",
        csv.len(),
        csv.len() as f64 / SAMPLE_ROWS as f64
    );

    for format in [ExportFormat::Csv, ExportFormat::Json, ExportFormat::Rdf] {
        let mut exporter = RowExporter::new(format, &dataset);
        let mut total_bytes = 0usize;
        let mut chunk_count = 0usize;
        exporter.for_each_chunk(|chunk| {
            total_bytes += chunk.len();
            chunk_count += 1;
        });
        println!(
            "{:<5} {total_bytes:>12} bytes  {:>8.1} B/row  ({chunk_count} chunks)",
            format.log_name(),
            total_bytes as f64 / SAMPLE_ROWS as f64
        );
    }
    Ok(())
}
