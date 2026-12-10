// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Columnar result set storage, filtering, sorting, and interning.

mod bits;
mod columns;
mod finalize;
mod ingest;
mod interns;
mod ordering;
mod query;
mod read;
mod statements;
mod table;

use std::sync::atomic::{AtomicU64, Ordering};

pub use bits::Bitmask;
pub use columns::SparseStrings;
pub use ingest::{ColumnarBuilder, RawRow};
pub use interns::{QidDictionary, qid_text, write_qid};
pub use query::{FilterPlan, FilterSpec, Range, contains_folded, folded};
pub use statements::StatementId;
pub use table::ColumnarResultSet;

/// Sentinel dictionary ID denoting an absent column value.
pub const NO_VALUE: u32 = u32::MAX;

const NO_MASS: f64 = f64::NAN;
const QID_BUF_LEN: usize = 16;

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

fn next_generation() -> u64 {
    NEXT_GENERATION.fetch_add(1, Ordering::Relaxed)
}

fn slot_to_id(slot: usize) -> u32 {
    u32::try_from(slot).unwrap_or(NO_VALUE)
}

fn trim_opt(value: Option<&str>) -> Option<&str> {
    value.and_then(crate::non_empty)
}
