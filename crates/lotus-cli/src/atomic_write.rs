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
#[path = "atomic_write/tests.rs"]
mod tests;
