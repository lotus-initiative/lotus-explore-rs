// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Tests for the asset pins.

use super::*;
use crate::test_support::err;

#[test]
fn the_digest_of_a_known_input_is_its_published_sha256() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn matching_bytes_pass_and_any_other_bytes_are_refused() {
    let digest = sha256_hex(b"payload");
    assert!(verify("u", b"payload", Some(&digest)).is_ok());
    assert!(
        verify("u", b"payload", Some(&digest.to_uppercase())).is_ok(),
        "hex case is not significant"
    );
    let message = err(verify("https://cdn/x.js", b"tampered", Some(&digest)));
    assert!(message.contains("https://cdn/x.js"), "got {message}");
    assert!(
        message.contains(&digest),
        "names the expected digest: {message}"
    );
}

#[test]
fn a_file_with_no_pinned_digest_is_not_checked() {
    assert!(verify("u", b"anything", None).is_ok());
}

#[test]
fn every_executable_file_at_its_pinned_version_has_a_digest() {
    for file in ["RDKit_minimal.js", "RDKit_minimal.wasm"] {
        assert!(
            vendored_digest("rdkit", RDKIT_VERSION, file).is_some(),
            "{file}"
        );
    }
    assert!(vendored_digest("scholia", SCHOLIA_COMMIT, "citation.js").is_some());
    assert_eq!(
        vendored_digest("rdkit", RDKIT_VERSION, "LICENSE.txt"),
        None,
        "licences are not hashed"
    );
    assert_eq!(
        vendored_digest("rdkit", "2000.1.1", "RDKit_minimal.js"),
        None,
        "another version has no digest to check against"
    );
}

#[test]
fn every_pinned_digest_is_64_hex_digits() {
    let all = RDKIT_DIGESTS
        .iter()
        .chain(SCHOLIA_DIGESTS)
        .map(|(_, d)| *d)
        .chain([KETCHER_ZIP_SHA256]);
    for digest in all {
        assert_eq!(digest.len(), 64, "{digest}");
        assert!(
            digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
    }
}

#[test]
fn an_unpinned_version_is_refused_without_the_opt_in() {
    let message = err(require_pinned(
        "RDKit",
        "latest-thing",
        RDKIT_VERSION,
        false,
    ));
    assert!(message.contains(RDKIT_VERSION), "got {message}");
    assert!(
        message.contains("LOTUS_ALLOW_UNPINNED_ASSETS"),
        "got {message}"
    );
    assert!(require_pinned("RDKit", "latest-thing", RDKIT_VERSION, true).is_ok());
    assert!(require_pinned("RDKit", RDKIT_VERSION, RDKIT_VERSION, false).is_ok());
}

#[test]
fn only_a_plain_yes_opts_in_to_unpinned_assets() {
    for value in ["1", "true", "yes"] {
        assert!(allow_unpinned_from(value), "{value}");
    }
    for value in ["", "0", "no", "false", "YES "] {
        assert!(!allow_unpinned_from(value), "{value:?}");
    }
}

#[test]
fn a_warning_is_given_only_for_a_version_other_than_the_pin() {
    assert_eq!(
        unpinned_warning("RDKit", RDKIT_VERSION, RDKIT_VERSION),
        None
    );
    let warning = unpinned_warning("RDKit", "latest-thing", RDKIT_VERSION);
    assert!(
        warning.is_some_and(|w| w.contains("latest-thing") && w.contains(RDKIT_VERSION)),
        "a different version is named against the pin"
    );
}
