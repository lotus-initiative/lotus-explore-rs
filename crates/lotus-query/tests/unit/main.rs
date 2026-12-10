// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit-level regression tests for `lotus-query`.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::float_cmp,
    clippy::unreadable_literal,
    unused_crate_dependencies
)]

mod bulk_export;
mod export;
mod export_log_name;
mod export_rows;
mod parse;
mod query;
mod query_inspect;
