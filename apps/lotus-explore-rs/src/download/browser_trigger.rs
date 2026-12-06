// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Browser download triggers (Blob URLs, anchor clicks, and hidden POST forms)
//! plus filename sanitization shared with native file downloads.

#[cfg(target_arch = "wasm32")]
use super::DownloadError;
#[cfg(target_arch = "wasm32")]
use js_sys::Array;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::{JsCast, JsValue};
#[cfg(target_arch = "wasm32")]
use web_sys::{Blob, HtmlAnchorElement, Url};

/// Strip control characters; replace path separators and quotes with `_`.
#[must_use]
pub fn sanitize_filename(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.trim().chars() {
        if c.is_control() {
            continue;
        }
        match c {
            '/' | '\\' | '"' | '\'' | '\n' | '\r' => out.push('_'),
            _ => out.push(c),
        }
    }
    out.trim_matches('.').trim().to_string()
}

#[cfg(target_arch = "wasm32")]
fn blob_url_from_str(content: &str, mime: &str) -> Result<String, DownloadError> {
    let parts = Array::new();
    parts.push(&JsValue::from_str(content));

    let blob = {
        let options = web_sys::BlobPropertyBag::new();
        options.set_type(mime);
        Blob::new_with_str_sequence_and_options(&parts, &options)
            .or_else(|_| Blob::new_with_str_sequence(&parts))
    }
    .map_err(|e| DownloadError::Browser(format!("failed to create blob: {e:?}")))?;
    Url::create_object_url_with_blob(&blob)
        .map_err(|e| DownloadError::Browser(format!("failed to create object URL: {e:?}")))
}

#[cfg(target_arch = "wasm32")]
fn schedule_revoke_object_url(url: String) {
    wasm_bindgen_futures::spawn_local(async move {
        lotus_search::reqwest_client::sleep_wall_clock(std::time::Duration::from_secs(60)).await;
        let _ = Url::revoke_object_url(&url);
    });
}

#[cfg(target_arch = "wasm32")]
fn target_download_filename(filename: &str, extension: &str) -> String {
    let name = sanitize_filename(filename);
    if extension.is_empty() || name.ends_with(extension) {
        name
    } else {
        format!("{name}{extension}")
    }
}

/// Download bytes that arrived in pieces, as `{filename}{extension}` with `mime`.
///
/// The pieces are copied into JavaScript-owned memory as they arrive and the Rust
/// buffer for each is dropped before the next is read, so the WebAssembly heap
/// never holds more than one chunk. That is the whole reason this exists rather
/// than [`download_text_as_blob`]: an export of two million rows is around
/// 600 MB of CSV, and decoding it into one `String` first means the tab holds
/// the raw bytes, the decoded string and the `Blob` at the same time.
///
/// Whether the *browser* then keeps those pieces on the heap or spills them to
/// disk is the browser's business, and Chromium spills large `Blob`s -- which is
/// the second half of why this helps. What is guaranteed here is only the half
/// this code controls.
///
/// # Errors
/// Returns a [`DownloadError`] if the download cannot be triggered.
#[cfg(target_arch = "wasm32")]
pub(super) fn download_byte_chunks_as_blob(
    chunks: &[js_sys::Uint8Array],
    filename: &str,
    extension: &str,
    mime: &str,
) -> Result<(), DownloadError> {
    let safe_name = target_download_filename(filename, extension);

    let parts = Array::new();
    for chunk in chunks {
        parts.push(chunk.as_ref());
    }
    let blob = {
        let options = web_sys::BlobPropertyBag::new();
        options.set_type(mime);
        Blob::new_with_buffer_source_sequence_and_options(&parts, &options)
            .or_else(|_| Blob::new_with_buffer_source_sequence(&parts))
    }
    .map_err(|e| DownloadError::Browser(format!("failed to create blob: {e:?}")))?;

    let url = Url::create_object_url_with_blob(&blob)
        .map_err(|e| DownloadError::Browser(format!("failed to create object URL: {e:?}")))?;
    match click_download_anchor(&url, &safe_name, false) {
        Ok(_) => {
            schedule_revoke_object_url(url);
            Ok(())
        }
        Err(e) => {
            let _ = Url::revoke_object_url(&url);
            Err(DownloadError::Browser(format!("download failed: {e}")))
        }
    }
}

/// Download `content` as `{filename}{extension}` with `mime`.
///
/// # Errors
/// Returns a [`DownloadError`] if the download cannot be triggered.
#[cfg(target_arch = "wasm32")]
pub(super) fn download_text_as_blob(
    content: &str,
    filename: &str,
    extension: &str,
    mime: &str,
) -> Result<(), DownloadError> {
    let safe_name = target_download_filename(filename, extension);
    let url = blob_url_from_str(content, mime)?;
    match click_download_anchor(&url, &safe_name, false) {
        Ok(_) => {
            schedule_revoke_object_url(url);
            Ok(())
        }
        Err(e) => {
            let _ = Url::revoke_object_url(&url);
            Err(DownloadError::Browser(format!("download failed: {e}")))
        }
    }
}

/// Triggers a browser download of a URL: a `QLever` export URL, a remote file.
/// Opens the URL in a new tab / triggers an anchor click. Returns `false` if
/// the browser does not support programmatic clicks (extremely rare).
#[cfg(target_arch = "wasm32")]
pub(super) fn download_url(url: &str, filename: &str) -> bool {
    let safe_name = sanitize_filename(filename);
    click_download_anchor(url, &safe_name, true).unwrap_or_else(|_| {
        web_sys::window()
            .and_then(|w| w.open_with_url(url).ok())
            .is_some()
    })
}

#[cfg(target_arch = "wasm32")]
fn click_download_anchor(href: &str, filename: &str, new_tab: bool) -> Result<bool, DownloadError> {
    let window =
        web_sys::window().ok_or_else(|| DownloadError::Browser("no window object".into()))?;
    let document = window
        .document()
        .ok_or_else(|| DownloadError::Browser("no document object".into()))?;
    let anchor: HtmlAnchorElement = document
        .create_element("a")
        .map_err(|e| DownloadError::Browser(format!("failed to create anchor: {e:?}")))?
        .dyn_into::<HtmlAnchorElement>()
        .map_err(|e| DownloadError::Browser(format!("failed to cast anchor: {e:?}")))?;

    anchor.set_href(href);
    anchor.set_download(filename);
    anchor.set_rel("noopener noreferrer");
    if new_tab {
        anchor.set_target("_blank");
    }

    let body = document
        .body()
        .ok_or_else(|| DownloadError::Browser("no document body".into()))?;
    body.append_child(&anchor)
        .map_err(|e| DownloadError::Browser(format!("failed to append anchor: {e:?}")))?;
    anchor.click();
    let _ = body.remove_child(&anchor);

    Ok(true)
}

/// POST a hidden form to download; for payloads too large for GET.
///
/// # Errors
/// Returns a [`DownloadError`] if the form cannot be created or submitted.
#[cfg(target_arch = "wasm32")]
pub(super) async fn submit_download_form(
    endpoint: &str,
    fields: &[(&str, &str)],
) -> Result<(), DownloadError> {
    let window =
        web_sys::window().ok_or_else(|| DownloadError::Browser("no window object".into()))?;
    let document = window
        .document()
        .ok_or_else(|| DownloadError::Browser("no document object".into()))?;

    let form = document
        .create_element("form")
        .map_err(|e| DownloadError::Browser(format!("failed to create form: {e:?}")))?
        .dyn_into::<web_sys::HtmlFormElement>()
        .map_err(|e| DownloadError::Browser(format!("failed to cast form: {e:?}")))?;
    form.set_method("POST");
    form.set_action(endpoint);
    form.set_target("_blank");
    let _ = form.set_attribute("accept-charset", "UTF-8");
    let _ = form.set_attribute("enctype", "application/x-www-form-urlencoded");

    for (name, value) in fields {
        let input = document
            .create_element("input")
            .map_err(|e| DownloadError::Browser(format!("failed to create input {name}: {e:?}")))?
            .dyn_into::<web_sys::HtmlInputElement>()
            .map_err(|e| DownloadError::Browser(format!("failed to cast input {name}: {e:?}")))?;
        input.set_type("hidden");
        input.set_name(name);
        input.set_value(value);
        form.append_child(&input)
            .map_err(|e| DownloadError::Browser(format!("failed to append input {name}: {e:?}")))?;
    }

    let body = document
        .body()
        .ok_or_else(|| DownloadError::Browser("no document body".into()))?;
    body.append_child(&form)
        .map_err(|e| DownloadError::Browser(format!("failed to append form: {e:?}")))?;
    form.submit()
        .map_err(|e| DownloadError::Browser(format!("failed to submit form: {e:?}")))?;
    let _ = body.remove_child(&form);

    // Awaited only to yield one browser turn so the submit takes effect.
    lotus_search::reqwest_client::yield_to_browser().await;
    Ok(())
}

#[cfg(test)]
#[path = "browser_trigger/tests.rs"]
mod tests;
