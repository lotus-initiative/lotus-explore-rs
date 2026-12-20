// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests restored from inline module suites covering the public API of `lotus-search`.

mod client;
mod error;
mod execute;
#[cfg(all(feature = "reqwest", not(target_arch = "wasm32")))]
mod reqwest_client;
mod result;
mod search;
#[cfg(feature = "testing")]
mod stream;
#[cfg(feature = "testing")]
mod testing;
