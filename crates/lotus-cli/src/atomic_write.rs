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

/// `fsync` `tmp` and atomically rename it onto `path`.
fn sync_and_persist(tmp: tempfile::NamedTempFile, path: &Path) -> anyhow::Result<()> {
    tmp.as_file()
        .sync_all()
        .with_context(|| format!("could not sync temporary output for {}", path.display()))?;

    tmp.persist(path)
        .map_err(|err| anyhow::anyhow!("could not write {}: {}", path.display(), err.error))?;
    Ok(())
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

    sync_and_persist(tmp, path)
}

/// Buffered same-directory temporary file writer that creates the parent
/// directory and temporary file only on the first `write` call.
///
/// If an upstream operation fails before any bytes are written, no directory or
/// temporary file is created on disk.
pub struct LazyAtomicWriter<'a> {
    target: &'a Path,
    inner: Option<BufWriter<tempfile::NamedTempFile>>,
}

impl<'a> LazyAtomicWriter<'a> {
    /// Prepare a lazy atomic writer targeting `target`.
    #[must_use]
    pub const fn new(target: &'a Path) -> Self {
        Self {
            target,
            inner: None,
        }
    }

    /// Flush buffered bytes, `sync_all`, and atomically persist onto `target`.
    pub fn finish(mut self) -> anyhow::Result<()> {
        let Some(writer) = self.inner.take() else {
            return write_bytes_atomic(self.target, &[]);
        };
        let tmp = writer.into_inner().map_err(|err| {
            anyhow::anyhow!(
                "could not flush temporary output for {}: {}",
                self.target.display(),
                err.error()
            )
        })?;
        sync_and_persist(tmp, self.target)
    }
}

impl Write for LazyAtomicWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.inner.is_none() {
            let parent = parent_dir_for(self.target);
            std::fs::create_dir_all(parent)?;
            let tmp = tempfile::Builder::new()
                .prefix(".lotus-tmp-")
                .tempfile_in(parent)?;
            self.inner = Some(BufWriter::new(tmp));
        }
        let Some(writer) = self.inner.as_mut() else {
            unreachable!("inner writer initialized immediately above");
        };
        writer.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.as_mut().map_or(Ok(()), Write::flush)
    }
}

#[cfg(test)]
mod tests {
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
}
