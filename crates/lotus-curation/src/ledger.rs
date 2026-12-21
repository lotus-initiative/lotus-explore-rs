// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! What earlier runs already asked to create.
//!
//! Neither the query index nor Wikidata's search knows about a batch that
//! has been generated but not yet submitted, or submitted minutes ago. Two
//! runs in that window would each emit the same `CREATE`. The ledger
//! remembers, per identifier, which batch first emitted the creation, and a
//! later run holds that row back instead of emitting it again.
//!
//! It is plain JSON so a curator can read it and delete an entry when a
//! batch was discarded rather than submitted. The caller supplies the batch
//! label, so this crate still has no clock.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::{CurationError, CurationResultRow, CurationStatus, property};

/// The identifiers a creation is recognised by: `InChIKey`, taxon name, DOI.
const IDENTIFYING: [&str; 3] = [property::INCHIKEY, property::SCIENTIFIC_NAME, property::DOI];

/// Creations emitted by earlier runs, keyed `P235=…`, `P225=…` or `P356=…`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreationLedger {
    /// Identifier → the batch that first emitted its creation.
    pub created: BTreeMap<String, String>,
}

impl CreationLedger {
    /// Read a ledger written by [`Self::to_json`].
    ///
    /// # Errors
    /// Returns [`CurationError::InvalidInput`] when the text is not a ledger.
    pub fn from_json(text: &str) -> Result<Self, CurationError> {
        serde_json::from_str(text)
            .map_err(|e| CurationError::InvalidInput(format!("not a curation ledger: {e}")))
    }

    /// The ledger as pretty JSON, one entry per line.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Hold `row` back when an earlier batch already creates one of its items.
    ///
    /// The row keeps its findings but loses its statements, and its note names
    /// the batch. Returns whether it was held back.
    pub fn hold_back(&self, row: &mut CurationResultRow) -> bool {
        let earlier: Vec<String> = creation_keys(row)
            .into_iter()
            .filter_map(|key| {
                self.created
                    .get(&key)
                    .map(|batch| format!("{key} in {batch}"))
            })
            .collect();
        if earlier.is_empty() {
            return false;
        }
        row.status = CurationStatus::PendingDependencies;
        row.quickstatements.clear();
        row.dependency_blocks.clear();
        if !row.note.is_empty() {
            row.note.push_str("; ");
        }
        let _ = write!(
            row.note,
            "already created by an earlier batch ({}); submit that batch and run again, or remove the entry from the ledger if it was discarded",
            earlier.join(", ")
        );
        true
    }

    /// Remember every creation `row` emits, under `batch`.
    ///
    /// An identifier already in the ledger keeps its first batch.
    pub fn record(&mut self, row: &CurationResultRow, batch: &str) {
        for key in creation_keys(row) {
            self.created.entry(key).or_insert_with(|| batch.to_owned());
        }
    }
}

/// The identifiers of every item `row` would create, as `P…=value` keys.
///
/// Accepts both block-per-element (CLI) and line-per-element (web) statement
/// slices by tracking `CREATE` state sequentially across each slice.
#[must_use]
pub fn creation_keys(row: &CurationResultRow) -> Vec<String> {
    let mut keys = Vec::new();
    for slice in [&row.dependency_blocks, &row.quickstatements] {
        let mut in_create = false;
        for line in slice.iter().flat_map(|element| element.lines()) {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed == "CREATE" {
                in_create = true;
                continue;
            }
            if !in_create {
                continue;
            }
            if !trimmed.starts_with("LAST|") {
                in_create = false;
                continue;
            }
            let mut parts = trimmed.split('|');
            let (Some("LAST"), Some(prop), Some(value)) =
                (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if !IDENTIFYING.contains(&prop) {
                continue;
            }
            let value = value.trim().trim_matches('"');
            let value = if prop == property::DOI {
                value.to_ascii_uppercase()
            } else {
                value.to_owned()
            };
            let key = format!("{prop}={value}");
            if !value.is_empty() && !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

#[cfg(test)]
#[path = "ledger/tests.rs"]
mod tests;
