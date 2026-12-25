// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `lotus curate` — check a TSV of findings against Wikidata.
//!
//! Nothing here writes to Wikidata. The output is a set of `QuickStatements` that
//! a curator reviews and submits, and there is no flag that submits for them:
//! running the command twice cannot double-submit anything, because running it
//! submits nothing.

mod report;
mod runner;

use std::io::{self, Read as _, Write};
use std::process::ExitCode;

use clap::ValueEnum;

#[cfg(test)]
use report::status_key;
use report::write_report;
use runner::{curate_findings, should_warn_about_unchecked, unchecked_count};

#[cfg(test)]
use runner::{
    collect_report_statements, convertible_smiles, curate_findings_online, curate_row,
    not_checked_row,
};

/// What `curate` does with a set of rows.
#[derive(Debug, clap::Args)]
pub struct CurateArgs {
    /// TSV or CSV table with `name` and `smiles` columns, and optionally `taxon`
    /// and `doi`. Reads stdin when omitted or `-`.
    #[arg(value_name = "TABLE")]
    pub input: Option<String>,

    /// Write the `QuickStatements` here rather than to stdout.
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<std::path::PathBuf>,

    /// How the report is written.
    #[arg(long, value_enum, default_value_t = ReportFormat::Table)]
    pub format: ReportFormat,

    /// Suppress the reminders on stderr: that nothing has been submitted, and how
    /// many rows were not looked up.
    ///
    /// Nothing is ever submitted. This only silences the reminders, for when the
    /// output is being piped somewhere that reads stderr as noise. Both are
    /// status, not error, so both go. There is
    /// deliberately no flag that submits: writing to Wikidata is a decision
    /// with a person attached to it, and a batch of a few hundred statements
    /// arriving from a shell script at 3am is not one.
    #[arg(long)]
    pub quiet: bool,

    /// Log to stderr: error, warn, info, debug.
    #[arg(long, value_enum, default_value_t = LogLevel::Error)]
    pub log: LogLevel,

    /// Do not contact Wikidata, and report every row as not looked up.
    ///
    /// Wikidata needs a structure converted to an `InChIKey` before it can be
    /// matched at all, and that conversion is a network call, so a run makes two
    /// or more per row. This skips all of it.
    ///
    /// Every non-revised row is reported as `not_checked`, not as `new` (rows
    /// with `status = revised` report `existing_updates` and suppress `CREATE`
    /// statements). A row that was never looked up has not been shown to be
    /// absent, and the difference between "I did not look" and "it is not
    /// there" is the difference between an honest report and a duplicate
    /// submission.
    #[arg(long)]
    pub offline: bool,

    /// Remember the items this run creates in FILE, and hold back rows that an
    /// earlier run already creates.
    ///
    /// Neither the query index nor Wikidata's search knows about a batch that
    /// has not been submitted yet, so two runs in that window would each create
    /// the same item. The file is JSON; delete an entry when its batch was
    /// discarded instead of submitted. A missing file is an empty ledger.
    #[arg(long, value_name = "FILE")]
    pub ledger: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ReportFormat {
    Table,
    Tsv,
    Json,
    Jsonl,
}

pub use crate::args::LogLevel;

/// What curation would do to each row.
#[derive(Debug, Clone, PartialEq)]
pub struct CuratedReport {
    /// One entry per input row, in the order they were read.
    pub rows: Vec<lotus_curation::CurationResultRow>,
    /// `QuickStatements` a curator would submit, deduplicated and in order.
    pub statements: Vec<String>,
    /// The LOTUS paper, which every result should cite.
    pub citation: &'static str,
}

pub async fn run(args: &CurateArgs) -> anyhow::Result<ExitCode> {
    let mut stderr = io::stderr();
    run_with_err(args, &mut stderr).await
}

pub async fn run_with_err(
    args: &CurateArgs,
    err: &mut (impl Write + Send),
) -> anyhow::Result<ExitCode> {
    let Some(unique) = load_unique_findings(args, err)? else {
        return Ok(ExitCode::FAILURE);
    };

    if !args.quiet {
        let _ = writeln!(
            err,
            "lotus: nothing has been submitted. These are statements for a \
             person to read and submit."
        );
    }

    if matches!(args.log, LogLevel::Info | LogLevel::Debug) && !args.quiet {
        let _ = writeln!(
            err,
            "lotus: [info] curating {} unique row(s) (offline={})",
            unique.len(),
            args.offline
        );
    }

    let mut report = curate_findings(&unique, args.offline).await?;
    let ledger = finalize_report(&mut report, args.ledger.as_ref(), args.offline)?;

    if args.log == LogLevel::Debug && !args.quiet {
        let _ = writeln!(
            err,
            "lotus: [debug] generated {} statement block(s)",
            report.statements.len()
        );
    }

    let unchecked = unchecked_count(&report);
    if should_warn_about_unchecked(unchecked, args.quiet) {
        let _ = writeln!(err, "lotus: {unchecked} row(s) were not looked up");
    }

    write_curate_outputs(args, &report, ledger)?;
    Ok(ExitCode::SUCCESS)
}

fn load_unique_findings(
    args: &CurateArgs,
    err: &mut impl Write,
) -> anyhow::Result<Option<Vec<lotus_curation::CurationInputRow>>> {
    let input = match args.input.as_deref() {
        None | Some("-") => {
            let mut buffer = String::new();
            io::stdin().read_to_string(&mut buffer)?;
            buffer
        }
        Some(path) => std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("could not read {path}: {e}"))?,
    };

    let findings = lotus_curation::parse_tabular(&input)?;
    if findings.is_empty() {
        let _ = writeln!(err, "lotus: no usable rows in the input");
        return Ok(None);
    }

    let mut seen = std::collections::HashSet::new();
    let total = findings.len();
    let unique: Vec<lotus_curation::CurationInputRow> = findings
        .into_iter()
        .filter(|f| seen.insert(lotus_curation::row_uniqueness_key(f)))
        .collect();
    let duplicates = total - unique.len();
    if duplicates > 0 {
        let _ = writeln!(err, "lotus: {duplicates} duplicate row(s) ignored");
    }
    Ok(Some(unique))
}

fn write_curate_outputs(
    args: &CurateArgs,
    report: &CuratedReport,
    ledger: Option<(&std::path::PathBuf, lotus_curation::CreationLedger)>,
) -> anyhow::Result<()> {
    if let Some(path) = &args.output {
        crate::atomic_write::write_with_atomic(path, |writer| {
            write_report(writer, report, args.format)
        })?;
    } else {
        let stdout = io::stdout();
        let mut handle = io::BufWriter::new(stdout.lock());
        write_report(&mut handle, report, args.format)?;
        handle.flush()?;
    }

    // Written last so a failed report never claims creations; skipped under --offline.
    if !args.offline
        && let Some((path, ledger)) = ledger
    {
        crate::atomic_write::write_with_atomic(path, |writer| {
            writer.write_all(ledger.to_json().as_bytes())?;
            writer.write_all(b"\n")?;
            Ok(())
        })?;
    }
    Ok(())
}

fn finalize_report<'a>(
    report: &mut CuratedReport,
    ledger_path: Option<&'a std::path::PathBuf>,
    offline: bool,
) -> anyhow::Result<Option<(&'a std::path::PathBuf, lotus_curation::CreationLedger)>> {
    match ledger_path {
        Some(path) => Ok(Some((path, apply_ledger(path, report, offline)?))),
        None => {
            lotus_curation::merge_new_compound_creates(&mut report.rows);
            report.statements = runner::collect_report_statements(&report.rows);
            Ok(None)
        }
    }
}

/// Hold back the rows an earlier run already creates, and record this run's.
///
/// An offline run only reads the ledger: its statements are drafts from an
/// unchecked row, and recording them would hold back the checked run.
fn apply_ledger(
    path: &std::path::Path,
    report: &mut CuratedReport,
    offline: bool,
) -> anyhow::Result<lotus_curation::CreationLedger> {
    let mut ledger = match std::fs::read_to_string(path) {
        Ok(text) => lotus_curation::CreationLedger::from_json(&text)
            .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => lotus_curation::CreationLedger::default(),
        Err(e) => anyhow::bail!("could not read {}: {e}", path.display()),
    };
    let batch = format!("run {}", crate::clock::now_iso_utc());
    // Check every row against the ledger as it stood before this run, so rows
    // in the same batch that share a new DOI or taxon are not held back by one
    // another. Merge surviving duplicate compound creates before recording.
    let prior = ledger.clone();
    for row in &mut report.rows {
        prior.hold_back(row);
    }
    lotus_curation::merge_new_compound_creates(&mut report.rows);
    if !offline {
        for row in &report.rows {
            ledger.record(row, &batch);
        }
    }
    report.statements = runner::collect_report_statements(&report.rows);
    Ok(ledger)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
