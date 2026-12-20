// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The versions of third-party code the site ships, and the SHA-256 of every
//! byte of it that runs in the browser.
//!
//! The editor, the chemistry toolkit and the citation formatter all execute on
//! the official site with the page's privileges. Fetching them from `@latest`,
//! `releases/latest` or a moving branch meant every deploy shipped whatever the
//! upstream had published that minute, unreviewed. Each one is now pinned here,
//! and a download whose digest does not match is refused before it is written.
//!
//! To move a pin, download the new files, check them, and replace the version and
//! digests below in one commit. A version that is not pinned can still be fetched
//! for local experiments with `LOTUS_ALLOW_UNPINNED_ASSETS=1`; the deploy workflow
//! never sets it.
//!
//! Licence texts are not hashed: they do not execute, and their upstream copies
//! are edited for formatting often enough that a digest would only break builds.

use sha2::{Digest, Sha256};

use super::http::setting;

/// `@rdkit/rdkit` on npm. The digests are of `package/dist/*` in the npm tarball,
/// which is what unpkg serves byte for byte.
pub const RDKIT_VERSION: &str = "2026.9.3";
const RDKIT_DIGESTS: &[(&str, &str)] = &[
    (
        "RDKit_minimal.js",
        "e6ba26be4e7c14935fade921d7576cb9a4f81741ad7575cc3e69435bf9330ed8",
    ),
    (
        "RDKit_minimal.wasm",
        "64836395649f16aa1247341f0ec6b2fabb023fd86f2e6a70744559c472e38dfb",
    ),
];

/// The `WDscholia/scholia` commit whose Citation.js build is vendored.
pub const SCHOLIA_COMMIT: &str = "8c8fc09deb30033b9cf617f34815a878b3c60cc7";
const SCHOLIA_DIGESTS: &[(&str, &str)] = &[(
    "citation.js",
    "927c16d64822bab78ec14a43625ef08d27493ec1f902e2d5e2b66149111731ca",
)];

/// The `epam/ketcher` standalone release.
pub const KETCHER_VERSION: &str = "3.21.0";
/// SHA-256 of `ketcher-standalone-3.21.0.zip` from the GitHub release.
pub const KETCHER_ZIP_SHA256: &str =
    "215f5ac6cd280342df3ba3a4f8347e9b72c40ec5cc1e1e9fc2751de5b3e5c73c";

/// The digest pinned for one vendored file, if that family is at its pinned
/// version and the file is one that is hashed.
#[must_use]
pub fn vendored_digest(state_key: &str, version: &str, file: &str) -> Option<&'static str> {
    let table = match (state_key, version) {
        ("rdkit", RDKIT_VERSION) => RDKIT_DIGESTS,
        ("scholia", SCHOLIA_COMMIT) => SCHOLIA_DIGESTS,
        _ => return None,
    };
    table
        .iter()
        .find(|(name, _)| *name == file)
        .map(|(_, digest)| *digest)
}

/// Whether the person running the fetch has opted in to unreviewed versions.
#[must_use]
pub fn allow_unpinned_from_env() -> bool {
    allow_unpinned_from(&setting("LOTUS_ALLOW_UNPINNED_ASSETS", ""))
}

/// Whether a `LOTUS_ALLOW_UNPINNED_ASSETS` value opts in.
#[must_use]
pub fn allow_unpinned_from(value: &str) -> bool {
    matches!(value, "1" | "true" | "yes")
}

/// Refuse a version that is not the pinned one, unless the caller opted in.
///
/// # Errors
/// Names the pinned version and the opt-in, so the message says how to proceed.
pub fn require_pinned(
    what: &str,
    resolved: &str,
    pinned: &str,
    allow_unpinned: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if resolved == pinned || allow_unpinned {
        if let Some(warning) = unpinned_warning(what, resolved, pinned) {
            println!("{warning}");
        }
        return Ok(());
    }
    Err(format!(
        "{what} {resolved} is not the pinned version {pinned}; update the pin in \
         fetch_assets/pins.rs, or set LOTUS_ALLOW_UNPINNED_ASSETS=1 for a local experiment"
    )
    .into())
}

/// The warning for fetching `resolved` in place of the pinned version, if it is not it.
#[must_use]
pub fn unpinned_warning(what: &str, resolved: &str, pinned: &str) -> Option<String> {
    (resolved != pinned)
        .then(|| format!("! {what} {resolved} is not the pinned {pinned}; fetching it unverified"))
}

/// Lower-case hex SHA-256 of `bytes`.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// Check `bytes` against `expected`, when there is a digest to check against.
///
/// # Errors
/// Errors with both digests when they differ.
pub fn verify(
    url: &str,
    bytes: &[u8],
    expected: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(expected) = expected else {
        return Ok(());
    };
    let actual = sha256_hex(bytes);
    if actual.eq_ignore_ascii_case(expected) {
        return Ok(());
    }
    Err(format!(
        "{url} does not match its pinned digest: expected sha256 {expected}, got {actual}; \
         refusing to write it"
    )
    .into())
}

#[cfg(test)]
mod tests;
