// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Browser macrotask yielding, visibility resume bus, and deadline timers.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use futures::future::{Either, pending, select};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;

use super::pacing::{
    DeadlineClock, RESUME_GRACE_MS, duration_to_millis, is_document_hidden, is_missing_js,
};
use super::primitives::{ChannelMacrotask, JsTimer};
use crate::transport::now_ms as current_epoch_ms;

type WaiterList = Rc<RefCell<Vec<mpsc::UnboundedSender<()>>>>;

struct VisibilityBus {
    waiters: WaiterList,
    listener: Option<Closure<dyn FnMut(JsValue)>>,
}

impl VisibilityBus {
    fn init() -> Self {
        let waiters = Rc::new(RefCell::new(Vec::new()));
        let listener = attach_visibility_handler(Rc::clone(&waiters));
        Self { waiters, listener }
    }

    fn subscribe(&self) -> Option<mpsc::UnboundedReceiver<()>> {
        self.listener.as_ref()?;
        let (tx, rx) = mpsc::unbounded();
        let mut guard = self.waiters.try_borrow_mut().ok()?;
        guard.retain(|sender| !sender.is_closed());
        guard.push(tx);
        Some(rx)
    }
}

fn attach_visibility_handler(waiters: WaiterList) -> Option<Closure<dyn FnMut(JsValue)>> {
    let global = js_sys::global();
    let document = js_sys::Reflect::get(&global, &JsValue::from_str("document")).ok()?;
    if is_missing_js(&document) {
        return None;
    }
    let add_listener = js_sys::Reflect::get(&document, &JsValue::from_str("addEventListener"))
        .ok()?
        .dyn_into::<js_sys::Function>()
        .ok()?;

    let callback = Closure::wrap(Box::new(move |_event: JsValue| {
        if !is_document_hidden()
            && let Ok(mut list) = waiters.try_borrow_mut()
        {
            list.retain(|sender| sender.unbounded_send(()).is_ok());
        }
    }) as Box<dyn FnMut(JsValue)>);

    add_listener
        .call2(
            &document,
            &JsValue::from_str("visibilitychange"),
            callback.as_ref(),
        )
        .ok()?;
    Some(callback)
}

thread_local! {
    static VISIBILITY_BUS: VisibilityBus = VisibilityBus::init();
}

/// Yields one browser macrotask via `MessageChannel`, avoiding `setTimeout(0)` background clamping.
pub async fn yield_to_browser() {
    if let Some(task) = ChannelMacrotask::start() {
        task.await;
    } else {
        let _ = JsFuture::from(js_sys::Promise::resolve(&JsValue::UNDEFINED)).await;
    }
}

async fn wait_for_deadline(duration: Duration, grace_ms: u32) {
    let mut clock = DeadlineClock::new(current_epoch_ms(), duration, grace_ms);
    let mut remaining_ms = duration_to_millis(duration);
    let mut resume_rx = VISIBILITY_BUS.with(VisibilityBus::subscribe);

    loop {
        if remaining_ms == 0 {
            return;
        }
        let Some(timer) = JsTimer::start(remaining_ms) else {
            pending::<()>().await;
            return;
        };
        if let Some(rx) = resume_rx.as_mut() {
            futures::pin_mut!(timer);
            let next_resume = rx.next();
            futures::pin_mut!(next_resume);
            match select(timer, next_resume).await {
                Either::Left(((), _)) => return,
                Either::Right((Some(()), _)) => {
                    remaining_ms = clock.remaining_after_resume(current_epoch_ms());
                }
                Either::Right((None, active_timer)) => {
                    active_timer.await;
                    return;
                }
            }
        } else {
            timer.await;
            return;
        }
    }
}

/// Waits for `duration` while re-evaluating wall-clock progress and granting a brief grace window
/// on foreground resume.
pub async fn wait_deadline(duration: Duration) {
    wait_for_deadline(duration, RESUME_GRACE_MS).await;
}

/// Sleeps for `duration` of wall-clock time without adding a foreground resume grace window.
pub async fn sleep_wall_clock(duration: Duration) {
    wait_for_deadline(duration, 0).await;
}
