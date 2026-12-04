// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for server log level parsing.

use super::{StderrLogger, format_record, parse_log_level};
use log::{Level, LevelFilter, Log as _};

#[test]
fn parses_plain_directives_case_insensitively() {
    assert_eq!(parse_log_level(None), LevelFilter::Info);
    assert_eq!(parse_log_level(Some("")), LevelFilter::Info);
    assert_eq!(parse_log_level(Some("garbage")), LevelFilter::Info);
    assert_eq!(parse_log_level(Some("off")), LevelFilter::Off);
    assert_eq!(parse_log_level(Some("ERROR")), LevelFilter::Error);
    assert_eq!(parse_log_level(Some("warn")), LevelFilter::Warn);
    assert_eq!(parse_log_level(Some("info")), LevelFilter::Info);
    assert_eq!(parse_log_level(Some("Debug")), LevelFilter::Debug);
    assert_eq!(parse_log_level(Some("trace")), LevelFilter::Trace);
}

#[test]
fn parses_target_scoped_comma_directives() {
    assert_eq!(
        parse_log_level(Some("lotus_server=debug,tower_http=warn")),
        LevelFilter::Debug
    );
    assert_eq!(
        parse_log_level(Some("warn,my_crate=off")),
        LevelFilter::Warn
    );
    assert_eq!(parse_log_level(Some("warn,info")), LevelFilter::Info);
}

#[test]
fn format_record_writes_only_when_enabled() {
    let record = log::Record::builder()
        .level(Level::Warn)
        .target("my_target")
        .args(format_args!("hello"))
        .build();

    let mut written = Vec::new();
    format_record(&mut written, true, &record);
    assert_eq!(written, b"[WARN my_target] hello\n");

    let mut suppressed = Vec::new();
    format_record(&mut suppressed, false, &record);
    assert_eq!(suppressed, [] as [u8; 0]);
}

#[test]
fn stderr_logger_enabled_follows_max_level() {
    log::set_max_level(LevelFilter::Warn);
    let logger = StderrLogger;
    assert!(logger.enabled(&log::Metadata::builder().level(Level::Error).build()));
    assert!(logger.enabled(&log::Metadata::builder().level(Level::Warn).build()));
    assert!(!logger.enabled(&log::Metadata::builder().level(Level::Info).build()));
}

#[test]
fn init_installs_logger_and_sets_max_level() {
    super::init();
    assert!(log::set_logger(&StderrLogger).is_err());
    if std::env::var("RUST_LOG").ok().as_deref() != Some("off") {
        assert_ne!(log::max_level(), LevelFilter::Off);
    }
}
