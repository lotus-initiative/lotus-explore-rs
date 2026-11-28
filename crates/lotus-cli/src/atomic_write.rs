// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Atomic file writers via same-directory temporary files.

use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::Context as _;

/// Directory in which to stage a temporary file before renaming onto `path`.
///
/// Bare filenames such as `Path::new("out.tsv")` return `Some("")` from
/// `Path::parent()`; falling back to `"."` keeps staging in the working
/// directory so `persist` never crosses filesystems.
pub fn parent_dir_for(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

/// Write `bytes` to `path` atomically via a same-directory temporary file.
pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    write_with_atomic(path, |writer| {
        writer.write_all(bytes)?;
        Ok(())
    })
}

/// Stream output into a same-directory temporary file, flush and `sync_all` it,
/// and atomically replace `path` only if `write_fn` succeeds.
pub fn write_with_atomic(
    path: &Path,
    write_fn: impl FnOnce(&mut BufWriter<&mut std::fs::File>) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let parent = parent_dir_for(path);
    std::fs::create_dir_all(parent)
        .with_context(|| format!("could not create directory {}", parent.display()))?;

    let mut tmp = tempfile::Builder::new()
        .prefix(".lotus-tmp-")
        .tempfile_in(parent)
        .with_context(|| format!("could not create temporary file in {}", parent.display()))?;

    {
        let mut writer = BufWriter::new(tmp.as_file_mut());
        write_fn(&mut writer)?;
        writer
            .flush()
            .with_context(|| format!("could not flush temporary output for {}", path.display()))?;
    }

    tmp.as_file()
        .sync_all()
        .with_context(|| format!("could not sync temporary output for {}", path.display()))?;

    tmp.persist(path)
        .map_err(|err| anyhow::anyhow!("could not write {}: {}", path.display(), err.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::{parent_dir_for, write_bytes_atomic, write_with_atomic};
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
}
