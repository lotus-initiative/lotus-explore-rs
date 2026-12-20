// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Fetch the external frontend assets used by the web client.
//!
//! Two independent jobs, run in that order:
//!
//! - `vendor` caches `RDKit` and the Citation.js build under
//!   `public/assets/vendor`, keyed on the version each was fetched at;
//! - `ketcher` downloads the structure editor's release zip and lays it out
//!   under `public/assets/ketcher`.
//!
//! `http` holds what both share, and `pins` the reviewed version and SHA-256 of
//! everything fetched.
//!
//! The first failure stops the run and is reported, so a partially vendored tree
//! never looks complete: the assets on disk are the ones the last run finished
//! with, and this run says which fetch failed.
//!
//! The modules are `pub` so `unreachable_pub` and
//! `clippy::redundant_pub_crate` agree: in a binary crate they only leave a
//! private module alone if the items inside are reachable from the crate root.

pub mod http;
pub mod ketcher;
pub mod pins;
#[cfg(test)]
pub mod test_support;
pub mod vendor;

use reqwest::blocking::Client;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

/// Atomically replaces `dir` with `staging`, restoring `backup` if the swap fails.
///
/// # Errors
/// Returns an `io::Error` if renaming `dir` to `backup` or `staging` to `dir` fails.
pub fn atomic_swap_dir(staging: &Path, dir: &Path, backup: &Path) -> io::Result<()> {
    if dir.exists() {
        fs::rename(dir, backup)?;
    }
    if let Err(err) = fs::rename(staging, dir) {
        if backup.exists() {
            let _ = fs::rename(backup, dir);
        }
        let _ = fs::remove_dir_all(staging);
        return Err(err);
    }
    if backup.exists() {
        let _ = fs::remove_dir_all(backup);
    }
    Ok(())
}

/// Which half of asset fetching failed.
#[derive(Debug)]
enum FetchAssetsError {
    Vendor(String),
    Ketcher(String),
}

impl std::fmt::Display for FetchAssetsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Vendor(err) => write!(f, "could not vendor the curation assets: {err}"),
            Self::Ketcher(err) => write!(f, "could not fetch Ketcher: {err}"),
        }
    }
}

impl std::error::Error for FetchAssetsError {}

/// Fetch everything the web client needs, stopping at the first failure.
fn run(
    client: &Client,
    vendor_target: &vendor::VendorTarget,
    ketcher_target: &ketcher::KetcherTarget,
) -> Result<(), FetchAssetsError> {
    vendor::fetch_curation_assets(client, vendor_target)
        .map_err(|e| FetchAssetsError::Vendor(e.to_string()))?;
    ketcher::fetch_ketcher(client, ketcher_target)
        .map_err(|e| FetchAssetsError::Ketcher(e.to_string()))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(120))
        .build()?;
    run(
        &client,
        &vendor::VendorTarget::from_env(),
        &ketcher::KetcherTarget::from_env(),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
