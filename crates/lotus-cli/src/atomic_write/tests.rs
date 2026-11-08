// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `atomic_write`.

#![allow(clippy::expect_used)]

use super::{LazyAtomicWriter, parent_dir_for, write_bytes_atomic, write_with_atomic};
use std::io::Write as _;
use std::path::Path;

#[test]
fn parent_dir_for_handles_bare_and_nested_paths() {
    assert_eq!(parent_dir_for(Path::new("out.txt")), Path::new("."));
    assert_eq!(
        parent_dir_for(Path::new("nested/dir/out.txt")),
        Path::new("nested/dir")
    );
}

#[test]
fn write_bytes_atomic_creates_nested_dirs_and_writes_exact_bytes() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let target = dir.path().join("a/b/out.csv");
    write_bytes_atomic(&target, b"col\nval\n").expect("atomic write succeeds");

    assert_eq!(
        std::fs::read(&target).expect("read written file"),
        b"col\nval\n"
    );
    let entries: Vec<_> = std::fs::read_dir(dir.path().join("a/b"))
        .expect("read target dir")
        .collect();
    assert_eq!(entries.len(), 1, "no temporary debris may remain");
}

#[test]
fn write_bytes_atomic_overwrites_existing_file_without_temp_debris() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let target = dir.path().join("existing.tsv");
    std::fs::write(&target, b"old-content").expect("seed existing file");

    write_bytes_atomic(&target, b"new-content").expect("atomic overwrite succeeds");

    assert_eq!(
        std::fs::read(&target).expect("read overwritten file"),
        b"new-content"
    );
    let entries: Vec<_> = std::fs::read_dir(dir.path())
        .expect("read target dir")
        .collect();
    assert_eq!(entries.len(), 1, "only target file may exist after persist");
}

#[test]
fn write_with_atomic_preserves_existing_file_and_cleans_up_on_writer_error() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let target = dir.path().join("report.txt");
    std::fs::write(&target, b"original-bytes").expect("seed existing file");

    let err = write_with_atomic(&target, |writer| {
        writer.write_all(b"partial-corrupt")?;
        anyhow::bail!("simulated write failure");
    })
    .expect_err("writer failure must propagate");

    assert!(err.to_string().contains("simulated write failure"));
    assert_eq!(
        std::fs::read(&target).expect("read preserved file"),
        b"original-bytes",
        "failed write must leave pre-existing file untouched"
    );
    let entries: Vec<_> = std::fs::read_dir(dir.path())
        .expect("read target dir")
        .collect();
    assert_eq!(
        entries.len(),
        1,
        "temporary file must be removed on failure"
    );
}

#[test]
fn lazy_atomic_writer_defers_dir_creation_until_first_write_and_flushes() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let missing_dir = dir.path().join("never-created");
    let target = missing_dir.join("out.csv");

    let mut unused = LazyAtomicWriter::new(&target);
    unused.flush().expect("flush before write is a no-op");
    drop(unused);
    assert!(
        !missing_dir.exists(),
        "dropping LazyAtomicWriter with no writes must not create parent directory"
    );

    let empty_target = dir.path().join("empty/out.csv");
    LazyAtomicWriter::new(&empty_target)
        .finish()
        .expect("finish with zero writes writes empty file");
    assert_eq!(
        std::fs::read(&empty_target).expect("empty target readable"),
        b""
    );

    let streamed_dir = dir.path().join("streamed");
    let streamed_target = streamed_dir.join("out.csv");
    let mut writer = LazyAtomicWriter::new(&streamed_target);
    writer.write_all(b"hello ").expect("first write");
    writer.flush().expect("flush");
    let staged_path = std::fs::read_dir(&streamed_dir)
        .expect("read staged dir")
        .next()
        .expect("staged temp file exists")
        .expect("dir entry")
        .path();
    assert_eq!(
        std::fs::read(&staged_path).expect("staged temp file readable"),
        b"hello ",
        "flush must push buffered bytes to the staged tempfile"
    );
    writer.write_all(b"world").expect("second write");
    writer.finish().expect("finish persists");
    assert_eq!(
        std::fs::read(&streamed_target).expect("streamed target readable"),
        b"hello world"
    );
}
