// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Fetching Ketcher and laying its release zip out on disk.
//!
//! Ketcher ships as a prebuilt zip rather than as a package, so this is an
//! extraction problem: decide which entries are worth writing, where they go
//! relative to the destination, and refuse the ones that would escape it.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, BufWriter, Cursor, Write};
use std::path::Path;

use reqwest::blocking::Client;
use zip::ZipArchive;

use super::http::{resolve_tagged_version, setting};

const DEFAULT_DIR: &str = "public/assets/ketcher";
const KETCHER_OWNER_REPO: &str = "epam/ketcher";
const KETCHER_LATEST_URL: &str = "https://github.com/epam/ketcher/releases/latest";

#[cfg(test)]
mod tests;

/// The release archive URL for a version, without its leading `v`.
fn release_url(version: &str) -> String {
    format!(
        "https://github.com/{KETCHER_OWNER_REPO}/releases/download/v{version}/ketcher-standalone-{version}.zip"
    )
}

/// macOS zip metadata that must never be extracted: the `__MACOSX/` tree and
/// `._`-prefixed resource forks.
///
/// The ketcher release zip ships these (it was archived on macOS), and the
/// asset pipeline copies whatever it finds.
fn is_macos_junk(name: &str) -> bool {
    if name == "__MACOSX" || name.starts_with("__MACOSX/") {
        return true;
    }
    let Some(file_name) = name.rsplit('/').next() else {
        return false;
    };
    file_name.starts_with("._")
}

/// Standalone entry bundles (and their licence files) that ketcher's `index.html`
/// never references -- only `main.<hash>.js` is loaded by the editor iframe.
fn is_unused_entry(name: &str) -> bool {
    let Some(file_name) = name.rsplit('/').next() else {
        return false;
    };
    let is_entry_bundle = file_name.starts_with("closable.")
        || file_name.starts_with("duo.")
        || file_name.starts_with("popup.");
    is_entry_bundle
        && (Path::new(file_name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("js"))
            || file_name.ends_with(".js.LICENSE.txt"))
}

/// Reject an archive entry that would be written outside the target directory.
///
/// This is the zip-slip guard. `fetch-assets` runs with the developer's
/// privileges, so a `..` segment in a downloaded release would otherwise write
/// anywhere on the machine.
// 256 MiB
const MAX_EXTRACTED_BYTES: u64 = 268_435_456;
const MAX_ARCHIVE_ENTRIES: usize = 8_192;

fn is_unsafe_entry_path(relative: &str) -> bool {
    let has_drive_prefix = relative.len() >= 2
        && relative.as_bytes().get(1) == Some(&b':')
        && relative
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic);
    relative.is_empty()
        || relative.starts_with('/')
        || relative.contains('\\')
        || relative.contains('\0')
        || has_drive_prefix
        // Per segment rather than `contains("..")`, which also rejects the
        // perfectly ordinary `a..b.js` and silently drops it from the vendor.
        || relative.split('/').any(|segment| segment == "..")
}

/// The single top-level directory every name in the archive shares, if there is
/// exactly one.
///
/// Ketcher's release zips up to v3.19 nest their whole payload under
/// `standalone/`, which would otherwise put the editor two levels down; from
/// v3.20 the payload sits at the archive root, which has many top-level entries
/// and so is extracted as it is. An archive with more than one
/// top-level entry gets nothing stripped: picking one of several is how a file
/// from the wrong place ends up on disk, so the layout is left as it is.
fn common_prefix<'a>(names: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut top_levels: BTreeSet<&str> = BTreeSet::new();
    for name in names {
        // `__MACOSX` and `._foo` count as top-level entries if they are not
        // filtered here, which reads as two top levels and strips nothing --
        // leaving the editor one level too deep, with no error anywhere.
        if is_macos_junk(name) {
            continue;
        }
        // Only a directory wrapper (`prefix/...`) can be stripped; a single root
        // file without `/` would otherwise strip to `""` and vanish.
        let (first, _) = name.split_once('/')?;
        if !first.is_empty() {
            top_levels.insert(first);
        }
    }
    (top_levels.len() == 1)
        .then(|| top_levels.into_iter().next())
        .flatten()
        .map(str::to_owned)
}

/// What the extraction did, for the one line it prints at the end.
///
/// A type rather than two loose counters because the two are only ever read
/// together, and the "did we skip anything" test was a bare `> 0` on a number
/// nothing else could set.
#[derive(Debug, Default)]
struct Tally {
    extracted: u64,
    skipped_bytes: u64,
}

impl Tally {
    const fn record_extracted(&mut self) {
        self.extracted += 1;
    }

    const fn record_skipped(&mut self, bytes: u64) {
        self.skipped_bytes += bytes;
    }

    fn summary(&self, dir: &Path) -> String {
        let mut out = format!(
            "  extracted {} file(s) to {}",
            self.extracted,
            dir.display()
        );
        if self.skipped_bytes > 0 {
            out.push('\n');
            let _ = write!(
                out,
                "  skipped {} bytes of unused entry bundles (closable/duo/popup)",
                self.skipped_bytes
            );
        }
        out
    }
}

/// Where an archive entry lands under the destination, or `Ok(None)` to skip it.
///
/// Checked before any `/` trimming or prefix stripping so an entry like `/etc/passwd`
/// or `standalone/../escape` fails loudly instead of being normalized or skipped.
fn destination_for(
    name: &str,
    strip_prefix: Option<&str>,
) -> Result<Option<String>, Box<dyn std::error::Error>> {
    if is_unsafe_entry_path(name) {
        return Err(format!("unsafe archive entry path: {name:?}").into());
    }
    if is_macos_junk(name) || is_unused_entry(name) {
        return Ok(None);
    }
    let relative = match strip_prefix {
        Some(prefix) => {
            let Some(tail) = name.strip_prefix(prefix) else {
                return Err(format!("archive entry {name:?} missing prefix {prefix:?}").into());
            };
            tail.strip_prefix('/').unwrap_or(tail)
        }
        None => name,
    };
    if relative.is_empty() {
        return Ok(None);
    }
    if is_unsafe_entry_path(relative) {
        return Err(format!("unsafe archive entry path: {name:?}").into());
    }
    Ok(Some(relative.to_owned()))
}

/// Write every worthwhile entry of `archive` into `dest`.
///
/// # Errors
/// Returns the first filesystem or archive failure.
fn extract<R: io::Read + io::Seek>(
    archive: &mut ZipArchive<R>,
    dest: &Path,
) -> Result<Tally, Box<dyn std::error::Error>> {
    extract_with_limit(archive, dest, MAX_EXTRACTED_BYTES, MAX_ARCHIVE_ENTRIES)
}

fn extract_with_limit<R: io::Read + io::Seek>(
    archive: &mut ZipArchive<R>,
    dest: &Path,
    max_bytes: u64,
    max_entries: usize,
) -> Result<Tally, Box<dyn std::error::Error>> {
    if archive.len() > max_entries {
        return Err(format!(
            "archive has {} entries, exceeding limit of {max_entries}",
            archive.len()
        )
        .into());
    }
    // `ZipFile::name()` now surfaces name-decoding errors as a `Result`, so every
    // read of an entry's name is `?`-ed. Collecting names first keeps the
    // common-prefix pass separate from the write pass (zip 8 did the same two
    // passes; zip 9 only changes the name accessor's signature).
    let names: Result<Vec<String>, _> = (0..archive.len())
        .map(|index| {
            archive
                .by_index(index)
                .and_then(|file| file.name().map(|name| name.to_string()))
        })
        .collect();
    let strip_prefix = common_prefix(names?.iter().map(String::as_str));
    let mut tally = Tally::default();
    let mut total_written: u64 = 0;

    for index in 0..archive.len() {
        let mut file = archive.by_index(index)?;
        let name = file.name()?;
        let Some(relative) = destination_for(&name, strip_prefix.as_deref())? else {
            if is_unused_entry(&name) {
                tally.record_skipped(file.size());
            }
            continue;
        };

        let out_path = dest.join(&relative);
        if file.is_dir() {
            fs::create_dir_all(&out_path)?;
            continue;
        }
        let Some(parent) = out_path.parent() else {
            continue;
        };
        fs::create_dir_all(parent)?;
        let remaining = max_bytes.saturating_sub(total_written);
        let mut limited = io::Read::take(&mut file, remaining.saturating_add(1));
        let mut out = BufWriter::new(fs::File::create(&out_path)?);
        let written = io::copy(&mut limited, &mut out)?;
        out.flush()?;
        total_written = total_written.saturating_add(written);
        if total_written > max_bytes {
            return Err(format!("archive exceeds {max_bytes} byte extraction limit").into());
        }
        tally.record_extracted();
    }
    Ok(tally)
}

/// Where to put Ketcher, and which version of it.
#[derive(Clone, Debug)]
pub struct KetcherTarget {
    /// Directory the editor is laid out in.
    pub dir: std::path::PathBuf,
    /// The version wanted, or `latest` to resolve one.
    pub requested: String,
    /// The archive URL, or `None` to derive it from the resolved version.
    pub url: Option<String>,
    /// Fetch a version, or an archive URL, that is not pinned, unverified.
    pub allow_unpinned: bool,
}

fn non_empty_setting(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

impl KetcherTarget {
    /// Read the settings this binary is documented to honour.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            dir: std::path::PathBuf::from(setting("KETCHER_DIR", DEFAULT_DIR)),
            requested: setting("KETCHER_VERSION", super::pins::KETCHER_VERSION),
            url: non_empty_setting(std::env::var("KETCHER_URL").ok()),
            allow_unpinned: super::pins::allow_unpinned_from_env(),
        }
    }
}

fn has_exact_ketcher_version(html: &str, version: &str) -> bool {
    let marker = format!("Ketcher v{version}");
    let mut rest = html;
    while let Some(pos) = rest.find(&marker) {
        let after = rest.get(pos + marker.len()..).unwrap_or("");
        let boundary_ok = after
            .as_bytes()
            .first()
            .is_none_or(|&b| !b.is_ascii_digit() && b != b'.');
        if boundary_ok {
            return true;
        }
        rest = after;
    }
    false
}

/// Whether the editor already in `target.dir` is the one that was asked for.
///
/// The version is read out of the editor's own `index.html` rather than a
/// separate marker file, so there is nothing to keep in step with it.
fn already_present(target: &KetcherTarget, version: &str) -> Result<bool, std::io::Error> {
    let index_html = target.dir.join("index.html");
    if !index_html.is_file() {
        return Ok(false);
    }
    Ok(has_exact_ketcher_version(
        &fs::read_to_string(&index_html)?,
        version,
    ))
}

/// The digest a Ketcher archive must match, if any.
///
/// The pinned release from its own URL is checked against the reviewed digest.
/// Another version (an unpinned run) has none. A custom archive URL is not the
/// reviewed release, so it is never checked; only an unpinned run may use one.
///
/// # Errors
/// A custom URL without the unpinned opt-in.
pub fn expected_ketcher_digest(
    version: &str,
    url: Option<&str>,
    allow_unpinned: bool,
) -> Result<Option<&'static str>, String> {
    match url {
        None if version == super::pins::KETCHER_VERSION => {
            Ok(Some(super::pins::KETCHER_ZIP_SHA256))
        }
        None => Ok(None),
        Some(url) if allow_unpinned => {
            println!("! Ketcher archive {url} is not the pinned release; fetching it unverified");
            Ok(None)
        }
        Some(url) => Err(format!(
            "KETCHER_URL={url} is not the pinned release; unset it, or set \
             LOTUS_ALLOW_UNPINNED_ASSETS=1 for a local experiment"
        )),
    }
}

/// Download Ketcher into `target.dir` unless that version is already there.
///
/// # Errors
/// Returns the first version-resolution, transport, archive or filesystem
/// failure. A failure leaves no editor behind rather than a half-updated one:
/// the archive is unpacked beside the target and moved into place only once
/// every entry is written.
pub fn fetch_ketcher(
    client: &Client,
    target: &KetcherTarget,
) -> Result<(), Box<dyn std::error::Error>> {
    let version = resolve_tagged_version(client, KETCHER_LATEST_URL, &target.requested)?;
    super::pins::require_pinned(
        "Ketcher",
        &version,
        super::pins::KETCHER_VERSION,
        target.allow_unpinned,
    )?;
    let expected = expected_ketcher_digest(&version, target.url.as_deref(), target.allow_unpinned)?;
    if already_present(target, &version)? {
        println!(
            "✓ Ketcher v{version} already present in {}",
            target.dir.display()
        );
        return Ok(());
    }
    if target.dir.join("index.html").is_file() {
        println!("Updating Ketcher to v{version}");
    }

    let url = target.url.clone().unwrap_or_else(|| release_url(&version));
    println!("Downloading Ketcher v{version} from {url} ...");
    let max_zip = usize::try_from(MAX_EXTRACTED_BYTES).unwrap_or(usize::MAX);
    let bytes = super::http::get_bytes_capped(client, &url, max_zip)?;
    println!("  downloaded {} bytes", bytes.len());
    super::pins::verify(&url, &bytes, expected)?;

    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let tally = install(&mut archive, &target.dir)?;
    println!("{}", tally.summary(&target.dir));
    Ok(())
}

/// Unpack `archive` beside `dir`, then swap it atomically into `dir`'s place.
fn install<R: io::Read + io::Seek>(
    archive: &mut ZipArchive<R>,
    dir: &Path,
) -> Result<Tally, Box<dyn std::error::Error>> {
    let normalized: std::path::PathBuf = dir.components().collect();
    let dir = normalized.as_path();
    let mut staging_os = dir.as_os_str().to_os_string();
    staging_os.push(".partial");
    let staging = std::path::PathBuf::from(staging_os);
    let mut backup_os = dir.as_os_str().to_os_string();
    backup_os.push(".old");
    let backup = std::path::PathBuf::from(backup_os);
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    if backup.exists() {
        fs::remove_dir_all(&backup)?;
    }
    fs::create_dir_all(&staging)?;
    match extract(archive, &staging) {
        Ok(tally) => {
            if dir.exists() {
                fs::rename(dir, &backup)?;
            }
            if let Err(err) = fs::rename(&staging, dir) {
                if backup.exists() {
                    let _ = fs::rename(&backup, dir);
                }
                let _ = fs::remove_dir_all(&staging);
                return Err(err.into());
            }
            if backup.exists() {
                let _ = fs::remove_dir_all(&backup);
            }
            Ok(tally)
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            Err(e)
        }
    }
}
