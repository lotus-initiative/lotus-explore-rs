// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Tests for [`AppRepository`](super::AppRepository).

#![allow(clippy::expect_used)]

use super::AppRepository;
use crate::repositories::mock::MockRepository;
use lotus_explore_core::ports::RepositoryError;
use std::io::Read;

#[test]
fn default_sparql_tempfile_spools_body_and_rewinds() {
    let repo = MockRepository::sparql_only(b"compound,taxon\nQ1,Q2\n".to_vec());
    let mut file = futures::executor::block_on(repo.sparql_tempfile("SELECT * WHERE {}"))
        .expect("tempfile spool succeeds");
    let mut contents = String::new();
    file.as_file_mut()
        .read_to_string(&mut contents)
        .expect("rewound tempfile is readable from start");
    assert_eq!(contents, "compound,taxon\nQ1,Q2\n");
}

#[test]
fn default_sparql_tempfile_propagates_transport_error() {
    let repo = MockRepository::sparql_error("endpoint down");
    let err = futures::executor::block_on(repo.sparql_tempfile("SELECT * WHERE {}"))
        .expect_err("transport failure must propagate");
    assert_eq!(
        err,
        RepositoryError::network("endpoint down"),
        "transport error should pass through unchanged"
    );
}

#[test]
fn browser_streaming_and_yield_paths_never_use_zero_delay_set_timeout() {
    let app_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo_files = [
        app_dir.join("src/repositories/hybrid.rs"),
        app_dir.join("src/upload.rs"),
        app_dir.join("../../crates/lotus-search/src/reqwest_client/wasm.rs"),
        app_dir.join("../../crates/lotus-search/src/reqwest_client/wasm/clock.rs"),
        app_dir.join("../../crates/lotus-search/src/reqwest_client/wasm/pacing.rs"),
        app_dir.join("../../crates/lotus-search/src/reqwest_client/wasm/primitives.rs"),
    ];
    for path in repo_files {
        let source = std::fs::read_to_string(&path).expect("read browser async source");
        assert!(
            !source.contains("TimeoutFuture::new(0)"),
            "{} must yield via MessageChannel (`yield_to_browser`) instead of `TimeoutFuture::new(0)`",
            path.display()
        );
    }
}
