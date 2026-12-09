// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Tests for the `archive` subcommand's helper functions.
#![allow(clippy::expect_used)]

use super::*;

const VALID_SHA: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn validate_source_code_url_accepts_https_with_commit_sha() {
    let url = format!("https://github.com/lotus-initiative/lotus-explore-rs/commit/{VALID_SHA}");
    assert_eq!(validate_source_code_url(&url).expect("url is valid"), url);
}

#[test]
fn validate_source_code_url_rejects_http() {
    let url = format!("http://github.com/lotus-initiative/lotus-explore-rs/commit/{VALID_SHA}");
    assert!(validate_source_code_url(&url).is_err());
}

#[test]
fn validate_source_code_url_rejects_missing_commit_suffix() {
    assert!(
        validate_source_code_url("https://github.com/lotus-initiative/lotus-explore-rs").is_err()
    );
}

#[test]
fn validate_source_code_url_rejects_short_sha() {
    let url = "https://github.com/lotus-initiative/lotus-explore-rs/commit/abc123".to_string();
    assert!(validate_source_code_url(&url).is_err());
}

#[test]
fn validate_source_code_url_rejects_non_hex_sha() {
    let url = format!(
        "https://github.com/lotus-initiative/lotus-explore-rs/commit/{}",
        "z".repeat(40)
    );
    assert!(validate_source_code_url(&url).is_err());
}

#[test]
fn validate_source_code_url_rejects_empty_or_whitespace_host() {
    assert!(validate_source_code_url(&format!("https:///commit/{VALID_SHA}")).is_err());
    assert!(validate_source_code_url(&format!("https://:443/commit/{VALID_SHA}")).is_err());
    assert!(validate_source_code_url(&format!("https://bad host/commit/{VALID_SHA}")).is_err());
}

#[test]
fn parse_iso_utc_parses_valid_rfc3339() {
    let dt = parse_iso_utc("2025-01-15T12:30:00Z").expect("valid RFC3339");
    assert_eq!(dt.year, 2025);
    assert_eq!(dt.month, 1);
    assert_eq!(dt.day, 15);
}

#[test]
fn parse_deposition_id_some_when_present() {
    let result = parse_deposition_id("42").expect("42 is numeric");
    assert!(result.is_some());
    assert_eq!(result.expect("42 parsed").0, 42);
}

#[test]
fn parse_deposition_id_rejects_non_numeric() {
    let result = parse_deposition_id("not-a-number");
    assert!(result.is_err());
}

#[test]
fn parse_deposition_id_rejects_zero() {
    let result = parse_deposition_id("0");
    assert!(result.is_err());
}

#[test]
fn zenodo_metadata_builds_with_valid_inputs() {
    let url = format!("https://github.com/lotus-initiative/lotus-explore-rs/commit/{VALID_SHA}");
    let date = lotus_model::utc::UtcDateTime {
        year: 2025,
        month: 1,
        day: 15,
        hour: 0,
        minute: 0,
        second: 0,
    };
    let metadata = zenodo_metadata("Test Title", "Test Creator", date, &url);
    assert_eq!(metadata.title, "Test Title".to_string());
    assert_eq!(metadata.creators.len(), 1);
    assert_eq!(metadata.upload_type, "dataset");
    assert_eq!(metadata.access_right, "open");
    assert_eq!(metadata.license, "cc-by-4.0");
    assert_eq!(metadata.publication_date, "2025-01-15");
    assert_eq!(metadata.keywords.len(), 3);
    assert_eq!(metadata.related_identifiers.len(), 1);
    assert!(
        !metadata.description_html.contains("smiles-rs"),
        "description must not falsely claim a smiles-rs parse-error report"
    );
}

/// A fresh, empty temporary directory owned by the test.
fn scratch_dir() -> tempfile::TempDir {
    tempfile::tempdir().expect("create tempdir")
}

#[test]
fn write_archive_files_writes_the_three_artifacts_under_their_names() {
    let dir = scratch_dir();
    let dir_path = dir.path().to_path_buf();
    let fetched_at = parse_iso_utc("2025-01-15T12:30:05Z").expect("valid RFC3339");
    let artifacts = lotus_export::archive::ArchiveArtifacts {
        archive: vec![0x1f, 0x8b, 0x08],
        manifest: "{\"records\":1}".to_string(),
        checksums: "abc  archive\n".to_string(),
    };

    let (archive, manifest, checksums) =
        write_archive_files(Some(&dir_path), &archive_filename(fetched_at), &artifacts)
            .expect("files are written");

    assert_eq!(
        archive,
        dir_path.join("lotus-wikidata-smiles-20250115T123005Z.tar.gz")
    );
    assert_eq!(
        manifest,
        dir_path.join("lotus-wikidata-smiles.manifest.json")
    );
    assert_eq!(checksums, dir_path.join("lotus-wikidata-smiles.SHA256SUMS"));
    assert_eq!(
        std::fs::read(&archive).expect("archive"),
        vec![0x1f, 0x8b, 0x08]
    );
    assert_eq!(
        std::fs::read_to_string(&manifest).expect("manifest"),
        "{\"records\":1}"
    );
    assert_eq!(
        std::fs::read_to_string(&checksums).expect("checksums"),
        "abc  archive\n"
    );
}

#[test]
fn archive_upload_paths_names_each_upload_after_its_file() {
    let specs = archive_upload_paths(
        std::path::Path::new("out/a.tar.gz"),
        std::path::Path::new("out/m.json"),
        std::path::Path::new("out/SUMS"),
    )
    .expect("three distinct names");
    let uploaded: Vec<(&str, &std::path::Path)> = specs
        .iter()
        .map(|spec| (spec.filename.as_str(), spec.path.as_path()))
        .collect();
    assert_eq!(
        uploaded,
        vec![
            ("a.tar.gz", std::path::Path::new("out/a.tar.gz")),
            ("m.json", std::path::Path::new("out/m.json")),
            ("SUMS", std::path::Path::new("out/SUMS")),
        ]
    );
}

#[test]
fn a_dry_run_states_the_plan_for_a_first_record_and_for_a_new_version() {
    let (archive, manifest, checksums) = (
        std::path::Path::new("out/a.tar.gz"),
        std::path::Path::new("out/m.json"),
        std::path::Path::new("out/SUMS"),
    );
    assert_eq!(
        dry_run_zenodo(archive, manifest, checksums, None).expect("a valid plan"),
        "lotus: Zenodo dry run OK — metadata valid, 3 files ready, plan: publish the \
         initial Zenodo record"
    );
    assert_eq!(
        dry_run_zenodo(archive, manifest, checksums, Some(zenodo::DepositionId(42)))
            .expect("a valid plan"),
        "lotus: Zenodo dry run OK — metadata valid, 3 files ready, plan: publish a new \
         version from deposition 42"
    );
}

#[test]
fn a_dry_run_reports_an_upload_plan_that_cannot_be_built() {
    // Two files with the same name would collide in the Zenodo bucket.
    // An error, so the command exits non-zero rather than printing "failed"
    // and reporting success.
    let err = dry_run_zenodo(
        std::path::Path::new("one/same"),
        std::path::Path::new("two/same"),
        std::path::Path::new("out/SUMS"),
        None,
    )
    .expect_err("a plan with a collision is an error");
    assert_eq!(
        err.to_string(),
        "Zenodo dry run failed: upload spec: prepare Zenodo upload specs: \
         duplicate upload filename: same"
    );
}

/// The checksums file must name the archive by the name it is written under, or
/// `sha256sum -c` fails for anyone who downloads the deposit.
#[test]
fn the_checksums_file_names_the_archive_that_was_written() {
    let dir = scratch_dir();
    let dir_path = dir.path().to_path_buf();
    let fetched_at = parse_iso_utc("2025-01-15T12:30:05Z").expect("valid RFC3339");
    let filename = archive_filename(fetched_at);
    let artifacts =
        lotus_export::archive::write_archive(&lotus_export::archive::WriteArchiveInput {
            fetched_at: "2025-01-15T12:30:05Z",
            archive_filename: &filename,
            endpoint: "https://qlever.example/wikidata",
            source_records: 0,
            missing_inchi_key_records: &[],
            records: &[],
            parse_errors: &[],
        })
        .expect("an empty archive serialises");

    let (archive, _, checksums) =
        write_archive_files(Some(&dir_path), &filename, &artifacts).expect("files are written");

    let written = archive
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .expect("a utf-8 file name");
    let sums = std::fs::read_to_string(&checksums).expect("checksums");
    assert!(
        sums.lines()
            .any(|line| line.ends_with(&format!("  {written}"))),
        "SHA256SUMS does not name {written}:\n{sums}"
    );
}

#[tokio::test]
async fn archive_rejects_invalid_now_before_contacting_sparql() {
    let err = archive(ArchiveArgs {
        output: None,
        dry_run: false,
        publish: false,
        creator: "The LOTUS Initiative".to_string(),
        now: Some("not-a-timestamp".to_string()),
    })
    .await
    .expect_err("invalid --now must fail before making HTTP requests");
    assert!(
        err.to_string().contains("invalid"),
        "unexpected error: {err}"
    );
}

#[tokio::test]
async fn publish_to_zenodo_rejects_missing_source_url_and_duplicate_uploads_offline() {
    let fetched_at = parse_iso_utc("2025-01-15T12:30:05Z").expect("valid RFC3339");
    let missing_url_err = crate::archive_cmd::publish_to_zenodo_from(
        "LOTUS Wikidata SMILES — 2025-01-15",
        "The LOTUS Initiative",
        fetched_at,
        None,
        std::path::Path::new("one/archive.tar.gz"),
        std::path::Path::new("two/manifest.json"),
        std::path::Path::new("out/SUMS"),
        |_| Err(std::env::VarError::NotPresent),
    )
    .await
    .expect_err("missing SOURCE_CODE_URL must fail offline");
    assert!(
        missing_url_err.to_string().contains("SOURCE_CODE_URL"),
        "unexpected error: {missing_url_err}"
    );

    let valid_url =
        format!("https://github.com/lotus-initiative/lotus-explore-rs/commit/{VALID_SHA}");
    let dup_err = crate::archive_cmd::publish_to_zenodo_from(
        "LOTUS Wikidata SMILES — 2025-01-15",
        "The LOTUS Initiative",
        fetched_at,
        None,
        std::path::Path::new("one/same"),
        std::path::Path::new("two/same"),
        std::path::Path::new("out/SUMS"),
        |key| match key {
            "SOURCE_CODE_URL" => Ok(valid_url.clone()),
            _ => Err(std::env::VarError::NotPresent),
        },
    )
    .await
    .expect_err("duplicate upload names must fail offline");
    assert!(
        dup_err.to_string().contains("duplicate upload filename"),
        "unexpected error: {dup_err}"
    );

    let direct_err = crate::archive_cmd::publish_to_zenodo(
        "LOTUS Wikidata SMILES — 2025-01-15",
        "The LOTUS Initiative",
        fetched_at,
        None,
        std::path::Path::new("one/same"),
        std::path::Path::new("two/same"),
        std::path::Path::new("out/SUMS"),
    )
    .await
    .expect_err("publish_to_zenodo must propagate env or upload validation errors offline");
    assert!(
        direct_err.to_string().contains("SOURCE_CODE_URL")
            || direct_err.to_string().contains("duplicate upload filename"),
        "unexpected offline error: {direct_err}"
    );
}

#[test]
fn env_lookup_helpers_resolve_deposition_id_and_source_url() {
    assert_eq!(
        crate::archive_cmd::root_deposition_id_from(|_| Err(std::env::VarError::NotPresent))
            .expect("absent"),
        None
    );
    assert_eq!(
        crate::archive_cmd::root_deposition_id_from(|_| Ok("99".to_string()))
            .expect("present")
            .map(|id| id.0),
        Some(99)
    );
    let url = format!("https://github.com/lotus-initiative/lotus-explore-rs/commit/{VALID_SHA}");
    assert_eq!(
        crate::archive_cmd::source_code_url_from(|_| Ok(url.clone())).expect("valid URL"),
        url
    );
    assert!(
        crate::archive_cmd::source_code_url_from(|_| Err(std::env::VarError::NotPresent)).is_err()
    );
    assert!(
        crate::archive_cmd::root_deposition_id_from(|_| Err(std::env::VarError::NotUnicode(
            std::ffi::OsString::from("bad")
        )))
        .is_err(),
        "non-UTF8 ZENODO_ROOT_DEPOSITION_ID must error"
    );
    let fallback_specs = archive_upload_paths(
        std::path::Path::new("/"),
        std::path::Path::new("/"),
        std::path::Path::new("/"),
    );
    assert!(
        fallback_specs.is_ok(),
        "fallback filenames for root paths must be distinct"
    );
}

#[tokio::test]
async fn archive_with_writes_local_artifacts_to_disk() {
    let dir = tempfile::tempdir().expect("tempdir");
    let smiles_json = serde_json::json!({
        "head": { "vars": ["compound", "inchiKey", "smiles", "smilesKind"] },
        "results": {
            "bindings": [{
                "compound": { "value": "http://www.wikidata.org/entity/Q1" },
                "inchiKey": { "value": "BSYNRYMUTXBXSQ-UHFFFAOYSA-N" },
                "smiles": { "value": "CC(=O)Oc1ccccc1C(=O)O" },
                "smilesKind": { "value": "canonical" }
            }]
        }
    })
    .to_string();
    let missing_json = serde_json::json!({
        "head": { "vars": ["compound", "smiles", "smilesKind"] },
        "results": { "bindings": [] }
    })
    .to_string();

    // 1. Local archive without publish succeeds and writes all 3 files.
    let http = lotus_search::testing::Scripted::new(vec![
        (200, smiles_json.as_str()),
        (200, missing_json.as_str()),
    ]);
    let code = crate::archive_cmd::archive_with(
        ArchiveArgs {
            output: Some(dir.path().to_path_buf()),
            dry_run: false,
            publish: false,
            creator: "The LOTUS Initiative".to_string(),
            now: Some("2025-02-01T00:00:00Z".to_string()),
        },
        &http,
        || Ok(None),
        || Ok(String::new()),
    )
    .await
    .expect("archive_with without publish must succeed");
    assert_eq!(code, std::process::ExitCode::SUCCESS, "expected exit 0");
    assert!(
        dir.path()
            .join("lotus-wikidata-smiles-20250201T000000Z.tar.gz")
            .exists(),
        "archive tar.gz must exist on disk"
    );
    assert!(
        dir.path()
            .join("lotus-wikidata-smiles.manifest.json")
            .exists(),
        "manifest JSON must exist on disk"
    );
    assert!(
        dir.path().join("lotus-wikidata-smiles.SHA256SUMS").exists(),
        "checksums file must exist on disk"
    );
}

#[tokio::test]
async fn archive_with_handles_dry_run_env_and_upstream_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let smiles_json = serde_json::json!({
        "head": { "vars": ["compound", "inchiKey", "smiles", "smilesKind"] },
        "results": { "bindings": [] }
    })
    .to_string();
    let missing_json = serde_json::json!({
        "head": { "vars": ["compound", "smiles", "smilesKind"] },
        "results": { "bindings": [] }
    })
    .to_string();

    // --publish --dry-run succeeds with valid SOURCE_CODE_URL and ZENODO_ROOT_DEPOSITION_ID.
    let valid_url =
        format!("https://github.com/lotus-initiative/lotus-explore-rs/commit/{VALID_SHA}");
    let http_dry = lotus_search::testing::Scripted::new(vec![
        (200, smiles_json.as_str()),
        (200, missing_json.as_str()),
    ]);
    let code_dry = crate::archive_cmd::archive_with(
        ArchiveArgs {
            output: Some(dir.path().to_path_buf()),
            dry_run: true,
            publish: true,
            creator: "The LOTUS Initiative".to_string(),
            now: Some("2025-02-01T00:00:00Z".to_string()),
        },
        &http_dry,
        || crate::archive_cmd::root_deposition_id_from(|_| Ok("12345".to_string())),
        || crate::archive_cmd::source_code_url_from(|_| Ok(valid_url.clone())),
    )
    .await
    .expect("dry-run with valid env must succeed");
    assert_eq!(code_dry, std::process::ExitCode::SUCCESS, "dry-run exit 0");

    // 3. --publish --dry-run fails when SOURCE_CODE_URL is missing.
    let http_missing_url = lotus_search::testing::Scripted::new(vec![
        (200, smiles_json.as_str()),
        (200, missing_json.as_str()),
    ]);
    let err_missing_url = crate::archive_cmd::archive_with(
        ArchiveArgs {
            output: Some(dir.path().to_path_buf()),
            dry_run: true,
            publish: true,
            creator: "The LOTUS Initiative".to_string(),
            now: Some("2025-02-01T00:00:00Z".to_string()),
        },
        &http_missing_url,
        || Ok(None),
        || crate::archive_cmd::source_code_url_from(|_| Err(std::env::VarError::NotPresent)),
    )
    .await
    .expect_err("dry-run without SOURCE_CODE_URL must fail");
    assert!(
        err_missing_url.to_string().contains("SOURCE_CODE_URL"),
        "missing SOURCE_CODE_URL error expected: {err_missing_url}"
    );

    // 4. Upstream HTTP failure returns Err("archive failed: ...").
    let http_err = lotus_search::testing::Scripted::new(vec![(500, "internal error")]);
    let err_upstream = crate::archive_cmd::archive_with(
        ArchiveArgs {
            output: Some(dir.path().to_path_buf()),
            dry_run: false,
            publish: false,
            creator: "The LOTUS Initiative".to_string(),
            now: Some("2025-02-01T00:00:00Z".to_string()),
        },
        &http_err,
        || Ok(None),
        || Ok(String::new()),
    )
    .await
    .expect_err("HTTP 500 must fail archive_with");
    assert!(
        err_upstream.to_string().contains("archive failed"),
        "expected archive failed prefix: {err_upstream}"
    );
}

#[test]
fn validate_source_code_url_rejects_userinfo_and_control_whitespace() {
    assert!(
        validate_source_code_url(&format!(
            "https://user:pw@github.com/org/repo/commit/{VALID_SHA}"
        ))
        .is_err()
    );
    assert!(
        validate_source_code_url(&format!("https://github.com/org/repo\n/commit/{VALID_SHA}"))
            .is_err()
    );
}

#[test]
fn parse_deposition_id_trims_and_treats_blank_as_none() {
    assert_eq!(parse_deposition_id("   ").expect("blank is none"), None);
    assert_eq!(
        parse_deposition_id(" 42 ")
            .expect("trimmed numeric")
            .map(|id| id.0),
        Some(42)
    );
}
