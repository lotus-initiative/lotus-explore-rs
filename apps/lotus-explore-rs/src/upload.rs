// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Browser file extraction and bounded text reads. The native half is inert so
//! callers compile unchanged across targets.

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::JsFuture;

/// Maximum accepted curation upload size (16 MiB).
#[cfg(target_arch = "wasm32")]
const MAX_UPLOAD_BYTES: f64 = 16.0 * 1024.0 * 1024.0;

/// Browser `Blob`; `()` on native.
#[cfg(target_arch = "wasm32")]
pub type UploadBlob = web_sys::Blob;

/// Unused on native.
#[cfg(not(target_arch = "wasm32"))]
pub type UploadBlob = ();

/// A file extracted from a form-data or drag-drop event.
#[derive(Debug)]
pub struct ExtractedFile {
    /// Blob to read as UTF-8 text.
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

    /// Selected browser file exceeded `MAX_UPLOAD_BYTES`.
    #[cfg(target_arch = "wasm32")]
    #[error("The selected file exceeds the 16 MiB upload limit.")]
    FileTooLarge,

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

/// Extract a blob from the first entry of `evt.data().files()`.
///
/// # Errors
/// Returns an error if the file is not a `Blob`.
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

/// Read a bounded browser blob as UTF-8 text.
///
/// # Errors
/// Returns an error if the blob exceeds 16 MiB or cannot be decoded as text.
#[cfg(target_arch = "wasm32")]
pub async fn read_blob_string(blob: &UploadBlob) -> Result<String, UploadError> {
    if blob.size() > MAX_UPLOAD_BYTES {
        return Err(UploadError::FileTooLarge);
    }
    let text = JsFuture::from(blob.text())
        .await
        .map_err(UploadError::from)?;
    text.as_string()
        .ok_or_else(|| UploadError::UploadBlob("Blob.text() did not resolve to a string".into()))
}

/// Native stub.
///
/// # Errors
/// Always returns `Err`.
#[cfg(not(target_arch = "wasm32"))]
pub async fn read_blob_string(_blob: &UploadBlob) -> Result<String, UploadError> {
    Err(UploadError::other(
        "read_blob_string only available on WASM targets",
    ))
}
