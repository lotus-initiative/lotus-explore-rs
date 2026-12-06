// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Measure what each export format actually costs per row, using the real
//! exporters and a payload shaped like the recorded one.

// A measurement harness: example binary links workspace dev-dependencies and converts sizes to f64.
#![allow(
    unused_crate_dependencies,
    clippy::cast_precision_loss,
    reason = "example target links unused dev-dependencies and computes B/row ratios as f64"
)]
const HEADER: &str = "compound,compoundLabel,compound_inchikey,compound_smiles_conn,compound_smiles_iso,compound_mass,compound_formula,taxon,taxon_name,ref_qid,ref_node,ref_title,ref_doi,ref_year,statement_id\n";

fn payload(rows: usize) -> String {
    use std::fmt::Write as _;
    let mut csv = String::with_capacity(HEADER.len() + rows * 300);
    csv.push_str(HEADER);
    for row in 0..rows {
        let compound = 100_000_000 + row / 2;
        let taxon = 200_000 + (row % 37_771);
        let reference = 300_000 + (row % 91_706);
        let _ = write!(csv, "http://www.wikidata.org/entity/Q{compound},");
        if row % 7 != 0 {
            let _ = write!(csv, "Compound-name-{row:06}-padding-to-width");
        }
        csv.push(',');
        if row % 5 == 0 {
            let _ = write!(csv, "ABCDEF-{row:06}-GH");
        }
        csv.push(',');
        if row % 7 == 2 {
            let _ = write!(csv, "C1=CC=CC=C1CCN{row:06}CCCCO");
        }
        csv.push(',');
        csv.push(',');
        if row % 10 == 3 {
            let mass_offset = u16::try_from(row % 400).unwrap_or(0);
            let _ = write!(csv, "{}", 100.0 + f64::from(mass_offset));
        }
        csv.push(',');
        if row % 12 == 4 {
            let _ = write!(csv, "C{}H{}O", row % 30, row % 60);
        }
        let _ = write!(csv, ",http://www.wikidata.org/entity/Q{taxon},");
        if row % 16 != 5 {
            let _ = write!(csv, "Taxon-name-{row:06}-of-the-group");
        }
        let _ = write!(csv, ",http://www.wikidata.org/entity/Q{reference},");
        let _ = write!(csv, "{:040x},", row.wrapping_mul(2_654_435_761) as u64);
        if row % 11 != 4 {
            let _ = write!(csv, "A paper about the compound, part {row:06}");
        }
        csv.push(',');
        if row % 13 != 6 {
            let _ = write!(csv, "10.10{row:04}/abcd");
        }
        csv.push(',');
        if row % 18 != 9 {
            let _ = write!(csv, "{}", 1990 + (row % 36));
        }
        let _ = writeln!(csv, ",{reference}-{row:06}");
    }
    csv
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    use lotus_query::{ExportFormat, RowExporter};
    let rows = 200_000;
    let csv = payload(rows);
    let set = lotus_query::parse_compounds_columnar(csv.as_bytes())?;
    if set.row_count() != rows {
        return Err(format!("expected {rows} parsed rows, got {}", set.row_count()).into());
    }

    println!(
        "=== {rows} rows, source CSV {} bytes ({:.0} B/row) ===",
        csv.len(),
        csv.len() as f64 / rows as f64
    );

    for format in [ExportFormat::Csv, ExportFormat::Json, ExportFormat::Rdf] {
        let mut exporter = RowExporter::new(format, &set);
        let mut bytes = 0usize;
        let mut chunks = 0usize;
        while let Some(chunk) = exporter.next_chunk() {
            bytes += chunk.len();
            chunks += 1;
        }
        println!(
            "{:<5} {bytes:>12} bytes  {:>8.1} B/row  ({chunks} chunks)",
            format.log_name(),
            bytes as f64 / rows as f64
        );
    }
    Ok(())
}
