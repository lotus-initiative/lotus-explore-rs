// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for structured search/download telemetry and `event_log` formatting.

use super::*;
use crate::services::event_log::{log_debug_evt, log_info_evt, log_timing_evt, log_warn_evt};
use std::sync::{LazyLock, Mutex, Once};
use std::thread::ThreadId;

static INIT: Once = Once::new();
static INSTALLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static RECORDS: LazyLock<Mutex<Vec<(ThreadId, log::Level, String)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

struct SpyLogger;

impl log::Log for SpyLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Debug
    }

    fn log(&self, record: &log::Record<'_>) {
        if let Ok(mut guard) = RECORDS.lock() {
            guard.push((
                std::thread::current().id(),
                record.level(),
                record.args().to_string(),
            ));
        }
    }

    fn flush(&self) {}
}

static SPY: SpyLogger = SpyLogger;

fn install_logger() {
    INIT.call_once(|| {
        if log::set_logger(&SPY).is_ok() {
            log::set_max_level(log::LevelFilter::Debug);
            INSTALLED.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    });
}

#[test]
fn telemetry_and_event_log_emit_structured_fields_across_all_helpers() {
    install_logger();
    let current_tid = std::thread::current().id();
    if let Ok(mut guard) = RECORDS.lock() {
        guard.retain(|(tid, _, _)| *tid != current_tid);
    }

    let elapsed = Duration::from_millis(42);
    log_info_evt("evt", "ph", "st", Some(""));
    log_debug_evt("evt", "ph", "st", Some("k=v"));
    log_warn_evt("evt", "ph", "st", None);
    log_timing_evt("evt", "ph", "st", elapsed, Some(""));

    search_start();
    search_inflight_cancelled();
    search_duplicate_suppressed();
    ignored_stale_result(7);
    ignored_stale_error(8);
    search_error_classified("network", 1, true);
    search_error_classified("validation", 0, false);
    search_retry_scheduled("network", 2, 400);
    search_max_retries_exceeded("network", 3);
    search_success_after_retries(2);
    api_path_not_available("disabled");
    record_api_success(elapsed, 10, 20);
    api_fallback_direct(elapsed, "timeout");
    direct_download_ready(elapsed);
    search_complete(elapsed, 10, 20);
    download_startup_unsupported_format("xlsx");
    download_startup_auto_search_triggered("csv");
    search_startup_auto_search_execute();
    download_dispatch_waiting_loading("csv");
    download_dispatch_waiting_query("csv");
    download_startup_dispatch_query_check("csv", true, true, 128);
    download_dispatch_started("csv");
    download_dispatch_error("csv", "io error");
    results_fetch_started();
    results_fetch_done(elapsed, 10, 20);
    taxon_cache_hit(elapsed, "Gentiana", "Q42");
    taxon_sparql_done(elapsed);

    assert!(
        INSTALLED.load(std::sync::atomic::Ordering::SeqCst),
        "SpyLogger must install in test binary"
    );
    let records: Vec<(log::Level, String)> = RECORDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .filter(|(tid, _, _)| *tid == current_tid)
        .map(|(_, lvl, msg)| (*lvl, msg.clone()))
        .collect();
    assert_eq!(
        records.len(),
        31,
        "expected 4 event_log + 27 telemetry log records"
    );
    assert!(
        records
            .iter()
            .any(|(lvl, msg)| *lvl == log::Level::Info && msg.contains("state=retryable")),
        "retryable classification must log Info with state=retryable"
    );
    assert!(
        records
            .iter()
            .any(|(lvl, msg)| *lvl == log::Level::Info && msg.contains("state=permanent")),
        "permanent classification must log Info with state=permanent"
    );
    assert!(
        records
            .iter()
            .any(|(lvl, msg)| *lvl == log::Level::Warn && msg.contains("max_retries_exceeded")),
        "max_retries_exceeded must log Warn"
    );
    assert!(
        records
            .iter()
            .any(|(_, msg)| { msg.contains("has_SERVICE=true has_SELECT=true query_bytes=128") }),
        "query_check must format boolean and byte fields"
    );
    assert!(
        records
            .iter()
            .any(|(_, msg)| msg.contains("elapsed_ms=42.0")
                && msg.contains("taxon_input=Gentiana")),
        "timing helpers must format elapsed_ms and details"
    );
}
