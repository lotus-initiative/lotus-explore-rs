// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The vendored curation assets: `RDKit` and the Citation.js build Scholia uses.
//!
//! Each family is cached against a version recorded in a small `key=value` state
//! file, so a run that changes nothing downloads nothing. The two are invalidated
//! independently: Citation.js moving to a new commit must not cost a re-download
//! of the 7 MB `RDKit` wasm module, and vice versa.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use reqwest::blocking::Client;

use super::http::{fetch_file_verified, resolve_github_ref, resolve_metadata_version, setting};
use super::pins;

const DEFAULT_CURATION_DIR: &str = "public/assets/vendor";
const DEFAULT_CURATION_STATE: &str = "target/lotus-assets-state";
const RDKIT_LATEST_METADATA: &str = "https://unpkg.com/@rdkit/rdkit@latest/?meta";
const RDKIT_LICENSE_URL: &str = "https://raw.githubusercontent.com/rdkit/rdkit/master/license.txt";
const SCHOLIA_REPO: &str = "WDscholia/scholia";
const SCHOLIA_RAW_URL: &str = "https://raw.githubusercontent.com/WDscholia/scholia";
const GITHUB_BASE_URL: &str = "https://github.com";
const CITATION_LICENSE_URL: &str =
    "https://raw.githubusercontent.com/citation-js/citation-js/main/LICENSE.md";

#[cfg(test)]
mod tests;

/// One vendored family of third-party assets, checked, invalidated and logged on
/// its own.
#[derive(Debug)]
struct VendoredAsset {
    /// Human-readable name, for the log.
    name: &'static str,
    /// Key this asset owns in the state file.
    state_key: &'static str,
    /// Directory under the curation root that this asset owns, and the only one
    /// removed when this asset is stale.
    pub dir: &'static str,
    /// The resolved version or commit.
    version: String,
    /// `(url, path within `dir`)`. Licences are listed deliberately, so a missing
    /// one invalidates the asset rather than shipping unlicensed bytes.
    files: Vec<(String, String)>,
}

impl VendoredAsset {
    /// Every file this asset must have on disk to count as cached.
    fn paths(&self, root: &Path) -> Vec<PathBuf> {
        self.files
            .iter()
            .map(|(_, relative)| root.join(self.dir).join(relative))
            .collect()
    }

    /// This asset, with its single file fetched from `url`.
    ///
    /// Only for tests, which cannot reach the real CDN and must not.
    #[cfg(test)]
    fn at(&self, url: &str) -> Self {
        Self {
            name: self.name,
            state_key: self.state_key,
            dir: self.dir,
            version: self.version.clone(),
            files: vec![(url.to_owned(), self.first_file_name())],
        }
    }

    /// The path this asset's one file is written under.
    #[cfg(test)]
    fn first_file_name(&self) -> String {
        self.files
            .first()
            .map_or_else(|| String::from("asset"), |(_, name)| name.clone())
    }

    /// Whether this asset can be reused as-is.
    ///
    /// Both halves matter: a partial download leaves the recorded version in
    /// place with files missing, so a version match on its own would trust a
    /// directory that is not there.
    fn is_current(&self, recorded: Option<&str>, all_files_present: bool) -> bool {
        recorded == Some(self.version.as_str()) && all_files_present
    }

    /// Reuse the copy on disk, or replace it and record the new version.
    ///
    /// The version is recorded only after every file has landed, so an interrupted
    /// fetch is retried next time instead of being trusted.
    fn refresh(
        &self,
        client: &Client,
        root: &Path,
        state: &mut BTreeMap<String, String>,
        state_path: &Path,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.is_current(
            state.get(self.state_key).map(String::as_str),
            self.paths(root).iter().all(|path| path.is_file()),
        ) {
            println!(
                "✓ {} {} already present ({} files in {}/{})",
                self.name,
                self.version,
                self.files.len(),
                root.display(),
                self.dir
            );
            return Ok(());
        }

        // Stage into a sibling directory so an interrupted fetch leaves the
        // existing tree intact.
        let dir = root.join(self.dir);
        let staging = root.join(format!(".{}.partial", self.dir));
        let backup = root.join(format!(".{}.old", self.dir));
        if staging.exists() {
            fs::remove_dir_all(&staging)?;
        }
        if backup.exists() {
            fs::remove_dir_all(&backup)?;
        }
        fs::create_dir_all(&staging)?;
        println!(
            "↓ {} {} is not cached — fetching {} files into {}/{}",
            self.name,
            self.version,
            self.files.len(),
            root.display(),
            self.dir
        );
        for (url, relative_path) in &self.files {
            let expected = pins::vendored_digest(self.state_key, &self.version, relative_path);
            if let Err(err) =
                fetch_file_verified(client, url, &staging.join(relative_path), expected)
            {
                let _ = fs::remove_dir_all(&staging);
                return Err(err);
            }
        }
        if dir.exists() {
            fs::rename(&dir, &backup)?;
        }
        if let Err(err) = fs::rename(&staging, &dir) {
            if backup.exists() {
                let _ = fs::rename(&backup, &dir);
            }
            let _ = fs::remove_dir_all(&staging);
            return Err(err.into());
        }
        if backup.exists() {
            let _ = fs::remove_dir_all(&backup);
        }

        state.insert(self.state_key.to_owned(), self.version.clone());
        write_state(state_path, state)?;
        Ok(())
    }
}

/// The two families, with the versions just resolved for them.
fn assets(rdkit_version: String, citation_commit: String) -> [VendoredAsset; 2] {
    let rdkit_dist = format!("https://unpkg.com/@rdkit/rdkit@{rdkit_version}/dist");
    let scholia = format!("{SCHOLIA_RAW_URL}/{citation_commit}");
    [
        VendoredAsset {
            name: "RDKit",
            state_key: "rdkit",
            dir: "rdkit",
            version: rdkit_version,
            files: vec![
                (
                    format!("{rdkit_dist}/RDKit_minimal.js"),
                    "RDKit_minimal.js".to_owned(),
                ),
                (
                    format!("{rdkit_dist}/RDKit_minimal.wasm"),
                    "RDKit_minimal.wasm".to_owned(),
                ),
                (RDKIT_LICENSE_URL.to_owned(), "LICENSE.txt".to_owned()),
            ],
        },
        VendoredAsset {
            name: "Scholia Citation.js",
            state_key: "scholia",
            dir: "citation-js",
            version: citation_commit,
            files: vec![
                (
                    format!("{scholia}/scholia/app/static/js/citation.js"),
                    "citation.js".to_owned(),
                ),
                (
                    format!("{scholia}/LICENSE"),
                    "LICENSE.scholia.txt".to_owned(),
                ),
                (
                    CITATION_LICENSE_URL.to_owned(),
                    "LICENSE.citation-js.txt".to_owned(),
                ),
            ],
        },
    ]
}

/// Parse the state file. One entry per line; unparsable lines are ignored rather
/// than fatal, so a hand-edited file degrades to a re-fetch.
fn parse_state(contents: &str) -> BTreeMap<String, String> {
    contents
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let key = key.trim();
            if key.is_empty() {
                return None;
            }
            Some((key.to_owned(), value.trim().to_owned()))
        })
        .collect()
}

/// Render the state file, keys sorted so the output is stable.
fn render_state(state: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    for (key, value) in state {
        out.push_str(key);
        out.push('=');
        out.push_str(value);
        out.push('\n');
    }
    out
}

fn write_state(path: &Path, state: &BTreeMap<String, String>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".partial");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, render_state(state))?;
    fs::rename(&tmp, path)
}

/// Where to put the vendored curation assets and resolve their versions from.
#[derive(Clone, Debug)]
pub struct VendorTarget {
    /// Root directory under which `rdkit/` and `scholia/` are placed.
    pub root: PathBuf,
    /// State file recording the cached versions.
    pub state_path: PathBuf,
    /// Metadata endpoint for resolving `@rdkit/rdkit@latest`, which is only
    /// consulted when `RDKIT_VERSION=latest` and unpinned assets are allowed.
    pub rdkit_metadata_url: String,
    /// Base URL for resolving GitHub refs.
    pub github_base_url: String,
    /// The `RDKit` version wanted, or `latest`.
    pub rdkit_requested: String,
    /// The Scholia branch, tag or commit wanted.
    pub citation_requested: String,
    /// Fetch a version that is not pinned, unverified.
    pub allow_unpinned: bool,
}

impl VendorTarget {
    /// Read the settings this binary is documented to honour.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            root: PathBuf::from(setting("CURATION_ASSET_DIR", DEFAULT_CURATION_DIR)),
            state_path: PathBuf::from(setting("CURATION_ASSET_STATE", DEFAULT_CURATION_STATE)),
            rdkit_metadata_url: RDKIT_LATEST_METADATA.to_owned(),
            github_base_url: GITHUB_BASE_URL.to_owned(),
            rdkit_requested: setting("RDKIT_VERSION", pins::RDKIT_VERSION),
            citation_requested: setting("CITATION_JS_REF", pins::SCHOLIA_COMMIT),
            allow_unpinned: pins::allow_unpinned_from_env(),
        }
    }
}

/// Fetch `RDKit` and Citation.js unless they are already cached at the pinned
/// version, verifying each executable file against its pinned SHA-256.
///
/// # Errors
/// Returns the first version-resolution, transport or filesystem failure.
pub fn fetch_curation_assets(
    client: &Client,
    target: &VendorTarget,
) -> Result<(), Box<dyn std::error::Error>> {
    let rdkit_version =
        resolve_metadata_version(client, &target.rdkit_metadata_url, &target.rdkit_requested)?;
    pins::require_pinned(
        "RDKit",
        &rdkit_version,
        pins::RDKIT_VERSION,
        target.allow_unpinned,
    )?;
    let citation_commit = resolve_github_ref(
        client,
        &target.github_base_url,
        SCHOLIA_REPO,
        &target.citation_requested,
    )?;
    pins::require_pinned(
        "Scholia Citation.js",
        &citation_commit,
        pins::SCHOLIA_COMMIT,
        target.allow_unpinned,
    )?;
    let mut state = fs::read_to_string(&target.state_path)
        .map_or_else(|_| BTreeMap::new(), |raw| parse_state(&raw));

    for asset in assets(rdkit_version, citation_commit) {
        asset.refresh(client, &target.root, &mut state, &target.state_path)?;
    }
    Ok(())
}
