// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Streaming large exports straight to disk in the browser (`showSaveFilePicker` and OPFS).
//!
//! Uses `js_sys::Reflect` rather than unstable `web-sys` bindings so large exports
//! stream chunk-by-chunk without holding the whole file in the tab's heap.

use std::cell::RefCell;

use super::DownloadError;
use js_sys::Reflect;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;

type Picker = js_sys::Promise;

const EXPORTS_DIR: &str = "lotus-exports";

thread_local! {
    static PENDING_FILE_SINK: RefCell<Option<Picker>> = const { RefCell::new(None) };
    // Held until the next export opens so an earlier download never races `removeEntry`.
    static PENDING_EXPORT_NAME: RefCell<Option<String>> = const { RefCell::new(None) };
}

#[cfg(target_arch = "wasm32")]
async fn discard_previous_export() {
    let previous = PENDING_EXPORT_NAME.with(|slot| slot.borrow_mut().take());
    let Some(previous) = previous else {
        return;
    };
    let Ok(root) = opfs_root().await else {
        return;
    };
    let Ok(exports) = directory_handle(&root, EXPORTS_DIR, false).await else {
        return;
    };
    let _ = remove_entry(&exports, &previous).await;
}

/// Request a save-file handle during the user gesture click handler.
///
/// Returns `false` when `showSaveFilePicker` is unavailable so callers can use the
/// next sink tier (`OpfsSink` or an in-memory `Blob`).
pub fn arm_file_sink(suggested_name: &str) -> bool {
    let Some(promise) = show_save_file_picker(suggested_name) else {
        log::info!("event=download sink=file state=unavailable reason=no_file_system_access");
        return false;
    };
    PENDING_FILE_SINK.with(|slot| {
        if slot.borrow().is_some() {
            log::info!("event=download sink=file state=replaced reason=stale_pending_picker");
        }
        *slot.borrow_mut() = Some(promise);
    });
    true
}

/// Take the armed picker, ensuring it is consumed at most once.
pub fn take_file_sink() -> Option<Picker> {
    PENDING_FILE_SINK.with(|slot| slot.borrow_mut().take())
}

fn show_save_file_picker(suggested_name: &str) -> Option<Picker> {
    let window = web_sys::window()?;
    let picker: js_sys::Function = Reflect::get(&window, &"showSaveFilePicker".into())
        .ok()
        .filter(JsValue::is_function)?
        .unchecked_into();

    let options = js_sys::Object::new();
    Reflect::set(
        &options,
        &"suggestedName".into(),
        &JsValue::from_str(suggested_name),
    )
    .ok()?;

    picker.call1(&window, &options).ok()?.dyn_into().ok()
}

struct WritableHandle {
    writable: JsValue,
    write_fn: js_sys::Function,
    target: &'static str,
    unclosable_msg: &'static str,
}

impl WritableHandle {
    async fn open(
        handle: &JsValue,
        target: &'static str,
        no_create_msg: &'static str,
        unsupported_msg: &'static str,
        unwritable_msg: &'static str,
        unclosable_msg: &'static str,
    ) -> Result<Self, DownloadError> {
        let create = Reflect::get(handle, &"createWritable".into())
            .map_err(|_| DownloadError::Browser(no_create_msg.into()))?;
        let create = create
            .dyn_into::<js_sys::Function>()
            .map_err(|_| DownloadError::Browser(unsupported_msg.into()))?;
        let open_action = format!("opening {target}");
        let pending = create
            .call0(handle)
            .map_err(|error| describe_js_error(&open_action, &error))?
            .dyn_into::<js_sys::Promise>()
            .map_err(|_| DownloadError::Browser(unsupported_msg.into()))?;
        let writable = JsFuture::from(pending)
            .await
            .map_err(|error| describe_js_error(&open_action, &error))?;
        let write_fn = Reflect::get(&writable, &"write".into())
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
            .ok_or_else(|| DownloadError::Browser(unwritable_msg.into()))?;
        Ok(Self {
            writable,
            write_fn,
            target,
            unclosable_msg,
        })
    }

    async fn write(&self, chunk: &[u8]) -> Result<(), DownloadError> {
        let array = js_sys::Uint8Array::from(chunk);
        let action = format!("writing to {}", self.target);
        let written = self
            .write_fn
            .call1(&self.writable, &array)
            .map_err(|error| describe_js_error(&action, &error))?
            .dyn_into::<js_sys::Promise>()
            .map_err(|_| DownloadError::Browser(format!("{action} did not return a Promise")))?;
        JsFuture::from(written)
            .await
            .map_err(|error| describe_js_error(&action, &error))?;
        Ok(())
    }

    async fn close(&self) -> Result<(), DownloadError> {
        let close = Reflect::get(&self.writable, &"close".into())
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
            .ok_or_else(|| DownloadError::Browser(self.unclosable_msg.into()))?;
        let action = format!("closing {}", self.target);
        let closed = close
            .call0(&self.writable)
            .map_err(|error| describe_js_error(&action, &error))?
            .dyn_into::<js_sys::Promise>()
            .map_err(|_| DownloadError::Browser(self.unclosable_msg.into()))?;
        JsFuture::from(closed)
            .await
            .map_err(|error| describe_js_error(&action, &error))?;
        Ok(())
    }

    async fn abort(&self) {
        if let Ok(abort) = Reflect::get(&self.writable, &"abort".into())
            && let Ok(abort_fn) = abort.dyn_into::<js_sys::Function>()
            && let Ok(pending) = abort_fn.call0(&self.writable)
            && let Ok(promise) = pending.dyn_into::<js_sys::Promise>()
        {
            let _ = JsFuture::from(promise).await;
        }
    }
}

/// An open user-selected file handle from `showSaveFilePicker`.
pub struct FileSink {
    stream: WritableHandle,
}

impl FileSink {
    /// Resolve `picker` and open a writable stream.
    ///
    /// # Errors
    /// Returns [`DownloadError::Cancelled`] on `AbortError`, or [`DownloadError::Browser`]
    /// if the handle or stream fails to open.
    pub async fn open(picker: Picker) -> Result<Self, DownloadError> {
        let handle = JsFuture::from(picker)
            .await
            .map_err(|error| describe_js_error("the save dialog", &error))?;
        let stream = WritableHandle::open(
            &handle,
            "the chosen file",
            "the browser exposed no way to write the chosen file",
            "this browser cannot create a writable stream for the chosen file",
            "the open file is not writable",
            "the open file cannot be closed",
        )
        .await?;
        Ok(Self { stream })
    }

    /// Write one byte chunk to the chosen file.
    ///
    /// # Errors
    /// Returns [`DownloadError::Browser`] if writing fails.
    pub async fn write(&self, chunk: &[u8]) -> Result<(), DownloadError> {
        self.stream.write(chunk).await
    }

    /// Flush and close the chosen file.
    ///
    /// # Errors
    /// Returns [`DownloadError::Browser`] if closing fails.
    pub async fn close(self) -> Result<(), DownloadError> {
        self.stream.close().await
    }

    /// Abort the writable stream so partial data is discarded.
    pub async fn abort(self) {
        self.stream.abort().await;
    }
}

/// Normalize a JS exception/rejection into [`DownloadError::Cancelled`] or [`DownloadError::Browser`].
fn describe_js_error(what: &str, error: &JsValue) -> DownloadError {
    let name = Reflect::get(error, &"name".into())
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default();
    if name == "AbortError" {
        return DownloadError::Cancelled;
    }
    let detail = Reflect::get(error, &"message".into())
        .ok()
        .and_then(|message| message.as_string())
        .filter(|message| !message.is_empty())
        .or_else(|| error.as_string().filter(|text| !text.is_empty()))
        .unwrap_or_else(|| name.clone());
    if name.is_empty() {
        DownloadError::Browser(format!("{what} failed: {detail}"))
    } else {
        DownloadError::Browser(format!("{what} failed: {name}: {detail}"))
    }
}

/// Whether this browser exposes the Origin Private File System (`navigator.storage.getDirectory`).
#[must_use]
pub fn opfs_available() -> bool {
    web_sys::window().is_some_and(|window| {
        Reflect::get(&window.navigator().storage(), &"getDirectory".into())
            .is_ok_and(|get_directory| get_directory.is_function())
    })
}

/// A temporary export file written chunk-by-chunk in the Origin Private File System.
pub struct OpfsSink {
    stream: WritableHandle,
    name: String,
}

impl OpfsSink {
    /// Open a temporary file in OPFS and obtain a writable stream.
    ///
    /// # Errors
    /// Returns [`DownloadError::Browser`] if OPFS is unavailable or not writable.
    pub async fn open(filename: &str) -> Result<Self, DownloadError> {
        discard_previous_export().await;

        let root = opfs_root().await?;
        let exports = directory_handle(&root, EXPORTS_DIR, true).await?;
        let _ = remove_entry(&exports, filename).await;
        let handle = file_handle(&exports, filename, true).await?;

        let stream = WritableHandle::open(
            &handle,
            "the temporary export",
            "the export file cannot be opened for writing",
            "this browser has private storage but cannot write to it",
            "the temporary export is not writable",
            "the temporary export cannot be closed",
        )
        .await?;

        Ok(Self {
            stream,
            name: filename.to_string(),
        })
    }

    /// Write one byte chunk to the OPFS temporary file.
    ///
    /// # Errors
    /// Returns [`DownloadError::Browser`] if writing fails.
    pub async fn write(&self, chunk: &[u8]) -> Result<(), DownloadError> {
        self.stream.write(chunk).await
    }

    /// Flush and seal the OPFS entry while retaining its name for [`Self::hand_to_browser`].
    ///
    /// # Errors
    /// Returns [`DownloadError::Browser`] if closing fails.
    pub async fn close(&self) -> Result<(), DownloadError> {
        self.stream.close().await
    }

    /// Abort the stream and remove the temporary OPFS entry after a failed export.
    pub async fn abort(self) {
        self.stream.abort().await;
        if let Ok(root) = opfs_root().await
            && let Ok(exports) = directory_handle(&root, EXPORTS_DIR, false).await
        {
            let _ = remove_entry(&exports, &self.name).await;
        }
    }

    /// Read the OPFS file back as a storage-backed `Blob` and trigger the browser download.
    ///
    /// # Errors
    /// Returns [`DownloadError::Browser`] if the finished file cannot be opened or triggered.
    pub async fn hand_to_browser(&self, filename: &str) -> Result<(), DownloadError> {
        let root = opfs_root().await?;
        let exports = directory_handle(&root, EXPORTS_DIR, false).await?;
        let entry = file_handle(&exports, &self.name, false).await?;

        let get_file = Reflect::get(&entry, &"getFile".into())
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
            .ok_or_else(|| {
                DownloadError::Browser("the finished export cannot be read back".into())
            })?;
        let pending = get_file
            .call0(&entry)
            .map_err(|error| describe_js_error("reading the finished export", &error))?
            .dyn_into::<js_sys::Promise>()
            .map_err(|_| {
                DownloadError::Browser("the finished export did not return a Promise".into())
            })?;
        let file: JsValue = JsFuture::from(pending)
            .await
            .map_err(|error| describe_js_error("reading the finished export", &error))?;

        let blob = file.dyn_into::<web_sys::Blob>().map_err(|_| {
            DownloadError::Browser(
                "this browser returned something from the export file that is not a \
                 Blob, so the download cannot be prepared from it"
                    .into(),
            )
        })?;
        let url = web_sys::Url::create_object_url_with_blob(&blob)
            .map_err(|error| describe_js_error("preparing the download", &error))?;

        let safe_name = super::browser_trigger::sanitize_filename(filename);
        if let Err(err) = super::browser_trigger::trigger_blob_url(url, &safe_name) {
            let _ = remove_entry(&exports, &self.name).await;
            return Err(err);
        }

        PENDING_EXPORT_NAME.with(|slot| *slot.borrow_mut() = Some(self.name.clone()));
        Ok(())
    }
}

async fn opfs_root() -> Result<JsValue, DownloadError> {
    let storage = web_sys::window()
        .map(|window| window.navigator().storage())
        .ok_or_else(|| {
            DownloadError::Browser("this browser exposes no origin private file system".into())
        })?;
    let get_directory: js_sys::Function = Reflect::get(&storage, &"getDirectory".into())
        .ok()
        .filter(JsValue::is_function)
        .ok_or_else(|| {
            DownloadError::Browser(
                "this browser cannot write to the origin private file system".into(),
            )
        })?
        .unchecked_into();
    let root: JsValue = get_directory
        .call0(&storage)
        .map_err(|error| describe_js_error("opening private storage", &error))?;
    JsFuture::from(root.unchecked_into::<js_sys::Promise>())
        .await
        .map_err(|error| describe_js_error("opening private storage", &error))
}

async fn open_entry_handle(
    parent: &JsValue,
    method: &str,
    name: &str,
    create: bool,
    unsupported_msg: &str,
    action: &str,
) -> Result<JsValue, DownloadError> {
    let getter: js_sys::Function = Reflect::get(parent, &method.into())
        .ok()
        .filter(JsValue::is_function)
        .ok_or_else(|| DownloadError::Browser(unsupported_msg.into()))?
        .unchecked_into();
    let options = js_sys::Object::new();
    Reflect::set(&options, &"create".into(), &JsValue::from_bool(create)).map_err(|_| {
        DownloadError::Browser("could not describe the private-storage request".into())
    })?;
    let name_value = JsValue::from_str(name);
    let handle: JsValue = getter
        .call2(parent, &name_value, &options)
        .map_err(|error| describe_js_error(action, &error))?;
    JsFuture::from(handle.unchecked_into::<js_sys::Promise>())
        .await
        .map_err(|error| describe_js_error(action, &error))
}

async fn directory_handle(
    parent: &JsValue,
    name: &str,
    create: bool,
) -> Result<JsValue, DownloadError> {
    open_entry_handle(
        parent,
        "getDirectoryHandle",
        name,
        create,
        "private storage does not support directories",
        "opening the exports directory",
    )
    .await
}

async fn file_handle(parent: &JsValue, name: &str, create: bool) -> Result<JsValue, DownloadError> {
    open_entry_handle(
        parent,
        "getFileHandle",
        name,
        create,
        "private storage does not support files",
        "opening the export file",
    )
    .await
}

async fn remove_entry(parent: &JsValue, name: &str) -> Result<(), DownloadError> {
    let Some(remove) = Reflect::get(parent, &"removeEntry".into())
        .ok()
        .filter(JsValue::is_function)
    else {
        return Ok(());
    };
    let remove: js_sys::Function = remove.unchecked_into();
    let options = js_sys::Object::new();
    let name_value = JsValue::from_str(name);
    let removed: JsValue = remove
        .call2(parent, &name_value, &options)
        .map_err(|error| describe_js_error("removing the temporary export", &error))?;
    let _ = JsFuture::from(removed.unchecked_into::<js_sys::Promise>()).await;
    Ok(())
}
