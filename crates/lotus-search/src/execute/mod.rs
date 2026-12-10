// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Browser `wasm32` retry scheduling helpers.

#![expect(
    clippy::redundant_pub_crate,
    reason = "private module cannot use pub under unreachable_pub"
)]

pub(crate) mod wasm;
