// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `config`, in their own file.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use super::*;

#[test]
fn cli_port_flag_overrides_default() {
    let cli = Cli::try_parse_from(["lotus-server", "--port", "1234"]).unwrap();
    assert_eq!(
        cli.get("PORT"),
        Some("1234"),
        "PORT flag must override default"
    );
}

#[test]
fn cli_port_default_when_no_flag() {
    let cli = Cli::try_parse_from(["lotus-server"]).unwrap();
    assert_eq!(cli.get("PORT"), Some("8787"), "PORT must default to 8787");
}

#[test]
fn cli_host_flag_overrides_default() {
    let cli = Cli::try_parse_from(["lotus-server", "--host", "0.0.0.0"]).unwrap();
    assert_eq!(
        cli.get("HOST"),
        Some("0.0.0.0"),
        "HOST flag must override default"
    );
}

/// One shape, three rejections: non-numeric, negative, and past `u16::MAX`.
/// Each must name `PORT` in the message, so that is what the table asserts.
#[test]
fn from_provider_rejects_a_port_it_cannot_parse() {
    for bad in ["not-a-port", "-1", "70000"] {
        let result = AppConfig::from_provider(|name| (name == "PORT").then(|| bad.to_string()));
        let err = result.expect_err("an unparsable port should error");
        assert!(
            err.to_string().contains("PORT"),
            "{bad:?} should be named in the error: {err}"
        );
    }
}

#[test]
fn flag_port_through_full_flow() {
    let cli = Cli::try_parse_from(["lotus-server", "--port", "1234"]).unwrap();
    let cfg = AppConfig::from_lookup(|name| cli.get(name)).expect("flag port 1234 should parse");
    assert_eq!(cfg.port, 1234, "parsed port must match --port flag");
}

#[test]
fn default_port_through_full_flow() {
    let cli = Cli::try_parse_from(["lotus-server"]).unwrap();
    let cfg = AppConfig::from_lookup(|name| cli.get(name)).expect("default port should parse");
    assert_eq!(cfg.port, 8787, "parsed default port must be 8787");
}

#[test]
fn cli_flags_populate_every_config_field() {
    let cli = Cli::try_parse_from([
        "lotus-server",
        "--default-limit",
        "123",
        "--request-timeout-ms",
        "12000",
        "--max-concurrency",
        "64",
        "--upstream-concurrency",
        "8",
        "--max-body-bytes",
        "65536",
        "--app-env",
        "production",
        "--cors-allowed-origins",
        "https://lotus.example",
        "--public-dir",
        "/tmp/lotus-public",
    ])
    .unwrap();
    let cfg = AppConfig::from_lookup(|name| cli.get(name)).expect("all CLI flags must parse");
    assert_eq!(
        cfg.default_limit, 123,
        "DEFAULT_LIMIT flag must take effect"
    );
    assert_eq!(
        cfg.request_timeout,
        Duration::from_secs(12),
        "REQUEST_TIMEOUT_MS flag must take effect"
    );
    assert_eq!(
        cfg.max_concurrency, 64,
        "MAX_CONCURRENCY flag must take effect"
    );
    assert_eq!(
        cfg.upstream_concurrency, 8,
        "UPSTREAM_CONCURRENCY flag must take effect"
    );
    assert_eq!(
        cfg.max_body_bytes, 65_536,
        "MAX_BODY_BYTES flag must take effect"
    );
    assert_eq!(
        cfg.cors_allowed_origins.as_ref().map(Vec::len),
        Some(1),
        "CORS_ALLOWED_ORIGINS flag must populate allowlist for production"
    );
    assert_eq!(
        cfg.public_dir.as_deref(),
        Some(std::path::Path::new("/tmp/lotus-public")),
        "PUBLIC_DIR flag must populate public_dir"
    );
}

#[test]
fn from_lookup_clamps_max_body_bytes_to_four_kib_floor() {
    let cfg = AppConfig::from_lookup(|name| match name {
        "MAX_BODY_BYTES" => Some("100"),
        _ => None,
    })
    .expect("small MAX_BODY_BYTES must clamp rather than error");
    assert_eq!(
        cfg.max_body_bytes,
        4 * 1024,
        "MAX_BODY_BYTES below 4 KiB must clamp up to 4096 bytes"
    );
}

#[test]
fn cli_app_env_production_without_cors_is_rejected() {
    let cli = Cli::try_parse_from(["lotus-server", "--app-env", "production"]).unwrap();
    let err = AppConfig::from_lookup(|name| cli.get(name))
        .expect_err("production APP_ENV via CLI without CORS allowlist must error");
    assert_eq!(
        err,
        ConfigError::MissingProductionCors,
        "CLI --app-env production must trigger MissingProductionCors"
    );
}

#[test]
fn blank_host_falls_back_to_loopback() {
    let cfg = AppConfig::from_lookup(|name| (name == "HOST").then_some("   "))
        .expect("blank HOST must fall back to loopback");
    assert_eq!(
        cfg.host, "127.0.0.1",
        "whitespace-only HOST must fall back to 127.0.0.1"
    );
}

#[tokio::test]
async fn build_cors_layer_enforces_open_and_allowlisted_origins() {
    use axum::{Router, body::Body, http::Request, routing::get};
    use tower::ServiceExt as _;

    let open_cfg = AppConfig::from_lookup(|_| None::<&str>).expect("default config");
    let open_app = Router::new()
        .route("/", get(|| async { "ok" }))
        .layer(build_cors_layer(&open_cfg));
    let open_resp = open_app
        .oneshot(
            Request::builder()
                .uri("/")
                .header("Origin", "https://any.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        open_resp
            .headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some("*"),
        "unrestricted CORS layer must emit wildcard Allow-Origin"
    );

    let strict_cfg = AppConfig::from_lookup(|name| match name {
        "APP_ENV" => Some("production"),
        "CORS_ALLOWED_ORIGINS" => Some("https://lotus.example"),
        _ => None,
    })
    .expect("strict config");
    let strict_app = Router::new()
        .route("/", get(|| async { "ok" }))
        .layer(build_cors_layer(&strict_cfg));
    let allowed = strict_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header("Origin", "https://lotus.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        allowed
            .headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some("https://lotus.example"),
        "allowlisted origin must receive matching Allow-Origin header"
    );
    let denied = strict_app
        .oneshot(
            Request::builder()
                .uri("/")
                .header("Origin", "https://other.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(
        denied
            .headers()
            .get("access-control-allow-origin")
            .is_none(),
        "non-allowlisted origin must not receive Allow-Origin header"
    );
}

#[test]
fn blank_public_dir_normalizes_to_none_and_non_utf8_errors() {
    for raw in ["", "   "] {
        let cfg = AppConfig::from_lookup(|name| (name == "PUBLIC_DIR").then_some(raw))
            .expect("blank PUBLIC_DIR parses");
        assert_eq!(cfg.public_dir, None, "raw={raw:?}");
        assert_eq!(
            validate_public_dir_os(Some(std::ffi::OsStr::new(raw))),
            Ok(None)
        );
    }
    assert_eq!(
        validate_public_dir_os(Some(std::ffi::OsStr::new(" /srv/public "))),
        Ok(Some("/srv/public"))
    );
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let bad_os = std::ffi::OsStr::from_bytes(b"/tmp/\xffbad");
        assert_eq!(
            validate_public_dir_os(Some(bad_os)),
            Err(ConfigError::InvalidPublicDir)
        );
    }
}
