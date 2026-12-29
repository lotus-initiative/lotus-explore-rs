// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Handlers for `lotus export` and `lotus export-pubchem-tree`.

use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;

use lotus_export::pubchem_tree::{PUBCHEM_TREE_QUERY_COUNT, PubchemTreeOptions, run_pubchem_tree};

use crate::args::{ExportArgs, ExportPubchemTreeArgs};
use crate::clock::{current_year, now_iso_utc};

/// Character width of the visual progress bar (`[====>---]`).
const PROGRESS_BAR_WIDTH: usize = 40;
const PROGRESS_BAR_WIDTH_U64: u64 = 40;

/// Transient single-line `stderr` progress bar for multi-query exports.
pub struct ExportProgress<W> {
    pub writer: W,
    is_terminal: bool,
    completed: u64,
    total: u64,
}

impl<W: Write> ExportProgress<W> {
    pub const fn new(writer: W, is_terminal: bool, total: u64) -> Self {
        Self {
            writer,
            is_terminal,
            completed: 0,
            total,
        }
    }

    pub fn step(&mut self, table: &'static str) {
        if self.is_terminal && self.total > 0 {
            let completed = self.completed.min(self.total);
            let filled = usize::try_from((completed * PROGRESS_BAR_WIDTH_U64) / self.total)
                .unwrap_or(PROGRESS_BAR_WIDTH);
            let rest = PROGRESS_BAR_WIDTH.saturating_sub(filled);
            let _ = write!(
                self.writer,
                "\r\x1b[2K[\x1b[36m{:=<filled$}>\x1b[34m{:->rest$}\x1b[0m] {}/{} Fetching {table}",
                "", "", completed, self.total
            );
            let _ = self.writer.flush();
        }
        self.completed = self.completed.saturating_add(1);
    }

    pub fn finish(&mut self) {
        if self.is_terminal {
            let _ = write!(self.writer, "\r\x1b[2K");
            let _ = self.writer.flush();
        }
    }
}

/// Export the full LOTUS compound–taxon–reference graph as `frozen.csv` and
/// `frozen_metadata.csv`, written to a directory the caller picks.
///
/// No filters: this is the bulk exporter, the same source as
/// `lotus_exporter.py`, and it writes everything it can fetch. The year and
/// timestamp the files carry come from the flags (or the clock), and this
/// function is where the native file I/O lives — `run_lotus_exporter` itself
/// performs none, so it stays wasm-clean.
pub async fn export(args: ExportArgs) -> anyhow::Result<ExitCode> {
    let year = args.year.unwrap_or_else(current_year);
    let now = match args.now {
        Some(raw) => {
            crate::clock::parse_iso_utc(&raw)?;
            raw
        }
        None => now_iso_utc(),
    };

    let http = lotus_search::reqwest_client::ReqwestClient::new()?;
    let endpoint = lotus_search::Endpoint::new(lotus_search::Service::Qlever);

    let stderr = io::stderr();
    let is_terminal = stderr.is_terminal();
    let mut progress = ExportProgress::new(
        stderr,
        is_terminal,
        lotus_export::pipeline::EXPORT_QUERY_COUNT,
    );
    let output_dir = args
        .output
        .as_deref()
        .unwrap_or_else(|| std::path::Path::new("."));
    let options = lotus_export::pipeline::PipelineOptions {
        endpoint,
        now: &now,
        year,
    };
    let result = run_export_to_dir(&http, &options, output_dir, &mut progress).await;
    progress.finish();
    let summary = result?;

    let frozen_path = output_dir.join("frozen.csv");
    let metadata_path = output_dir.join("frozen_metadata.csv");
    eprintln!(
        "lotus: wrote {} rows ({} compounds, {} taxa, {} references) to {} and {}",
        summary.rows_written,
        summary.compounds,
        summary.taxa,
        summary.references,
        frozen_path.display(),
        metadata_path.display(),
    );
    Ok(ExitCode::SUCCESS)
}

/// Writer wrapper that computes a streaming SHA-256 digest of all written bytes.
pub struct HashingWriter<W> {
    inner: W,
    hasher: sha2::Sha256,
}

impl<W> HashingWriter<W> {
    pub fn new(inner: W) -> Self {
        use sha2::Digest as _;
        Self {
            inner,
            hasher: sha2::Sha256::new(),
        }
    }

    fn finish(self) -> (W, String) {
        use sha2::Digest as _;
        let mut hex = String::with_capacity(64);
        lotus_model::push_hex_lower(&mut hex, &self.hasher.finalize());
        (self.inner, hex)
    }
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        use sha2::Digest as _;
        let written = self.inner.write(buf)?;
        if let Some(slice) = buf.get(..written) {
            self.hasher.update(slice);
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Stream `frozen.csv` directly into a same-directory temporary file, sync and
/// persist it atomically, then write `frozen_metadata.csv` atomically.
pub async fn run_export_to_dir<H: lotus_search::Http, W: Write>(
    http: &H,
    options: &lotus_export::pipeline::PipelineOptions<'_>,
    output_dir: &std::path::Path,
    progress: &mut ExportProgress<W>,
) -> anyhow::Result<lotus_export::pipeline::ExportSummary> {
    let frozen_path = output_dir.join("frozen.csv");
    let metadata_path = output_dir.join("frozen_metadata.csv");

    let mut frozen_writer =
        HashingWriter::new(crate::atomic_write::LazyAtomicWriter::new(&frozen_path));
    let (metadata_csv, summary) = lotus_export::pipeline::run_lotus_exporter_to_writer(
        http,
        options,
        &mut frozen_writer,
        |table| progress.step(table),
    )
    .await?;

    let (lazy_writer, frozen_sha256) = frozen_writer.finish();
    lazy_writer.finish()?;
    let metadata_sha256 = lotus_export::pipeline::sha256_hex(metadata_csv.as_bytes());
    crate::atomic_write::write_bytes_atomic(&metadata_path, metadata_csv.as_bytes())?;
    write_snapshot_provenance(
        options,
        &summary,
        output_dir,
        frozen_sha256,
        metadata_sha256,
    )?;
    Ok(summary)
}

/// Write `frozen.manifest.json` and `frozen.SHA256SUMS` beside the export, so
/// the files say where, when and how they were made and can be verified.
fn write_snapshot_provenance(
    options: &lotus_export::pipeline::PipelineOptions<'_>,
    summary: &lotus_export::pipeline::ExportSummary,
    output_dir: &std::path::Path,
    frozen_sha256: String,
    metadata_sha256: String,
) -> anyhow::Result<()> {
    use lotus_export::pipeline::SnapshotFile;

    let mut files = vec![
        SnapshotFile {
            name: "frozen.csv".to_owned(),
            sha256: frozen_sha256,
        },
        SnapshotFile {
            name: "frozen_metadata.csv".to_owned(),
            sha256: metadata_sha256,
        },
    ];
    let tool = concat!("lotus ", env!("CARGO_PKG_VERSION"));
    let manifest = lotus_export::pipeline::snapshot_manifest(options, summary, &files, tool);
    crate::atomic_write::write_bytes_atomic(
        &output_dir.join("frozen.manifest.json"),
        manifest.as_bytes(),
    )?;
    files.push(SnapshotFile {
        name: "frozen.manifest.json".to_owned(),
        sha256: lotus_export::pipeline::sha256_hex(manifest.as_bytes()),
    });
    crate::atomic_write::write_bytes_atomic(
        &output_dir.join("frozen.SHA256SUMS"),
        lotus_export::pipeline::sha256sums(&files).as_bytes(),
    )?;
    Ok(())
}

/// Build `PubChem`-format trees (biological, chemical, `NPClassifier`) as `JSON`,
/// writing six files to an output directory. No network transport beyond the
/// SPARQL endpoint and the `NPClassifier` cache fetch.
pub async fn export_pubchem_tree(args: ExportPubchemTreeArgs) -> anyhow::Result<ExitCode> {
    let now = match args.now {
        Some(raw) => {
            crate::clock::parse_iso_utc(&raw)?;
            raw
        }
        None => now_iso_utc(),
    };

    let http = lotus_search::reqwest_client::ReqwestClient::new()?;
    let endpoint = lotus_search::Endpoint::new(lotus_search::Service::Qlever);

    let stderr = io::stderr();
    let is_terminal = stderr.is_terminal();
    let mut progress = ExportProgress::new(stderr, is_terminal, PUBCHEM_TREE_QUERY_COUNT);
    let result = run_pubchem_tree(
        &http,
        &PubchemTreeOptions {
            endpoint,
            now: &now,
            npclassifier_cache_url: args.npclassifier_cache_url.as_deref(),
        },
        |table| progress.step(table),
    )
    .await;
    progress.finish();
    let outputs = result?;

    let output_dir = args
        .output
        .as_deref()
        .unwrap_or_else(|| std::path::Path::new("."));
    write_pubchem_trees(output_dir, &outputs)?;

    Ok(ExitCode::SUCCESS)
}

/// Write all six `PubChem` tree JSON files into `output_dir` atomically.
pub fn write_pubchem_trees(
    output_dir: &std::path::Path,
    outputs: &lotus_export::pubchem_tree::PubchemTreeOutputs,
) -> anyhow::Result<()> {
    let write = |name: &str, content: &str| -> anyhow::Result<()> {
        let path = output_dir.join(name);
        crate::atomic_write::write_bytes_atomic(&path, content.as_bytes())?;
        eprintln!("lotus: wrote {} bytes to {}", content.len(), path.display());
        Ok(())
    };

    write("lotus_biological_tree.json", &outputs.biological_full)?;
    write("lotus_chemical_tree.json", &outputs.chemical_full)?;
    write("lotus_npclassifier_tree.json", &outputs.npclassifier_full)?;
    write(
        "lotus_biological_tree_pubchem.json",
        &outputs.biological_pubchem,
    )?;
    write(
        "lotus_chemical_tree_pubchem.json",
        &outputs.chemical_pubchem,
    )?;
    write(
        "lotus_npclassifier_tree_pubchem.json",
        &outputs.npclassifier_pubchem,
    )?;

    Ok(())
}
