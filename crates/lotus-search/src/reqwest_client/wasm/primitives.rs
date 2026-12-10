// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Low-level browser timer and `MessageChannel` future primitives.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures::channel::oneshot;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};

use super::pacing::is_missing_js;

const MAX_JS_TIMER_MS: u32 = 0x7FFF_FFFF;

fn close_channel_port(port: &JsValue) {
    if let Ok(prop) = js_sys::Reflect::get(port, &JsValue::from_str("close"))
        && let Some(func) = prop.dyn_ref::<js_sys::Function>()
    {
        let _ = func.call0(port);
    }
}

fn cancel_js_timeout(handle: &JsValue) {
    let global = js_sys::global();
    if let Ok(prop) = js_sys::Reflect::get(&global, &JsValue::from_str("clearTimeout"))
        && let Some(func) = prop.dyn_ref::<js_sys::Function>()
    {
        let _ = func.call1(&global, handle);
    }
}

fn poll_oneshot_flag(rx: &mut oneshot::Receiver<()>, cx: &mut Context<'_>) -> Poll<()> {
    match Pin::new(rx).poll(cx) {
        Poll::Ready(_) => Poll::Ready(()),
        Poll::Pending => Poll::Pending,
    }
}

pub(super) struct ChannelMacrotask {
    sender_port: JsValue,
    receiver_port: JsValue,
    done_rx: oneshot::Receiver<()>,
    _handler: Closure<dyn FnMut(JsValue)>,
}

impl ChannelMacrotask {
    pub(super) fn start() -> Option<Self> {
        let global = js_sys::global();
        let ctor = js_sys::Reflect::get(&global, &JsValue::from_str("MessageChannel"))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        let channel = js_sys::Reflect::construct(&ctor, &js_sys::Array::new()).ok()?;
        let sender_port = js_sys::Reflect::get(&channel, &JsValue::from_str("port1")).ok()?;
        let receiver_port = js_sys::Reflect::get(&channel, &JsValue::from_str("port2")).ok()?;
        if is_missing_js(&sender_port) || is_missing_js(&receiver_port) {
            return None;
        }

        let post_fn = js_sys::Reflect::get(&sender_port, &JsValue::from_str("postMessage"))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;

        let (tx, done_rx) = oneshot::channel();
        let mut slot = Some(tx);
        let handler = Closure::wrap(Box::new(move |_event: JsValue| {
            if let Some(sender) = slot.take() {
                let _ = sender.send(());
            }
        }) as Box<dyn FnMut(JsValue)>);

        if !matches!(
            js_sys::Reflect::set(
                &receiver_port,
                &JsValue::from_str("onmessage"),
                handler.as_ref()
            ),
            Ok(true)
        ) {
            close_channel_port(&sender_port);
            close_channel_port(&receiver_port);
            return None;
        }

        let task = Self {
            sender_port,
            receiver_port,
            done_rx,
            _handler: handler,
        };
        post_fn.call1(&task.sender_port, &JsValue::UNDEFINED).ok()?;
        Some(task)
    }
}

impl Drop for ChannelMacrotask {
    fn drop(&mut self) {
        let _ = js_sys::Reflect::set(
            &self.receiver_port,
            &JsValue::from_str("onmessage"),
            &JsValue::NULL,
        );
        close_channel_port(&self.sender_port);
        close_channel_port(&self.receiver_port);
    }
}

impl Future for ChannelMacrotask {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        poll_oneshot_flag(&mut self.done_rx, cx)
    }
}

pub(super) struct JsTimer {
    handle: Option<JsValue>,
    done_rx: oneshot::Receiver<()>,
    _callback: Closure<dyn FnMut()>,
}

impl JsTimer {
    pub(super) fn start(delay_ms: u32) -> Option<Self> {
        let bounded_ms = delay_ms.min(MAX_JS_TIMER_MS);
        let global = js_sys::global();
        let set_timeout = js_sys::Reflect::get(&global, &JsValue::from_str("setTimeout"))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;

        let (tx, done_rx) = oneshot::channel();
        let callback = Closure::once(move || {
            let _ = tx.send(());
        });
        let handle = set_timeout
            .call2(
                &global,
                callback.as_ref(),
                &JsValue::from_f64(f64::from(bounded_ms)),
            )
            .ok()?;
        Some(Self {
            handle: Some(handle),
            done_rx,
            _callback: callback,
        })
    }
}

impl Drop for JsTimer {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            cancel_js_timeout(&handle);
        }
    }
}

impl Future for JsTimer {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let state = poll_oneshot_flag(&mut self.done_rx, cx);
        if state.is_ready() {
            self.handle = None;
        }
        state
    }
}
