// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit-level regression tests for `lotus-model`.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::float_cmp,
    clippy::unreadable_literal,
    unused_crate_dependencies
)]

mod columnar;
mod criteria;
mod endpoints;
mod hex;
mod identify;
mod percent;
mod reference;
mod stats;
mod stats_from_entries;
mod stats_spelling;
mod structure;
mod taxon_nomenclature;
mod utc;
mod validate;
