// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Browser file extraction and streaming line reads. The native half is inert:
//! a caller compiles unchanged and the two signatures cannot drift apart. Clippy
//! reads the inert half as several mistakes that editing it cannot fix, because
//! the stub has to keep the signature the wasm half has.

#[cfg(target_arch = "wasm32")]
use js_sys::Uint8Array;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::JsFuture;

/// Browser `Blob`; `()` on native.
#[cfg(target_arch = "wasm32")]
pub type UploadBlob = web_sys::Blob;

/// Unused on native.
#[cfg(not(target_arch = "wasm32"))]
pub type UploadBlob = ();

/// A file extracted from a form-data or drag-drop event.
#[derive(Debug)]
pub struct ExtractedFile {
    /// Blob for streaming reads.
    pub blob: UploadBlob,
}

/// Upload blob read error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UploadError {
    /// A JS call failed.
    #[cfg_attr(
        all(test, not(target_arch = "wasm32")),
        expect(dead_code, reason = "constructed only by wasm32 JsValue conversion")
    )]
    #[error("blob read error: {0}")]
    UploadBlob(String),

    /// Selected browser file cannot be inspected via `web_sys::File`.
    #[cfg(target_arch = "wasm32")]
    #[error("This file type is not supported in the browser.")]
    UnsupportedFileType,

    /// Selected browser file cannot be cast to a `Blob`.
    #[cfg(target_arch = "wasm32")]
    #[error("Unable to read the selected file as a blob.")]
    NotABlob,

    /// App-level validation error, raised by the native stubs.
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{0}")]
    Other(String),
}

impl UploadError {
    /// Wrap a message.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn other(msg: impl Into<String>) -> Self {
        Self::Other(msg.into())
    }
}

#[cfg(target_arch = "wasm32")]
impl From<wasm_bindgen::JsValue> for UploadError {
    fn from(value: wasm_bindgen::JsValue) -> Self {
        use wasm_bindgen::JsCast;
        Self::UploadBlob(value.dyn_ref::<js_sys::JsString>().map_or_else(
            || format!("{value:?}"),
            |s| s.as_string().unwrap_or_default(),
        ))
    }
}

/// Chunk size for blob reads.
#[cfg(target_arch = "wasm32")]
const CHUNK_SIZE: usize = 16 * 1024 * 1024;

/// Chunked line reader over a blob; yields lines without trailing `\n`/`\r`.
#[cfg(target_arch = "wasm32")]
#[derive(Debug)]
pub struct UploadBlobLines {
    blob: UploadBlob,
    /// The blob's size, which bounds the chunk reads. Not exposed: nothing
    /// outside this module reads it, and an accessor nobody calls is an
    /// accessor someone has to keep correct.
    total_bytes: u64,
    offset: u64,
    buffer: Vec<u8>,
    buf_start: usize,
}

#[cfg(target_arch = "wasm32")]
impl UploadBlobLines {
    /// New reader for `blob`.
    #[must_use]
    pub fn new(blob: &UploadBlob) -> Self {
        // `Blob::size()` is f64; exact well below 2^53 for any real upload.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "JS Blob::size() is an integer f64 below 2^53"
        )]
        let total_bytes = blob.size() as u64;
        Self {
            blob: blob.clone(),
            total_bytes,
            offset: 0,
            buffer: Vec::with_capacity(CHUNK_SIZE),
            buf_start: 0,
        }
    }

    /// Next line, or `Ok(None)` at end of stream.
    pub async fn next_line(&mut self) -> Result<Option<String>, UploadError> {
        loop {
            // Complete line already buffered?
            if let Some(line) = self.take_line_from_buffer() {
                return Ok(Some(line));
            }

            // Otherwise check for EOF.
            if self.offset >= self.total_bytes {
                if self.buf_start < self.buffer.len() {
                    // `buf_start <= buffer.len()` is an invariant.
                    let tail = self.buffer.get(self.buf_start..).unwrap_or_default();
                    let remaining = String::from_utf8_lossy(tail).into_owned();
                    self.buf_start = self.buffer.len();
                    return Ok(Some(remaining));
                }
                return Ok(None);
            }

            self.load_next_chunk().await?;
        }
    }

    fn take_line_from_buffer(&mut self) -> Option<String> {
        // `buf_start` and `pos` both come from this slice, so they are in bounds.
        let available = self.buffer.get(self.buf_start..).unwrap_or_default();
        if let Some(pos) = available.iter().position(|b| *b == b'\n') {
            let line_bytes = available.get(..pos).unwrap_or_default();
            let mut line = String::from_utf8_lossy(line_bytes).into_owned();
            self.buf_start += pos + 1;
            if line.ends_with('\r') {
                line.pop();
            }
            // Compact once mostly consumed.
            if self.buf_start > self.buffer.len() / 2 {
                self.buffer.drain(..self.buf_start);
                self.buf_start = 0;
            }
            Some(line)
        } else {
            None
        }
    }

    async fn load_next_chunk(&mut self) -> Result<(), UploadError> {
        let start = self.offset;
        let end = (self.offset + CHUNK_SIZE as u64).min(self.total_bytes);
        // The JS binding takes f64; offsets stay well below 2^53.
        #[expect(
            clippy::cast_precision_loss,
            reason = "file chunk byte offsets stay well below 2^53"
        )]
        let (start_f64, end_f64) = (start as f64, end as f64);
        let slice = self
            .blob
            .slice_with_f64_and_f64(start_f64, end_f64)
            .map_err(UploadError::from)?;
        let bytes = JsFuture::from(slice.array_buffer()).await?;
        let array = Uint8Array::new(&bytes);
        let chunk_len = array.byte_length() as usize;
        let mut chunk_bytes = vec![0u8; chunk_len];
        array.copy_to(&mut chunk_bytes);
        self.buffer.extend_from_slice(&chunk_bytes);
        self.offset = end;
        // Yield so the UI stays responsive between chunks.
        lotus_search::reqwest_client::yield_to_browser().await;
        Ok(())
    }
}

/// Extract a blob from the first entry of `evt.data().files()`.
/// # Errors
/// Returns a message if the file is not a `Blob`.
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::unnecessary_wraps,
        reason = "the wasm branch returns `Err`; the lint fires only where that branch is absent"
    )
)]
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::missing_const_for_fn,
        reason = "wasm32 arm downcasts web_sys::File to Blob"
    )
)]
pub fn extract_blob_from_file_data(
    files: &[dioxus::html::FileData],
) -> Result<Option<ExtractedFile>, UploadError> {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        type WebFile = web_sys::File;

        let Some(file) = files.iter().next() else {
            return Ok(None);
        };

        let Some(web_file) = file.inner().downcast_ref::<WebFile>() else {
            return Err(UploadError::UnsupportedFileType);
        };

        let blob = web_file
            .clone()
            .dyn_into::<UploadBlob>()
            .map_err(|_| UploadError::NotABlob)?;
        Ok(Some(ExtractedFile { blob }))
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = files;
        Ok(None)
    }
}

/// Stream a blob to a string; avoids loading the whole file at once.
/// # Errors
/// Returns an error if the blob cannot be read or contains invalid UTF-8.
#[cfg(target_arch = "wasm32")]
pub async fn read_blob_string(blob: &UploadBlob) -> Result<String, UploadError> {
    let mut reader = UploadBlobLines::new(blob);
    let mut out = String::new();
    while let Some(line) = reader.next_line().await? {
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

/// Native stub.
/// # Errors
/// Always returns `Err`.
#[cfg(not(target_arch = "wasm32"))]
pub async fn read_blob_string(_blob: &UploadBlob) -> Result<String, UploadError> {
    Err(UploadError::other(
        "read_blob_string only available on WASM targets",
    ))
}
