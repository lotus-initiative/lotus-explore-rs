// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Chunked row serialization for CSV, SPARQL JSON, and RDF Turtle exports.

mod formats;
mod tabular;
mod triples;

use std::fmt::Write as _;

use lotus_model::ColumnarResultSet;

pub use formats::{ExportFormat, sanitize_download_filename};
use tabular::{row_cells, write_csv_row, write_json_row};
use triples::{TURTLE_PREAMBLE, write_turtle_row};

const CHUNK_TARGET_BYTES: usize = 64 * 1024;
const CHUNK_INIT_CAP: usize = CHUNK_TARGET_BYTES + CHUNK_TARGET_BYTES / 8;

const EXPORT_COLUMNS: [&str; 13] = [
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportPhase {
    Preamble,
    Rows,
    Done,
}

/// Chunked serializer turning a `ColumnarResultSet` into CSV, SPARQL JSON, or RDF/Turtle.
#[derive(Debug)]
pub struct RowExporter<'a> {
    format: ExportFormat,
    set: &'a ColumnarResultSet,
    cursor: usize,
    total_rows: usize,
    phase: ExportPhase,
    buf: String,
}

impl<'a> RowExporter<'a> {
    /// Creates an exporter over `set` in `format`.
    #[must_use]
    pub fn new(format: ExportFormat, set: &'a ColumnarResultSet) -> Self {
        Self {
            format,
            set,
            cursor: 0,
            total_rows: set.row_count(),
            phase: ExportPhase::Preamble,
            buf: String::with_capacity(CHUNK_INIT_CAP),
        }
    }

    /// Produces the next output chunk, or `None` once the complete document has been emitted.
    pub fn next_chunk(&mut self) -> Option<String> {
        loop {
            match self.phase {
                ExportPhase::Done => return None,
                ExportPhase::Preamble => {
                    self.phase = ExportPhase::Rows;
                    self.write_preamble();
                    if !self.buf.is_empty() {
                        return Some(self.drain_chunk());
                    }
                }
                ExportPhase::Rows => {
                    if self.cursor >= self.total_rows {
                        if self.format == ExportFormat::Json {
                            self.buf.push_str("]}}");
                        }
                        self.phase = ExportPhase::Done;
                        return (!self.buf.is_empty()).then(|| self.drain_chunk());
                    }
                    let row = self.cursor;
                    self.cursor += 1;
                    self.write_row(row);
                    if self.buf.len() >= CHUNK_TARGET_BYTES {
                        return Some(self.drain_chunk());
                    }
                }
            }
        }
    }

    /// Streams every chunk sequentially into `sink`.
    pub fn for_each_chunk(&mut self, mut sink: impl FnMut(&str)) {
        while let Some(chunk) = self.next_chunk() {
            sink(&chunk);
        }
    }

    fn drain_chunk(&mut self) -> String {
        std::mem::replace(&mut self.buf, String::with_capacity(CHUNK_INIT_CAP))
    }

    fn write_preamble(&mut self) {
        match self.format {
            ExportFormat::Csv => {
                self.buf.push_str(&EXPORT_COLUMNS.join(","));
                self.buf.push('\n');
            }
            ExportFormat::Json => {
                self.buf.push_str("{\"head\":{\"vars\":[");
                for (idx, col) in EXPORT_COLUMNS.iter().enumerate() {
                    if idx > 0 {
                        self.buf.push(',');
                    }
                    let _ = write!(self.buf, "\"{col}\"");
                }
                self.buf.push_str("]},\"results\":{\"bindings\":[");
            }
            ExportFormat::Rdf => self.buf.push_str(TURTLE_PREAMBLE),
        }
    }

    fn write_row(&mut self, row: usize) {
        match self.format {
            ExportFormat::Csv => write_csv_row(&mut self.buf, &row_cells(self.set, row)),
            ExportFormat::Json => write_json_row(&mut self.buf, row, &row_cells(self.set, row)),
            ExportFormat::Rdf => write_turtle_row(&mut self.buf, self.set, row),
        }
    }
}
