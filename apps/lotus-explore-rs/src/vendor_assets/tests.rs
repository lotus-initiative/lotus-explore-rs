// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `vendor_assets`, in their own file.

use super::{in_folder, last_segment, web_asset_url};

/// The published site is at a subpath, `https://lotus-initiative.github.io/lotus-explore-rs/`,
/// so a web asset URL must be **relative**. Rooting it broke the deployed site
/// outright: every asset 404'd and the editor and the toolkit both vanished,
/// while a local dev server at `/` kept working, so nothing local caught it.
#[test]
fn a_web_url_is_relative_so_it_survives_a_subpath() {
    for (bundled, expected) in [
        ("rdkit", "assets/rdkit"),
        ("ketcher", "assets/ketcher"),
        ("assets/rdkit", "assets/rdkit"),
        ("/assets/rdkit", "assets/rdkit"),
    ] {
        let url = web_asset_url(bundled);
        assert_eq!(url, expected, "for {bundled}");
        assert!(
            !url.starts_with('/'),
            "{url} is root-relative and 404s on a site published under a subpath"
        );
    }
}

/// The editor is loaded in a frame, so the whole thing has to resolve to the
/// same base whether the file is fetched as a subresource or given to a frame.
#[test]
fn a_file_is_joined_onto_its_folder() {
    assert_eq!(
        in_folder(&web_asset_url("ketcher"), "index.html"),
        "assets/ketcher/index.html"
    );
}

/// Nothing may address a file outside the folder.
#[test]
fn a_traversal_cannot_climb_out_of_the_bundle() {
    for input in ["ketcher/../../etc/passwd", "../rdkit", "a/b/../../../c"] {
        let url = web_asset_url(input);
        assert!(!url.contains(".."), "{input} escaped: {url}");
    }
    assert_eq!(last_segment("a/b/c"), "c");
}

#[test]
fn browser_asset_urls_resolve_from_deployment_root_on_nested_routes() {
    use crate::features::explore::url_state::resolve_deployment_href;

    let ketcher = format!("/{}", in_folder(&web_asset_url("ketcher"), "index.html"));
    let rdkit = format!(
        "/{}",
        in_folder(&web_asset_url("rdkit"), "RDKit_minimal.js")
    );
    for (attr, pathname, rel, expected) in [
        (None, "/", &ketcher, "/assets/ketcher/index.html"),
        (None, "/draw/", &ketcher, "/assets/ketcher/index.html"),
        (
            Some("/lotus-explore-rs/"),
            "/lotus-explore-rs/draw/",
            &ketcher,
            "/lotus-explore-rs/assets/ketcher/index.html",
        ),
        (
            None,
            "/lotus-explore-rs/curation/",
            &rdkit,
            "/lotus-explore-rs/assets/rdkit/RDKit_minimal.js",
        ),
    ] {
        assert_eq!(resolve_deployment_href(attr, pathname, rel), expected);
    }
}
