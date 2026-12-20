// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The hygiene checks, in their own file.

use super::*;
use crate::gate::scrapers::{read, repo_root};

#[test]
fn the_fetched_asset_trees_are_not_tracked() -> Result<()> {
    // Every tracked path, filtered here rather than by a `git ls-files` pathspec.
    // A pathspec is matched against the repository root, so `-- public/` from the
    // root means the root's own `public/` -- which is one of the trees being
    // checked for, not all of them. The first version of this test passed with a
    // real asset staged because the pathspec matched nothing and an empty result
    // reads as "clean".
    let tracked = std::process::Command::new("git")
        .args(["ls-files"])
        .current_dir(repo_root())
        .output()?;
    let listed = String::from_utf8_lossy(&tracked.stdout);
    let offenders: Vec<&str> = listed
        .lines()
        .filter(|path| {
            path.contains("/public/assets/ketcher/")
                || path.contains("/public/assets/vendor/")
                || path.starts_with("public/assets/ketcher/")
                || path.starts_with("public/assets/vendor/")
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "these fetched assets are tracked. They are downloaded, not source:\n  {}\n\
     Untrack them with `git rm -r --cached` on the paths above; the files on \
     disk are fine and are rebuilt by `fetch-assets`.",
        offenders.join("\n  ")
    );
    Ok(())
}

/// `.gitignore` covers the wrong-directory case, not just the right one.
///
/// The root `public/` is the tree `fetch-assets` creates when run from the
/// workspace root instead of the app crate. Nothing reads it, so it is easy to
/// create and easy to commit. The root `.gitignore` used to name only the app
/// path and the `lotus-web-assets` one, which left this hole open until a test
/// run wrote one.
#[test]
fn the_wrong_directory_asset_tree_is_ignored() -> Result<()> {
    let root = repo_root();
    // Trailing slashes tell `git check-ignore --no-index` these paths are
    // directories even on a clean checkout where `public/` does not exist on
    // disk; otherwise directory-only `.gitignore` rules (`/public/`) will not
    // match `"public"`.
    for candidate in ["public/", "public/assets/ketcher/", "public/assets/vendor/"] {
        let out = std::process::Command::new("git")
            .args(["check-ignore", "--no-index", "-q", candidate])
            .current_dir(&root)
            .output()?;
        assert!(
            out.status.success(),
            "`{candidate}` must be matched by `.gitignore` so third-party asset trees \
             generated from the workspace root cannot be committed accidentally"
        );
    }
    Ok(())
}

/// Every `#[cfg(test)]` module is a declaration, not an inline block.
///
/// A test file that carries its own tests is readable on its own, which is the
/// only argument for the rule, but the rule is here rather than left to taste
/// because the alternative decays silently: an inline `mod tests` in a 200-line
/// source file is invisible to review, and a 10,000-line one is worse. The
/// workspace had 132 of them when this was written, every one of them at least
/// 221 lines, so none of them was a module too small to have been extracted in
/// the first place.
///
/// The check walks the filesystem rather than shelling out to `git grep`,
/// because a brand-new file is untracked until it is added, and a check that
/// cannot see the file someone just wrote is a check that reports a clean tree
/// while the violation is still on the screen in front of them.
///
/// Excluded, and why each one has to be:
///   - `tests/` directories, which are integration tests and are already files;
///   - files *named* `tests.rs` or `*_tests.rs`, which are the destination of
///     this rule rather than a violation of it;
///   - `build.rs`, which is a separate crate root whose tests live in
///     `build/tests.rs` and which has no module tree to speak of.
#[test]
fn test_modules_live_in_their_own_files() -> Result<()> {
    let root = repo_root();
    let mut offenders = Vec::new();

    let mut stack = vec![root.join("crates"), root.join("apps")];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if name == "target" || name == "tests" {
                    continue;
                }
                stack.push(path);
                continue;
            }
            if !name.to_ascii_lowercase().ends_with(".rs") {
                continue;
            }
            if name == "tests.rs" || name.ends_with("_tests.rs") || name == "build.rs" {
                continue;
            }

            let text = std::fs::read_to_string(&path)?;
            let lines: Vec<&str> = text.lines().collect();
            for (number, line) in lines.iter().enumerate() {
                if line.trim() != "#[cfg(test)]" {
                    continue;
                }
                // The next non-attribute, non-comment line decides whether this
                // is a module. A `mod name;` is the declaration form and is the
                // point; a braced `mod name {` is the thing being banned, even
                // when an `#[allow(...)]` sits between `#[cfg(test)]` and `mod`.
                let next = lines
                    .iter()
                    .skip(number + 1)
                    .map(|line| line.trim())
                    .find(|trimmed| {
                        !trimmed.is_empty()
                            && !trimmed.starts_with('#')
                            && !trimmed.starts_with("//")
                    })
                    .unwrap_or("");
                if next.starts_with("mod ") && next.contains('{') {
                    offenders.push(format!(
                        "{}:{}",
                        path.strip_prefix(&root).unwrap_or(&path).display(),
                        number + 2
                    ));
                }
            }
        }
    }
    offenders.sort();

    assert!(
        offenders.is_empty(),
        "these sites carry an inline `#[cfg(test)] mod`:\n  {}\n\
         Move each module into its own file and leave a declaration behind:\n\n  \
             #[cfg(test)]\n  \
             #[path = \"<module>/<name>.rs\"]\n  \
             mod <name>;\n\n\
         The `#[path]` is needed unless the parent is `lib.rs`, `main.rs`, \
         `build.rs` or `mod.rs`, because Rust looks for the children of `foo.rs` \
         under `foo/`. The new file needs the two AGPL SPDX lines, its own `//!` \
         doc comment, and `use super::*;` -- and the `//!` and any `#![...]` must \
          come *before* the first item, or the build fails on an inner attribute.",
        offenders.join("\n  ")
    );
    Ok(())
}

/// Extract the pinned channel from `rust-toolchain.toml`.
fn rust_toolchain_channel() -> Result<String> {
    let content = read("rust-toolchain.toml")?;
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("channel")
            && let Some(val) = rest.trim_start().strip_prefix('=')
        {
            return Ok(val.trim().trim_matches('"').to_owned());
        }
    }
    Err("rust-toolchain.toml does not specify a `channel`".into())
}

#[test]
fn rust_toolchain_version_is_consistent_across_manifests_and_workflows() -> Result<()> {
    let version = rust_toolchain_channel()?;
    let checks = [
        ("Cargo.toml", format!("rust-version = \"{version}\"")),
        ("Dockerfile", format!("ARG RUST_VERSION={version}")),
        (
            "crates/lotus-jsonld/src/lib.rs",
            "requires_rust: concat!(\">= \", env!(\"CARGO_PKG_RUST_VERSION\"))".to_owned(),
        ),
        (
            ".github/workflows/archive.yml",
            format!("toolchain: {version}"),
        ),
    ];
    for (file, expected) in checks {
        let content = read(file)?;
        assert!(
            content.contains(&expected),
            "{file} is out of sync with rust-toolchain.toml ({version}): expected `{expected}`"
        );
    }
    Ok(())
}

#[test]
fn dioxus_version_is_consistent_across_manifests_and_dockerfile() -> Result<()> {
    let cargo_toml = read("Cargo.toml")?;
    let version = cargo_toml
        .lines()
        .find_map(|line| {
            let trimmed = line.trim();
            if !trimmed.starts_with("dioxus = ") {
                return None;
            }
            let (_, rest) = trimmed.split_once("version = \"=")?;
            rest.split('"').next()
        })
        .ok_or("Cargo.toml does not pin `dioxus` with `version = \"=...\"`")?;
    let checks = [
        (
            "Cargo.toml",
            format!("dioxus-ssr = {{ version = \"={version}\""),
        ),
        ("mk.local", format!("dioxus-cli@{version}:dx")),
        ("Dockerfile", format!("ARG DX_VERSION={version}")),
    ];
    for (file, expected) in checks {
        let content = read(file)?;
        assert!(
            content.contains(&expected),
            "{file} is out of sync with Cargo.toml dioxus ({version}): expected `{expected}`"
        );
    }
    Ok(())
}

#[test]
fn security_policy_referenced_by_site_metadata_exists() {
    assert!(
        repo_root().join("SECURITY.md").is_file(),
        "SECURITY.md must exist at repository root because site-metadata.json \
         and security.txt link to it"
    );
}

#[test]
fn crate_production_lint_allows_carry_a_reason() -> Result<()> {
    let root = repo_root();
    let mut stack = vec![root.join("crates"), root.join("apps")];
    let mut files = Vec::new();
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n == "target") {
                    continue;
                }
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let norm = path.to_string_lossy().replace('\\', "/");
                if norm.contains("/src/")
                    && !norm.ends_with("/tests.rs")
                    && !norm.ends_with("_tests.rs")
                    && !norm.ends_with("/test_support.rs")
                {
                    files.push(path);
                }
            }
        }
    }

    let mut offenders = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(&path)?;
        let rel = path.strip_prefix(&root).unwrap_or(&path);
        for (line_no, attr) in extract_allow_attributes(&text) {
            if !attr.contains("reason =") && !attr.contains("reason=") {
                offenders.push(format!("{}:{line_no}: {attr}", rel.display()));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "production lint `allow(...)` attributes in crates/ and apps/ must declare `reason = \"...\"`:\n  {}",
        offenders.join("\n  ")
    );
    Ok(())
}

fn extract_allow_attributes(src: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0_usize;
    let mut line = 1_usize;

    while let Some(&b) = bytes.get(i) {
        if b == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        // Skip line comments so prose mentions like `#[allow(...)]` do not count.
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while let Some(&c) = bytes.get(i) {
                i += 1;
                if c == b'\n' {
                    line += 1;
                    break;
                }
            }
            continue;
        }
        // Skip string, raw string, and char literals so fixtures/`'"'` do not desync scanning.
        if let Some(next_i) = skip_literal_if_any(bytes, i, &mut line) {
            i = next_i;
            continue;
        }
        let is_inner =
            b == b'#' && bytes.get(i + 1) == Some(&b'!') && bytes.get(i + 2) == Some(&b'[');
        let is_outer = b == b'#' && bytes.get(i + 1) == Some(&b'[');
        if is_inner || is_outer {
            let start = i;
            let start_line = line;
            let open_bracket = i + if is_inner { 2 } else { 1 };
            let mut depth = 1_usize;
            i = open_bracket + 1;
            while i < bytes.len() && depth > 0 {
                let Some(&c) = bytes.get(i) else {
                    break;
                };
                if let Some(next_i) = skip_literal_if_any(bytes, i, &mut line) {
                    i = next_i;
                    continue;
                }
                if c == b'[' {
                    depth += 1;
                } else if c == b']' {
                    depth -= 1;
                } else if c == b'\n' {
                    line += 1;
                }
                i += 1;
            }
            if let Some(attr) = src.get(start..i)
                && attr.contains("allow(")
            {
                let summary = attr.lines().map(str::trim).collect::<Vec<_>>().join(" ");
                out.push((start_line, summary));
            }
            continue;
        }
        i += 1;
    }
    out
}

fn skip_literal_if_any(bytes: &[u8], i: usize, line: &mut usize) -> Option<usize> {
    let b = *bytes.get(i)?;
    if b == b'"' {
        let mut cursor = i;
        skip_string_literal(bytes, &mut cursor, line);
        return Some(cursor);
    }
    // Byte string `b"..."`
    if b == b'b' && bytes.get(i + 1) == Some(&b'"') {
        let is_ident_cont = i > 0
            && bytes
                .get(i - 1)
                .is_some_and(|prev| prev.is_ascii_alphanumeric() || *prev == b'_');
        if !is_ident_cont {
            let mut cursor = i + 1;
            skip_string_literal(bytes, &mut cursor, line);
            return Some(cursor);
        }
    }
    // Raw strings: `r"..."`, `r#"..."#`, `br#"..."#`
    let raw_start = if b == b'r' {
        Some(i + 1)
    } else if b == b'b' && bytes.get(i + 1) == Some(&b'r') {
        Some(i + 2)
    } else {
        None
    };
    if let Some(mut j) = raw_start {
        let is_ident_cont = i > 0
            && bytes
                .get(i - 1)
                .is_some_and(|prev| prev.is_ascii_alphanumeric() || *prev == b'_');
        if !is_ident_cont {
            let mut hashes = 0_usize;
            while bytes.get(j) == Some(&b'#') {
                hashes += 1;
                j += 1;
            }
            if bytes.get(j) == Some(&b'"') {
                j += 1;
                while let Some(&ch) = bytes.get(j) {
                    if ch == b'\n' {
                        *line += 1;
                    } else if ch == b'"'
                        && bytes
                            .get(j + 1..j + 1 + hashes)
                            .is_some_and(|s| s.iter().all(|c| *c == b'#'))
                    {
                        return Some(j + 1 + hashes);
                    }
                    j += 1;
                }
                return Some(bytes.len());
            }
        }
    }
    // Char/byte literals (`'"'`, `'['`, `']'`, `'\''`), without swallowing `'static` lifetimes
    if b == b'\'' {
        let mut j = i + 1;
        if bytes.get(j) == Some(&b'\\') {
            j += 2;
            while let Some(&ch) = bytes.get(j) {
                if ch == b'\n' {
                    break;
                }
                if ch == b'\'' {
                    return Some(j + 1);
                }
                j += 1;
            }
        } else if bytes.get(j).is_some() && bytes.get(j + 1) == Some(&b'\'') {
            return Some(j + 2);
        }
    }
    None
}

fn skip_string_literal(bytes: &[u8], i: &mut usize, line: &mut usize) {
    *i += 1;
    while let Some(&c) = bytes.get(*i) {
        if c == b'\\' {
            *i += 2;
            continue;
        }
        if c == b'\n' {
            *line += 1;
        }
        *i += 1;
        if c == b'"' {
            break;
        }
    }
}

/// `fetch-assets` pulls the latest Ketcher release, whose webpack chunks carry
/// per-release content hashes (`static/js/main.<hash>.js`). Pinning one hash in
/// `.github/workflows/deploy.yml` passed every local and PR gate while breaking
/// `Deploy to GitHub Pages` on the next Ketcher release.
#[test]
fn deploy_workflow_resolves_ketcher_chunks_from_index_html() -> Result<()> {
    let deploy = read(".github/workflows/deploy.yml")?;
    let mut pinned = Vec::new();
    for (idx, line) in deploy.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some((_, after)) = trimmed.split_once("ketcher/static/") {
            let token = after
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches('\\');
            let has_hex_segment = token
                .split('.')
                .any(|part| part.len() >= 6 && part.as_bytes().iter().all(u8::is_ascii_hexdigit));
            if has_hex_segment {
                pinned.push(format!("line {}: {trimmed}", idx + 1));
            }
        }
    }
    assert!(
        pinned.is_empty(),
        ".github/workflows/deploy.yml pins a hashed Ketcher chunk while `fetch-assets` \
         fetches `latest`; resolve relative refs from `assets/ketcher/index.html` instead:\n  {}",
        pinned.join("\n  ")
    );
    assert!(
        deploy.contains("_final_site/assets/ketcher/index.html") && deploy.contains("(src|href)="),
        ".github/workflows/deploy.yml must verify Ketcher's relative `src`/`href` \
         references from `_final_site/assets/ketcher/index.html`"
    );
    Ok(())
}

/// Running `actions/upload-pages-artifact` and `actions/deploy-pages` in one
/// job raced the Actions artifact index (`Found 0 artifact(s)`, run
/// `44295793507` attempt 1) and made "Re-run failed jobs" upload a duplicate
/// `github-pages` artifact (`Artifact count is 2`, attempt 2). Keep them in
/// separate jobs sequenced with `needs:`.
#[test]
fn deploy_workflow_separates_artifact_upload_from_pages_deploy_job() -> Result<()> {
    let deploy = read(".github/workflows/deploy.yml")?;
    let mut in_jobs = false;
    let mut current_job: Option<(String, Vec<String>)> = None;
    let mut jobs: Vec<(String, String)> = Vec::new();

    for line in deploy.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') {
            if let Some((name, body)) = current_job.take() {
                jobs.push((name, body.join("\n")));
            }
            in_jobs = trimmed == "jobs:";
            continue;
        }
        if !in_jobs {
            continue;
        }
        if let Some(rest) = line.strip_prefix("  ")
            && !rest.starts_with(' ')
            && let Some(name) = rest.trim_end().strip_suffix(':')
        {
            if let Some((prev, body)) = current_job.take() {
                jobs.push((prev, body.join("\n")));
            }
            current_job = Some((name.to_owned(), Vec::new()));
            continue;
        }
        if let Some((_, ref mut body)) = current_job {
            body.push(trimmed.to_owned());
        }
    }
    if let Some((name, body)) = current_job {
        jobs.push((name, body.join("\n")));
    }

    let upload_jobs: Vec<&str> = jobs
        .iter()
        .filter(|(_, body)| body.contains("actions/upload-pages-artifact"))
        .map(|(name, _)| name.as_str())
        .collect();
    let deploy_jobs: Vec<(&str, &str)> = jobs
        .iter()
        .filter(|(_, body)| body.contains("actions/deploy-pages"))
        .map(|(name, body)| (name.as_str(), body.as_str()))
        .collect();

    let [upload_job] = upload_jobs.as_slice() else {
        return Err(format!("expected 1 upload-pages-artifact job, found {upload_jobs:?}").into());
    };
    let [(deploy_job, deploy_body)] = deploy_jobs.as_slice() else {
        return Err(format!("expected 1 deploy-pages job, found {}", deploy_jobs.len()).into());
    };
    assert_ne!(
        upload_job, deploy_job,
        "upload-pages-artifact and deploy-pages must live in separate jobs so \
         artifact indexing settles before deploy and re-running deploy never \
         uploads a duplicate `github-pages` artifact"
    );
    assert!(
        deploy_body
            .lines()
            .any(|l| l == format!("needs: {upload_job}")),
        "job `{deploy_job}` must declare `needs: {upload_job}`"
    );
    Ok(())
}
