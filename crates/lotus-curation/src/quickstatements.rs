// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::{CurationResultRow, QuickStatementsBundle};

/// Escape a value for a `QuickStatements` scalar.
///
/// The format is pipe-separated with `"`-quoted scalars, and a value containing
/// a quote or a newline will otherwise end the scalar early, so the rest of it
/// is read as though it were further properties -- a compound called `Say "hi"`
/// would write a property named `hi`.
#[must_use]
pub fn escape_quickstatements(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '|' => out.push(' '),
            c if c.is_control() => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

/// Bundle a batch of curated rows into statements ready to paste.
///
/// Dependencies are deduplicated and separated from the rows that need them,
/// because a `QuickStatements` run stops at the first failure: a taxon that has
/// to exist before the occurrence statement cannot be submitted in the same
/// block as the statement that uses it.
#[must_use]
pub fn build_quickstatements_bundle(results: &[CurationResultRow]) -> QuickStatementsBundle {
    let mut seen_dependency_blocks = HashSet::<&str>::with_capacity(results.len());
    let mut dependencies = String::new();
    for block in results.iter().flat_map(|r| r.dependency_blocks.iter()) {
        let block = block.as_str();
        if !block.trim().is_empty() && seen_dependency_blocks.insert(block) {
            if !dependencies.is_empty() {
                dependencies.push_str("\n\n");
            }
            dependencies.push_str(block);
        }
    }

    let mut main = String::new();
    for (row_idx, row) in results
        .iter()
        .filter(|r| !r.quickstatements.is_empty())
        .enumerate()
    {
        if row_idx > 0 {
            main.push_str("\n\n");
        }
        for (line_idx, line) in row.quickstatements.iter().enumerate() {
            if line_idx > 0 {
                main.push('\n');
            }
            main.push_str(line);
        }
    }

    QuickStatementsBundle {
        dependencies: std::sync::Arc::<str>::from(quickstatements_v1(&dependencies)),
        main: std::sync::Arc::<str>::from(quickstatements_v1(&main)),
    }
}

/// The commands in `text` as `QuickStatements` V1 reads them.
///
/// One command per line, no indentation, and no `#` lines. A single blank line
/// still separates one row's commands from the next, for the reviewer; V1
/// skips blank lines.
///
/// The rows carry `## name` headings and indented `LAST` lines so a reviewer
/// can read them. V1 has no `#` comment syntax (its only comments are
/// `/* … */` after a command), so a heading line pasted as-is is a malformed
/// command. The bundle is what gets copied and linked, so it is cleaned here,
/// once, for every front end.
#[must_use]
pub fn quickstatements_v1(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('#') {
            continue;
        }
        if line.is_empty() {
            gap = !out.is_empty();
            continue;
        }
        if !out.is_empty() {
            out.push_str(if gap { "\n\n" } else { "\n" });
        }
        gap = false;
        out.push_str(line);
    }
    out
}

struct FirstCreate {
    row_idx: usize,
    create_idx: usize,
    seen_lines: Option<HashSet<String>>,
}

/// Create each new compound once per batch, however many rows name it.
///
/// A row for a compound Wikidata does not have carries a `CREATE` with its
/// occurrence inside it, because only `LAST` can point at an item that has no
/// QID yet. Two rows for one new compound -- the same molecule in two taxa --
/// therefore made two `CREATE`s, and pasting them made two items with one
/// `InChIKey`. The first row for each key keeps its `CREATE` and gains every
/// later row's `P703` occurrence line; the later rows keep no statements and
/// say where theirs went.
///
/// Works on both shapes the front ends emit: one block per element (the CLI's
/// `## name\nCREATE\n  LAST|...`) and one line per element (the web app's).
pub fn merge_new_compound_creates(rows: &mut [CurationResultRow]) {
    let mut first_for_key = std::collections::HashMap::<String, FirstCreate>::new();
    for idx in 0..rows.len() {
        let Some((head, tail)) = rows.split_at_mut_checked(idx) else {
            break;
        };
        let Some(later) = tail.first_mut() else {
            break;
        };
        if !matches!(
            later.status,
            crate::CurationStatus::NewCompound | crate::CurationStatus::PendingDependencies
        ) || later.wikidata_qid.is_some()
        {
            continue;
        }
        let Some(key_ref) = later.inchikey.as_deref().filter(|k| !k.trim().is_empty()) else {
            continue;
        };
        let Some(later_create_idx) = create_at(&later.quickstatements) else {
            continue;
        };
        let Some(entry) = first_for_key.get_mut(key_ref) else {
            first_for_key.insert(
                key_ref.to_owned(),
                FirstCreate {
                    row_idx: idx,
                    create_idx: later_create_idx,
                    seen_lines: None,
                },
            );
            continue;
        };
        let Some(first_row) = head.get_mut(entry.row_idx) else {
            continue;
        };
        let seen = entry.seen_lines.get_or_insert_with(|| {
            first_row
                .quickstatements
                .iter()
                .flat_map(|element| element.lines())
                .map(|line| line.trim().to_owned())
                .collect()
        });

        let mut had_occurrence = false;
        let mut new_lines = Vec::new();
        for line in later
            .quickstatements
            .iter()
            .flat_map(|element| element.lines())
            .map(str::trim)
            .filter(|line| line.starts_with(OCCURRENCE_PREFIX))
        {
            had_occurrence = true;
            if !seen.contains(line) {
                let owned = line.to_owned();
                seen.insert(owned.clone());
                new_lines.push(owned);
            }
        }
        later.quickstatements.clear();
        append_to_create(&mut first_row.quickstatements, entry.create_idx, new_lines);
        let first_name = first_row.input.name.trim();
        if !later.note.is_empty() {
            later.note.push_str("; ");
        }
        if had_occurrence {
            let _ = write!(
                later.note,
                "the same new compound as \"{first_name}\"; its occurrence is in that row's statements"
            );
        } else {
            let _ = write!(
                later.note,
                "the same new compound as \"{first_name}\"; duplicate CREATE omitted"
            );
        }
    }
}

/// `LAST|P703|`: an occurrence line for the item a `CREATE` just made.
const OCCURRENCE_PREFIX: &str = "LAST|P703|";

/// The index of the element that holds the row's `CREATE`.
fn create_at(statements: &[String]) -> Option<usize> {
    statements
        .iter()
        .position(|element| element.lines().any(|line| line.trim() == "CREATE"))
}

/// Append pre-deduplicated `new_lines` to the `CREATE` at `create_idx`.
fn append_to_create(statements: &mut Vec<String>, create_idx: usize, new_lines: Vec<String>) {
    if new_lines.is_empty() {
        return;
    }
    let Some(element) = statements.get_mut(create_idx) else {
        return;
    };
    if element.contains('\n') {
        for line in new_lines {
            element.push_str("\n  ");
            element.push_str(&line);
        }
    } else {
        let run_end = statements
            .iter()
            .skip(create_idx + 1)
            .take_while(|element| element.trim_start().starts_with("LAST|"))
            .count();
        let insert_at = create_idx + 1 + run_end;
        statements.splice(insert_at..insert_at, new_lines);
    }
}

/// Reference QID for `S887` (`inferred from SMILES`).
pub const QS_REF_INFERRED_FROM_SMILES: &str = "Q113907573";
/// Reference QID for `S887` (`inferred from isomeric SMILES`).
const QS_REF_INFERRED_FROM_ISOMERIC_SMILES: &str = "Q123282952";

/// Format a Wikidata `QuickStatements` mass statement using the dalton unit (`U483261`),
/// with an `S887` `inferred from SMILES` reference (`Q113907573`).
///
/// Returns an empty string when `mass` is non-finite or non-positive.
#[must_use]
pub fn qs_mass_statement(subject: &str, mass: f64) -> String {
    if !mass.is_finite() || mass <= 0.0 {
        return String::new();
    }
    format!(
        "{subject}|{}|+{mass:.6}U483261|S887|{QS_REF_INFERRED_FROM_SMILES}",
        crate::property::EXACT_MASS
    )
}

/// Build a `QuickStatements` statement with `S887` reference(s), e.g.
/// `subject|prop|"value"|S887|Q113907573`.
#[must_use]
pub fn qs_statement_with_refs(subject: &str, prop: &str, value: &str, refs: &[&str]) -> String {
    let mut stmt = format!("{subject}|{prop}|\"{}\"", escape_quickstatements(value));
    for r in refs {
        stmt.push_str("|S887|");
        stmt.push_str(r);
    }
    stmt
}

/// Build a canonical SMILES (`P233`) statement, attaching `S887` `inferred from
/// isomeric SMILES` when an isomeric SMILES is also present.
#[must_use]
pub fn qs_canonical_smiles_statement(
    subject: &str,
    canonical_smiles: &str,
    has_isomeric: bool,
) -> String {
    if has_isomeric {
        qs_statement_with_refs(
            subject,
            crate::property::CANONICAL_SMILES,
            canonical_smiles,
            &[QS_REF_INFERRED_FROM_ISOMERIC_SMILES],
        )
    } else {
        format!(
            "{subject}|{}|\"{}\"",
            crate::property::CANONICAL_SMILES,
            escape_quickstatements(canonical_smiles)
        )
    }
}

/// Build an `InChI` (`P234`) statement with an `inferred from SMILES` reference.
#[must_use]
pub fn qs_inchi_statement(subject: &str, inchi: &str) -> String {
    qs_statement_with_refs(
        subject,
        crate::property::INCHI,
        inchi,
        &[QS_REF_INFERRED_FROM_SMILES],
    )
}

/// Build an `InChIKey` (`P235`) statement with an `inferred from SMILES` reference.
#[must_use]
pub fn qs_inchikey_statement(subject: &str, inchikey: &str) -> String {
    qs_statement_with_refs(
        subject,
        crate::property::INCHIKEY,
        inchikey,
        &[QS_REF_INFERRED_FROM_SMILES],
    )
}

/// Build an isomeric SMILES (`P2017`) statement without any `S887` reference.
#[must_use]
pub fn qs_isomeric_smiles_statement(subject: &str, isomeric_smiles: &str) -> String {
    format!(
        "{subject}|{}|\"{}\"",
        crate::property::ISOMERIC_SMILES,
        escape_quickstatements(isomeric_smiles)
    )
}

#[cfg(test)]
#[path = "quickstatements/tests.rs"]
mod tests;
