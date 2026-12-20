// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

#![allow(clippy::expect_used)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::indexing_slicing)]
#![allow(clippy::panic)]

use std::{
    collections::HashMap,
    fs,
    time::{Duration, Instant},
};

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;
use utoipa::OpenApi;

use crate::{
    ApiDoc, build_router,
    config::AppConfig,
    dto::{ExportUrlResponse, SearchRequest},
    export_urls,
    query_logic::{
        apply_request, build_execution_query, build_execution_query_with, resolve_search_inputs,
        resolve_search_inputs_with, resolve_taxon_qid_cached, resolve_taxon_with,
    },
    state::{
        AppState, CachedExportResponse, prune_cache, search_inflight_cell, search_inflight_guard,
        search_inflight_remove, taxon_cache_get, taxon_cache_put,
    },
};
use lotus_query::{self, ExportFormat};

fn map_provider(values: &[(&str, &str)]) -> HashMap<String, String> {
    values
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn test_config() -> AppConfig {
    AppConfig::from_provider(|_| None).expect("test config")
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body bytes");
    serde_json::from_slice(&bytes).expect("json body")
}

fn content_type_header(response: &axum::response::Response) -> String {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

#[test]
fn supports_u16_formula_ranges() {
    let req = SearchRequest {
        taxon: Some("*".to_string()),
        reference: None,
        taxon_accepted_synonyms: None,
        taxon_basionyms: None,
        taxon_protonyms: None,
        taxon_replacements: None,
        smiles: None,
        smiles_search_type: None,
        similarity_threshold: None,
        mass_min: None,
        mass_max: None,
        year_min: None,
        year_max: None,
        formula_exact: None,
        c_min: Some(1),
        c_max: Some(300),
        h_min: None,
        h_max: None,
        n_min: None,
        n_max: None,
        o_min: None,
        o_max: None,
        p_min: None,
        p_max: None,
        s_min: None,
        s_max: None,
        f_state: None,
        cl_state: None,
        br_state: None,
        i_state: None,
        limit: None,
        include_counts: None,
    };

    let c = apply_request(&req).expect("valid criteria");
    assert_eq!(c.c_max, 300);
}

#[test]
fn config_uses_safe_defaults() {
    let env = HashMap::<String, String>::new();
    let cfg = AppConfig::from_provider(|name| env.get(name).cloned()).expect("valid config");
    assert_eq!(cfg.host, "127.0.0.1");
    assert_eq!(cfg.port, 8787);
    assert_eq!(cfg.default_limit, 500);
    assert_eq!(cfg.request_timeout, Duration::from_secs(45));
    assert_eq!(cfg.max_concurrency, 256);
    assert_eq!(cfg.upstream_concurrency, 4);
    assert_eq!(cfg.max_body_bytes, 1_048_576);
    assert!(cfg.cors_allowed_origins.is_none());
}

#[test]
fn the_upstream_concurrency_default_is_small_on_purpose() {
    // The load-bearing assertion about politeness. `max_concurrency` is 256 and
    // fine, since it bounds what this server accepts; what matters is how many
    // queries of ours hit a shared public endpoint at once, two orders of
    // magnitude smaller. Raising this to match is what this test must catch.
    let env = HashMap::<String, String>::new();
    let cfg = AppConfig::from_provider(|name| env.get(name).cloned()).expect("valid config");
    assert_eq!(cfg.upstream_concurrency, 4);
    assert!(
        cfg.upstream_concurrency * 10 < cfg.max_concurrency,
        "the upstream budget must be far below the local one: {} vs {}",
        cfg.upstream_concurrency,
        cfg.max_concurrency
    );
    // A quarter of the request timeout, capped: long enough to queue a burst,
    // short enough that a caller is not left holding a connection.
    assert_eq!(cfg.upstream_queue_wait, Duration::from_millis(5_000));
}

#[test]
fn the_upstream_concurrency_is_clamped_to_something_sane() {
    let env = map_provider(&[("UPSTREAM_CONCURRENCY", "100000")]);
    let cfg = AppConfig::from_provider(|name| env.get(name).cloned()).expect("valid config");
    assert_eq!(cfg.upstream_concurrency, 64);

    let env = map_provider(&[("UPSTREAM_CONCURRENCY", "0")]);
    let cfg = AppConfig::from_provider(|name| env.get(name).cloned()).expect("valid config");
    assert_eq!(
        cfg.upstream_concurrency, 1,
        "zero would refuse every search rather than queue one"
    );
}

#[test]
fn config_reads_performance_tunables() {
    let env = map_provider(&[
        ("REQUEST_TIMEOUT_MS", "120000"),
        ("MAX_CONCURRENCY", "512"),
        ("UPSTREAM_CONCURRENCY", "8"),
        ("MAX_BODY_BYTES", "2097152"),
    ]);
    let cfg = AppConfig::from_provider(|name| env.get(name).cloned()).expect("valid config");
    assert_eq!(cfg.request_timeout, Duration::from_mins(2));
    assert_eq!(cfg.max_concurrency, 512);
    assert_eq!(cfg.upstream_concurrency, 8);
    assert_eq!(cfg.max_body_bytes, 2_097_152);
}

#[test]
fn config_rejects_invalid_port() {
    let env = map_provider(&[("PORT", "abc")]);
    let err = AppConfig::from_provider(|name| env.get(name).cloned())
        .expect_err("invalid PORT should fail");
    assert!(err.to_string().contains("PORT"));
}

#[test]
fn production_requires_explicit_cors_allowlist() {
    let env = map_provider(&[("APP_ENV", "production")]);
    let err = AppConfig::from_provider(|name| env.get(name).cloned())
        .expect_err("production without CORS origins should fail");
    assert!(err.to_string().contains("CORS_ALLOWED_ORIGINS"));
}

#[test]
fn parses_comma_separated_cors_origins() {
    let env = map_provider(&[(
        "CORS_ALLOWED_ORIGINS",
        "https://api.example.org, http://localhost:5173",
    )]);
    let cfg = AppConfig::from_provider(|name| env.get(name).cloned()).expect("valid config");
    assert_eq!(cfg.cors_allowed_origins.as_ref().map(Vec::len), Some(2));
}

/// A molfile's newlines survive normalisation.
///
/// Asserted against `lotus_model::normalize_structure` itself, the one
/// implementation both front ends use; a molfile trimmed to one line is a molfile
/// the structure service cannot read.
#[test]
fn normalized_structure_preserves_multiline_molfile() {
    let molfile = "\n  Mrv\n\n  0  0  0  0  0  0            999 V3000\nM  END\n";
    let normalized = lotus_model::normalize_structure(molfile);
    assert!(normalized.starts_with('\n'));
    assert!(normalized.contains("V3000"));
}

#[test]
fn rdf_export_url_uses_construct_query_with_normalized_formula_binding() {
    let select = lotus_query::compounds_by_taxon_query("Q2382443");
    let url = export_urls::qlever_export_url(&select, ExportFormat::Rdf);

    assert!(url.contains("action=turtle_export"));

    let query_param = url
        .split("query=")
        .nth(1)
        .and_then(|tail| tail.split('&').next())
        .expect("query param");
    let decoded = lotus_model::percent_decode(query_param)
        .expect("decode query")
        .into_owned();

    assert!(decoded.contains("?c wdt:P274 ?compound_formula_norm ."));
    assert!(decoded.contains("AS ?compound_formula_norm"));
    assert!(decoded.contains("STR(?compound_formula)"));
}

#[test]
fn prune_cache_removes_oldest_when_over_capacity() {
    let mut cache = HashMap::from([
        (
            "a".to_string(),
            CachedExportResponse {
                inserted_at: Instant::now().checked_sub(Duration::from_secs(30)).unwrap(),
                value: ExportUrlResponse {
                    query: "a".into(),
                    csv_url: "a".into(),
                    json_url: "a".into(),
                    rdf_url: "a".into(),
                    csv_gz_url: "a".into(),
                    json_gz_url: "a".into(),
                    rdf_gz_url: "a".into(),
                },
            },
        ),
        (
            "b".to_string(),
            CachedExportResponse {
                inserted_at: Instant::now(),
                value: ExportUrlResponse {
                    query: "b".into(),
                    csv_url: "b".into(),
                    json_url: "b".into(),
                    rdf_url: "b".into(),
                    csv_gz_url: "b".into(),
                    json_gz_url: "b".into(),
                    rdf_gz_url: "b".into(),
                },
            },
        ),
    ]);

    prune_cache(&mut cache, Duration::from_mins(1), 1, |entry| {
        entry.inserted_at
    });
    assert!(cache.contains_key("b"));
    assert!(!cache.contains_key("a"));
}

#[tokio::test]
async fn a_search_is_shed_with_a_retry_after_when_every_upstream_slot_is_busy() {
    // The politeness gate, tested at the only level that matters: what a caller
    // is told. With no QLever permit available the answer has to be 503 with a
    // `Retry-After`, and the query must never be sent. Anything else -- a hang, a
    // 500, an unbounded queue -- either occupies the shared endpoint or teaches
    // the caller to come straight back.
    let config = AppConfig::from_provider(|name| match name {
        "UPSTREAM_CONCURRENCY" => Some("1".to_string()),
        // A long request timeout and a short queue wait, so the test does not
        // have to wait out the default five seconds to see the shed.
        "REQUEST_TIMEOUT_MS" => Some("4000".to_string()),
        _ => None,
    })
    .expect("valid config");
    assert_eq!(config.upstream_queue_wait, Duration::from_millis(1_000));

    let state = AppState::new(&config);

    // Resolve the taxon from the cache, not from QLever.
    //
    // `resolve_taxon_qid_cached` runs before the permit gate, so with an empty
    // cache this test asked the public endpoint to look up "Gentiana lutea" and
    // then asserted on the gate. When that lookup failed the answer was a 502
    // from the resolution rather than the 503 under test, which is why this
    // failed roughly one run in five and passed on a good network.
    taxon_cache_put(
        &state,
        "gentiana lutea".into(),
        (Some("Q2598745".into()), Some("Gentiana lutea".into())),
    );

    // Take the only permit and never give it back.
    let semaphore = state.upstream_permits.clone();
    let held = semaphore
        .clone()
        .acquire_owned()
        .await
        .expect("the single permit");

    let app = build_router(config.max_body_bytes, &config, state);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/search")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"taxon":"Gentiana lutea","smiles":null,"reference":null}"#,
                ))
                .expect("request"),
        )
        .await
        .expect("search response");

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("5"),
        "a shed search must say when to come back, or the caller retries at once"
    );
    assert_eq!(
        semaphore.available_permits(),
        0,
        "the search must not have taken a permit: the gate sheds rather than \
         queueing past its wait"
    );
    drop(held);
}

#[tokio::test]
async fn input_lookup_routes_shed_with_retry_after_when_upstream_slots_are_busy() {
    let config = AppConfig::from_provider(|name| match name {
        "UPSTREAM_CONCURRENCY" => Some("1".to_string()),
        "REQUEST_TIMEOUT_MS" => Some("4000".to_string()),
        _ => None,
    })
    .expect("valid config");
    let mut state = AppState::new(&config);
    state.upstream_queue_wait = Duration::from_millis(5);
    let metrics = state.metrics.clone();
    let semaphore = state.upstream_permits.clone();
    let held = semaphore.acquire_owned().await.expect("the single permit");
    let app = build_router(config.max_body_bytes, &config, state);

    let bodies = [
        r#"{"smiles":"Q23118","smiles_search_type":"similarity"}"#,
        r#"{"smiles":"Berberine","smiles_search_type":"substructure"}"#,
        r#"{"smiles":"DBOVHQOUSDWAPQ-WTONXPSSSA-N","smiles_search_type":"similarity"}"#,
        r#"{"smiles":"c1ccccc1","smiles_search_type":"exact"}"#,
        r#"{"reference":"10.7554/eLife.70780"}"#,
    ];

    for (expected_shed, body) in (1_u64..).zip(bodies) {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/export-url")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body))
                    .expect("request"),
            )
            .await
            .expect("export-url response");

        assert_eq!(
            response.status(),
            StatusCode::SERVICE_UNAVAILABLE,
            "input lookup for {body} must shed before hitting upstream"
        );
        assert_eq!(
            response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()),
            Some("5"),
            "shed response for {body} must carry Retry-After"
        );
        assert_eq!(
            metrics
                .upstream_shed
                .load(std::sync::atomic::Ordering::Relaxed),
            expected_shed,
            "upstream_shed metric must increment for {body}"
        );
    }

    let raw_sim = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/export-url")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"smiles":"c1ccccc1","smiles_search_type":"similarity"}"#,
                ))
                .expect("request"),
        )
        .await
        .expect("raw SMILES similarity export-url response");
    assert_eq!(
        raw_sim.status(),
        StatusCode::OK,
        "raw SMILES similarity needs no upstream lookup and must not shed"
    );

    let exact_qid = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/export-url")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"smiles":"Q23118","reference":"Q108766178"}"#,
                ))
                .expect("request"),
        )
        .await
        .expect("exact QID export-url response");
    assert_eq!(
        exact_qid.status(),
        StatusCode::OK,
        "exact compound QID + reference QID needs no upstream lookup and must not shed"
    );

    drop(held);
}

#[tokio::test]
async fn health_route_returns_ok() {
    let config = test_config();
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("health response");

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn metrics_route_returns_runtime_counters() {
    let config = test_config();
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("metrics response");

    assert_eq!(response.status(), StatusCode::OK);
    assert!(content_type_header(&response).starts_with("text/plain"));

    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("metrics body bytes");
    let body = String::from_utf8(body.to_vec()).expect("utf8 metrics body");
    assert!(body.contains("lotus_api_uptime_seconds"));
    assert!(body.contains("lotus_api_search_cache_hits"));
}

#[tokio::test]
async fn secure_headers_are_applied() {
    let config = test_config();
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("health response");

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|value| value.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        response
            .headers()
            .get(header::REFERRER_POLICY)
            .and_then(|value| value.to_str().ok()),
        Some("no-referrer")
    );
}

#[tokio::test]
async fn unknown_route_returns_not_found() {
    let config = test_config();
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/v1/does-not-exist")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("not found response");

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

async fn assert_static_response(
    app: axum::Router,
    uri: &str,
    expected_status: StatusCode,
    expected_body: Option<&str>,
) {
    let response = app
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("static response");
    assert_eq!(response.status(), expected_status, "route: {uri}");
    if let Some(body) = expected_body {
        assert_eq!(
            to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("response body"),
            body
        );
    }
}

#[tokio::test]
async fn client_routes_return_200_and_unknown_pages_return_404() {
    let public_dir = tempfile::tempdir().expect("public directory");
    fs::write(public_dir.path().join("index.html"), "index").expect("index file");
    fs::write(public_dir.path().join("404.html"), "not found").expect("404 file");
    for route in ["search", "network", "curation", "draw"] {
        let route_dir = public_dir.path().join(route);
        fs::create_dir_all(&route_dir).expect("route directory");
        fs::write(route_dir.join("index.html"), "index").expect("route index file");
    }
    let mut config = test_config();
    config.public_dir = Some(public_dir.path().to_path_buf());
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

    for uri in [
        "/search?lang=fr",
        "/network?taxon=Q158572&execute=true",
        "/curation?lang=fr",
        "/draw?dark_mode=true",
    ] {
        assert_static_response(app.clone(), uri, StatusCode::OK, Some("index")).await;
    }

    assert_static_response(
        app.clone(),
        "/missing",
        StatusCode::NOT_FOUND,
        Some("not found"),
    )
    .await;
    assert_static_response(app, "/v1/does-not-exist", StatusCode::NOT_FOUND, None).await;
}

#[tokio::test]
async fn client_routes_fall_back_to_root_index_when_per_route_files_are_absent() {
    let public_dir = tempfile::tempdir().expect("public directory");
    fs::write(public_dir.path().join("index.html"), "index").expect("index file");
    fs::write(public_dir.path().join("404.html"), "not found").expect("404 file");
    let mut config = test_config();
    config.public_dir = Some(public_dir.path().to_path_buf());
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

    assert_static_response(
        app.clone(),
        "/network?taxon=Q158572&execute=true",
        StatusCode::OK,
        Some("index"),
    )
    .await;
    assert_static_response(app.clone(), "/search", StatusCode::OK, Some("index")).await;
    assert_static_response(
        app,
        "/does-not-exist",
        StatusCode::NOT_FOUND,
        Some("not found"),
    )
    .await;
}

#[tokio::test]
async fn export_file_rejects_unsupported_format() {
    let config = test_config();
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

    let unsupported = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/export-file/some-key/xyz")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("unsupported format response");

    assert_eq!(unsupported.status(), StatusCode::BAD_REQUEST);
    assert!(content_type_header(&unsupported).starts_with("application/json"));

    let json = body_json(unsupported).await;
    assert_eq!(
        json.get("error").and_then(serde_json::Value::as_str),
        Some("Unsupported export format")
    );

    let ttl = app
        .oneshot(
            Request::builder()
                .uri("/v1/export-file/some-key/ttl")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("ttl format response");
    assert_eq!(ttl.status(), StatusCode::BAD_REQUEST);
    let ttl_json = body_json(ttl).await;
    assert_eq!(
        ttl_json.get("error").and_then(serde_json::Value::as_str),
        Some("Export link expired or is unknown. Regenerate the export URL."),
        "ttl must be recognized as valid Rdf format before cache-key lookup"
    );
}

#[tokio::test]
async fn search_rejects_malformed_json_payload() {
    let config = test_config();
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/search")
                .header("content-type", "application/json")
                .body(Body::from("{not-json"))
                .expect("request"),
        )
        .await
        .expect("malformed-json response");

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

/// A body that parses as JSON but names no taxon and no structure is rejected by
/// both write endpoints, as 400, with a JSON body whose error names the field the
/// caller left out. The status alone would not be enough: a 400 that names
/// nothing leaves the caller guessing which of the two to send.
#[tokio::test]
async fn both_write_endpoints_reject_a_semantically_empty_payload() {
    for (uri, what) in [("/v1/search", "search"), ("/v1/export-url", "export")] {
        let config = test_config();
        let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .expect("request"),
            )
            .await
            .unwrap_or_else(|e| panic!("empty {what} payload response: {e}"));

        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        assert!(
            content_type_header(&response).starts_with("application/json"),
            "{uri}"
        );

        let json = body_json(response).await;
        assert!(
            json.get("error")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|msg| msg.contains("taxon") || msg.contains("smiles")),
            "{uri} should name the missing field"
        );
    }
}

#[tokio::test]
async fn openapi_json_endpoint_serves_core_paths() {
    let config = test_config();
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("openapi response");
    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("openapi body bytes");
    let json: serde_json::Value = serde_json::from_slice(&body).expect("openapi json");

    assert!(json["paths"].get("/health").is_some());
    assert!(json["paths"].get("/metrics").is_some());
    assert!(json["paths"].get("/v1/search").is_some());
    assert!(json["paths"].get("/v1/export-url").is_some());
    assert!(
        json["paths"]
            .get("/v1/export-file/{cache_key}/{format}")
            .is_some()
    );
}

#[test]
fn openapi_contains_core_paths() {
    let doc = ApiDoc::openapi();
    assert!(doc.paths.paths.contains_key("/health"));
    assert!(doc.paths.paths.contains_key("/metrics"));
    assert!(doc.paths.paths.contains_key("/v1/search"));
    assert!(doc.paths.paths.contains_key("/v1/export-url"));
    assert!(
        doc.paths
            .paths
            .contains_key("/v1/export-file/{cache_key}/{format}")
    );
}

#[test]
fn openapi_contains_error_and_search_schemas() {
    let doc = ApiDoc::openapi();
    let components = doc.components.expect("openapi components");

    assert!(components.schemas.contains_key("ErrorResponse"));
    assert!(components.schemas.contains_key("SearchRequest"));
    assert!(components.schemas.contains_key("SearchResponse"));
    assert!(components.schemas.contains_key("ExportUrlResponse"));
}

#[tokio::test]
async fn export_file_rejects_unknown_cache_key() {
    let config = test_config();
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/v1/export-file/missing/csv")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("unknown key response");

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(content_type_header(&response).starts_with("application/json"));

    let json = body_json(response).await;
    assert!(
        json.get("error")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|msg| msg.contains("expired") || msg.contains("unknown"))
    );
}

#[test]
fn sanitize_filename_replaces_slash_with_underscore() {
    // '/' and '\' are replaced with '_'; leading dots from trim_matches get removed too.
    // "../../etc/passwd" → ".._.._etc_passwd" → trim leading dots → "_.._etc_passwd"
    assert_eq!(
        lotus_query::sanitize_download_filename("../../etc/passwd"),
        "_.._etc_passwd"
    );
    assert_eq!(
        lotus_query::sanitize_download_filename(r"C:\Windows\system32"),
        "C:_Windows_system32"
    );
}

#[test]
fn sanitize_filename_removes_control_chars() {
    let input = "file\x00name\x1f.csv";
    let result = lotus_query::sanitize_download_filename(input);
    assert!(!result.contains('\x00'));
    assert!(!result.contains('\x1f'));
    assert!(result.contains("filename"));
}

#[test]
fn sanitize_filename_trims_leading_trailing_dots() {
    assert_eq!(
        lotus_query::sanitize_download_filename("...hidden"),
        "hidden"
    );
    assert_eq!(lotus_query::sanitize_download_filename("file..."), "file");
}

#[test]
fn sanitize_filename_preserves_normal_names() {
    assert_eq!(
        lotus_query::sanitize_download_filename("export_2024-01-15.csv"),
        "export_2024-01-15.csv"
    );
}

#[test]
fn sanitize_filename_empty_or_whitespace_returns_empty() {
    assert_eq!(lotus_query::sanitize_download_filename(""), "");
    assert_eq!(lotus_query::sanitize_download_filename("   "), "");
}

#[test]
fn apply_request_rejects_inverted_element_ranges() {
    let req = SearchRequest {
        taxon: Some("*".to_string()),
        reference: None,
        taxon_accepted_synonyms: None,
        taxon_basionyms: None,
        taxon_protonyms: None,
        taxon_replacements: None,
        smiles: None,
        smiles_search_type: None,
        similarity_threshold: None,
        mass_min: None,
        mass_max: None,
        year_min: None,
        year_max: None,
        formula_exact: None,
        c_min: Some(50),
        c_max: Some(10), // max < min — should be rejected
        h_min: None,
        h_max: None,
        n_min: None,
        n_max: None,
        o_min: None,
        o_max: None,
        p_min: None,
        p_max: None,
        s_min: None,
        s_max: None,
        f_state: None,
        cl_state: None,
        br_state: None,
        i_state: None,
        limit: None,
        include_counts: None,
    };
    assert!(apply_request(&req).is_err());
}

#[test]
fn apply_request_validates_similarity_threshold() {
    fn make_req(threshold: f64) -> SearchRequest {
        SearchRequest {
            taxon: Some("*".to_string()),
            reference: None,
            taxon_accepted_synonyms: None,
            taxon_basionyms: None,
            taxon_protonyms: None,
            taxon_replacements: None,
            smiles: Some("c1ccccc1".to_string()),
            smiles_search_type: None,
            similarity_threshold: Some(threshold),
            mass_min: None,
            mass_max: None,
            year_min: None,
            year_max: None,
            formula_exact: None,
            c_min: None,
            c_max: None,
            h_min: None,
            h_max: None,
            n_min: None,
            n_max: None,
            o_min: None,
            o_max: None,
            p_min: None,
            p_max: None,
            s_min: None,
            s_max: None,
            f_state: None,
            cl_state: None,
            br_state: None,
            i_state: None,
            limit: None,
            include_counts: None,
        }
    }

    for invalid in [0.0, -0.1, 1.01, 2.0, f64::NAN, f64::INFINITY] {
        assert!(
            apply_request(&make_req(invalid)).is_err(),
            "out-of-range/non-finite threshold {invalid} must be rejected"
        );
    }

    for valid in [0.01, 0.5, 1.0] {
        let c = apply_request(&make_req(valid)).expect("valid threshold");
        assert!(
            (c.structure_threshold - valid).abs() < f64::EPSILON,
            "valid threshold {valid} must not be clamped, got {}",
            c.structure_threshold
        );
    }
}

//
// The four production `.expect("... inflight mutex")` calls in `state.rs` are now
// `Result<(…, ApiError)>` with `.map_err(|_| ApiError::upstream(...))`; these
// verify a poisoned mutex yields a typed 500 instead of a panic.

/// Helper: poison a `Mutex` by spawning a thread that locks it and panics.
fn poison_inflight_mutex<T: std::marker::Send + 'static>(
    mutex: &std::sync::Arc<std::sync::Mutex<T>>,
) {
    let mutex_clone = std::sync::Arc::clone(mutex);
    std::thread::spawn(move || {
        let _guard = mutex_clone.lock().unwrap();
        panic!("intentional poison for test");
    })
    .join()
    .expect_err("poisoning thread should panic");
}

#[test]
fn search_inflight_cell_returns_error_on_poisoned_mutex() {
    let config = test_config();
    let state = AppState::new(&config);
    poison_inflight_mutex(&state.search_inflight);

    let result = search_inflight_cell(&state, "test-key");
    let err = result.expect_err("poisoned mutex should return Err, not panic");
    assert_eq!(err.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(err.message.contains("inflight"));
}

#[tokio::test]
async fn search_handler_returns_500_on_poisoned_inflight_mutex() {
    let config = test_config();
    let state = AppState::new(&config);
    poison_inflight_mutex(&state.search_inflight);

    let app = build_router(config.max_body_bytes, &config, state);

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/search")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"taxon":"*"}"#))
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(content_type_header(&response).starts_with("application/json"));
    let json = body_json(response).await;
    let msg = json["error"].as_str().expect("error message");
    assert!(msg.contains("inflight"));
}

/// The API and the browser must build the same query for the same request.
///
/// The server used to carry its own copy of the dispatch in
/// `query_logic::build_execution_query`, and the two disagreed about the empty
/// taxon box: the API ran `all_compounds_query`, which requires `P703`, while the
/// browser ran `all_compounds_including_untaxonomised_query`, which does not. The
/// cause was that the server resolves a wildcard to `Some("*")` where the library
/// resolves it to `None` -- so the server had to treat `None` as a wildcard, and
/// `None` is also what a blank box produces.
///
/// One implementation now, so duplication cannot drift it again. Asserted rather
/// than assumed: each front end's own tests pass either way.
#[test]
fn the_api_and_the_browser_build_the_same_query() {
    let cases: [(&str, Option<&str>); 4] = [
        // (criteria taxon, the QID the server's resolver hands the builder)
        ("", None),
        ("*", Some("*")),
        ("Gentiana lutea", Some("Q16521")),
        ("Q16521", Some("Q16521")),
    ];

    for (input, resolved) in cases {
        let criteria = lotus_model::SearchCriteria {
            taxon: input.to_string(),
            ..lotus_model::SearchCriteria::up_to_year(crate::clock::current_year())
        };

        let via_server = build_execution_query(&criteria, resolved);
        let request = lotus_search::SearchRequest::new(criteria, crate::clock::current_year());
        let via_library = lotus_search::build_execution_query(&request, resolved);

        assert_eq!(
            via_server, via_library,
            "taxon {input:?} must build the same query on both front ends"
        );
    }
}

/// A blank taxon box includes the compounds nobody has tied to an organism, the
/// behaviour the divergence hid. The occurrence is `OPTIONAL`, so a compound with
/// no organism comes back with empty cells; requiring `P703` answers the narrower
/// question -- "what has been reported, and where" -- without saying so, the bug
/// commit 4ead47a describes.
#[test]
fn a_blank_taxon_box_does_not_require_an_occurrence() {
    let criteria = lotus_model::SearchCriteria {
        taxon: String::new(),
        ..lotus_model::SearchCriteria::up_to_year(crate::clock::current_year())
    };

    let query = build_execution_query(&criteria, None);

    // The occurrence sits inside one OPTIONAL block rather than being a plain
    // triple, which is what makes the untaxonomised compounds reachable.
    let p703 = query.find("p:P703").expect("P703 is bound");
    let optional = query[..p703]
        .rfind("OPTIONAL")
        .is_some_and(|at| !query[at..p703].contains('}'));

    assert!(
        optional,
        "an empty taxon box must reach the compounds with no organism:\n{query}"
    );
}

/// A wildcard still requires an occurrence, on the API as in the browser.
///
/// The other half of the pair, and the reason the empty-box case was easy to get
/// wrong: `*` is the explicit request for what has been reported.
#[test]
fn a_wildcard_taxon_still_requires_an_occurrence() {
    let criteria = lotus_model::SearchCriteria {
        taxon: "*".to_string(),
        ..lotus_model::SearchCriteria::up_to_year(crate::clock::current_year())
    };

    let query = build_execution_query(&criteria, Some("*"));
    let p703 = query.find("p:P703").expect("P703 is bound");
    let optional = query[..p703]
        .rfind("OPTIONAL")
        .is_some_and(|at| !query[at..p703].contains('}'));

    assert!(
        !optional,
        "`*` asks for what has been reported, so it keeps requiring P703:\n{query}"
    );
}

/// A reference carrying SPARQL syntax or garbage text must be refused at the boundary.
///
/// The builder gates on a QID's shape so nothing can inject into a `wd:` IRI,
/// and `validate_criteria` ensures the API tells the caller its reference was
/// neither a QID nor a DOI rather than searching without the constraint.
#[test]
fn a_reference_carrying_sparql_syntax_is_refused() {
    for payload in [
        "Q1 } } . ?s ?p <http://evil.example/x> . #",
        "Q1 } UNION { ?s ?p ?o } #",
        "Q1\n}\n.\n?s ?p ?o",
        "10.1000/xyz } } #",
        "not a reference at all",
    ] {
        let req: SearchRequest = serde_json::from_str(&format!(
            r#"{{"taxon":"Gentiana","reference":{}}}"#,
            serde_json::to_string(payload).expect("a json string")
        ))
        .expect("a deserialisable request");

        assert!(
            apply_request(&req).is_err(),
            "{payload:?} is neither a QID nor a DOI and must be refused rather than dropped"
        );
    }
}

/// QIDs and DOIs (bare or resolver-prefixed) are accepted at request validation.
#[test]
fn a_qid_or_doi_reference_is_accepted() {
    for reference in [
        "Q23118",
        "q23118",
        "  Q23118  ",
        "10.7554/eLife.70780",
        "doi:10.7554/eLife.70780",
        "https://doi.org/10.7554/eLife.70780",
    ] {
        let req: SearchRequest = serde_json::from_str(&format!(
            r#"{{"taxon":"Gentiana","reference":{}}}"#,
            serde_json::to_string(reference).expect("a json string")
        ))
        .expect("a deserialisable request");

        let criteria = apply_request(&req).expect("a QID or DOI is accepted");
        assert_eq!(criteria.reference.trim(), reference.trim());
    }
}

/// A blank reference is not an error: it is how the caller says "no constraint".
#[test]
fn an_absent_or_blank_reference_is_accepted() {
    for body in [
        r#"{"taxon":"Gentiana"}"#,
        r#"{"taxon":"Gentiana","reference":null}"#,
        r#"{"taxon":"Gentiana","reference":"   "}"#,
    ] {
        let req: SearchRequest = serde_json::from_str(body).expect("a deserialisable request");
        assert!(
            apply_request(&req).is_ok(),
            "{body} names no reference, which is not the same as naming a bad one"
        );
    }
}

#[test]
fn client_dto_round_trips_through_server_search_request() {
    let mut criteria = lotus_model::SearchCriteria {
        taxon: "Gentiana lutea".into(),
        structure: "CCO".into(),
        structure_search: lotus_model::SmilesSearchType::Similarity,
        structure_threshold: 0.85,
        ..lotus_model::SearchCriteria::up_to_year(crate::clock::current_year())
    };
    criteria.taxon_names.accepted_synonyms = false;
    criteria.taxon_names.basionyms = false;

    let dto = lotus_explore_core::api::dto::SearchRequest::from_criteria(
        &criteria,
        50,
        true,
        crate::clock::current_year(),
    );
    let wire = serde_json::to_string(&dto).expect("serializes");
    let server_req: SearchRequest = serde_json::from_str(&wire).expect("deserializes");
    let applied = apply_request(&server_req).expect("validates");

    assert_eq!(applied.structure, "CCO");
    assert_eq!(
        applied.structure_search,
        lotus_model::SmilesSearchType::Similarity
    );
    assert!((applied.structure_threshold - 0.85).abs() < f64::EPSILON);
    assert!(!applied.taxon_names.accepted_synonyms);
    assert!(!applied.taxon_names.basionyms);
    assert!(applied.taxon_names.protonyms);
    assert!(applied.taxon_names.replacements);
}

#[tokio::test]
async fn resolve_taxon_with_delegates_to_lotus_search_including_common_name_fallback() {
    use lotus_search::testing::Scripted;

    let idle = Scripted::new(Vec::new());
    assert_eq!(
        resolve_taxon_with(&idle, " * ").await.expect("wildcard"),
        (Some("*".into()), None)
    );
    assert_eq!(
        resolve_taxon_with(&idle, "   ").await.expect("blank"),
        (None, None)
    );
    assert_eq!(idle.call_count(), 0);

    let empty = "taxon,taxon_name,matched_by\n";
    let common_hit = "taxon,taxon_name,matched_by\nQ2598745,Gentiana lutea,common_name\n";
    let http = Scripted::new(vec![(200, empty), (200, common_hit)]);
    let (qid, warning) = resolve_taxon_with(&http, "yellow gentian")
        .await
        .expect("common name fallback");
    assert_eq!(qid.as_deref(), Some("Q2598745"));
    assert!(
        warning
            .as_deref()
            .is_some_and(|msg| msg.contains("yellow gentian")),
        "capitalisation note preserved: {warning:?}"
    );
    assert_eq!(http.call_count(), 2);

    let ambiguous = "taxon,taxon_name,matched_by\n\
                     Q2598745,Gentiana lutea,scientific\n\
                     Q9999999,Gentiana lutea,scientific\n";
    let http_amb = Scripted::new(vec![(200, ambiguous)]);
    let (qid, warning) = resolve_taxon_with(&http_amb, "gentiana_lutea")
        .await
        .expect("ambiguous standardized taxon");
    assert_eq!(qid.as_deref(), Some("Q2598745"));
    let warning = warning.expect("both standardization and ambiguity reported");
    assert!(warning.contains("gentiana_lutea"));
    assert!(warning.contains("several taxa matched"));

    let http_miss = Scripted::new(vec![(200, empty), (200, empty)]);
    let miss_err = resolve_taxon_with(&http_miss, "not a real taxon")
        .await
        .expect_err("unmatched taxon returns 400");
    assert_eq!(miss_err.status, StatusCode::BAD_REQUEST);
    assert_eq!(miss_err.message, "Taxon not found: not a real taxon");

    let http_fail = Scripted::new(vec![(400, "bad upstream")]);
    let fail_err = resolve_taxon_with(&http_fail, "Gentiana lutea")
        .await
        .expect_err("upstream rejection returns 502");
    assert_eq!(fail_err.status, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn resolve_search_inputs_with_resolves_compounds_and_dois_and_maps_misses_to_400() {
    use lotus_search::testing::Scripted;

    let empty_compound = "compound_qid,compound_label,canonical_smiles,matched_by\n";
    let alias_hit = "compound_qid,compound_label,canonical_smiles,matched_by\nQ3613679,Amarogentina,CCO,alias\n";
    let doi_hit = "ref\nhttp://www.wikidata.org/entity/Q111973294\n";

    let http = Scripted::new(vec![
        (200, empty_compound),
        (200, alias_hit),
        (200, doi_hit),
    ]);
    let criteria = lotus_model::SearchCriteria {
        taxon: "Q2598745".into(),
        structure: "amarogentina".into(),
        structure_search: lotus_model::SmilesSearchType::Exact,
        reference: "https://doi.org/10.7554/eLife.70780".into(),
        ..lotus_model::SearchCriteria::up_to_year(crate::clock::current_year())
    };
    let resolved = resolve_search_inputs_with(&http, &criteria)
        .await
        .expect("compound alias and DOI resolve");
    assert_eq!(resolved.compounds, vec!["Q3613679".to_string()]);
    assert_eq!(resolved.reference_qid.as_deref(), Some("Q111973294"));

    let query = build_execution_query_with(&criteria, Some("Q2598745"), &resolved);
    assert!(query.contains("VALUES ?c { wd:Q3613679 }"), "{query}");
    assert!(query.contains("VALUES ?r { wd:Q111973294 }"), "{query}");
    assert!(!query.contains("amarogentina"), "{query}");
    assert!(!query.contains("10.7554"), "{query}");

    let http_missing_compound = Scripted::new(vec![(200, empty_compound), (200, empty_compound)]);
    let err = resolve_search_inputs_with(
        &http_missing_compound,
        &lotus_model::SearchCriteria {
            structure: "notacompound".into(),
            ..lotus_model::SearchCriteria::up_to_year(crate::clock::current_year())
        },
    )
    .await
    .expect_err("unmatched compound name is a 400");
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(err.message.contains("no compound in Wikidata"));

    let http_missing_doi = Scripted::new(vec![(200, "ref\n")]);
    let err = resolve_search_inputs_with(
        &http_missing_doi,
        &lotus_model::SearchCriteria {
            taxon: "*".into(),
            reference: "10.1000/missing".into(),
            ..lotus_model::SearchCriteria::up_to_year(crate::clock::current_year())
        },
    )
    .await
    .expect_err("unmatched DOI is a 400");
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(err.message.contains("no reference matched"));

    let http_upstream = Scripted::new(vec![(400, "bad upstream")]);
    let err = resolve_search_inputs_with(
        &http_upstream,
        &lotus_model::SearchCriteria {
            taxon: "*".into(),
            reference: "10.1000/broken".into(),
            ..lotus_model::SearchCriteria::up_to_year(crate::clock::current_year())
        },
    )
    .await
    .expect_err("upstream failure is a 502");
    assert_eq!(err.status, StatusCode::BAD_GATEWAY);
}

/// A client that disconnects drops its handler, and with it the request that
/// created the in-flight cell. A request already waiting on that cell then
/// finishes the work. It must also forget the cell, or every later identical
/// search is answered from it -- including an error -- long after the cache's
/// own expiry.
#[tokio::test]
async fn a_cancelled_leader_does_not_pin_its_search_cell() {
    let state = AppState::new(&test_config());
    let prune_after = *state
        .taxon_cache_prune_after
        .lock()
        .expect("taxon prune timestamp lock");
    assert!(
        prune_after > std::time::Instant::now(),
        "initial cache prune deadline must be in the future"
    );

    let (leader, is_leader) = search_inflight_cell(&state, "k").expect("a cell");
    assert!(is_leader, "the first request creates the cell");
    drop(leader); // cancelled before it finished, so it never removed the entry

    let (waiter, is_leader) = search_inflight_cell(&state, "k").expect("a cell");
    assert!(!is_leader, "the entry is still there");
    let _ = waiter
        .get_or_init(|| async {
            Err(crate::errors::ApiError::timed_out(
                "search execution timed out",
            ))
        })
        .await;
    search_inflight_remove(&state, "k", &waiter);

    let (_, is_leader) = search_inflight_cell(&state, "k").expect("a cell");
    assert!(
        is_leader,
        "the finished cell was forgotten, so the next request searches again"
    );
}

/// The API takes the same criteria as the CLI and the browser, and the model's
/// `validate_criteria` is what keeps them from disagreeing about what is valid.
/// Without it a taxon or SMILES up to the body limit went to the upstream
/// resolvers, and a year outside the dataset was a quiet empty answer.
#[test]
fn the_api_refuses_what_the_shared_validation_refuses() {
    for (what, body) in [
        (
            "a year after this one",
            r#"{"taxon":"Gentiana","year_min":2999}"#.to_owned(),
        ),
        (
            "an overlong taxon",
            format!(r#"{{"taxon":"{}"}}"#, "a".repeat(600)),
        ),
        (
            "a mass beyond the range",
            r#"{"taxon":"Gentiana","mass_max":99999}"#.to_owned(),
        ),
    ] {
        let req: SearchRequest = serde_json::from_str(&body).expect("a deserialisable request");
        let err = apply_request(&req).expect_err(what);
        assert_eq!(err.status, StatusCode::BAD_REQUEST, "{what}");
    }
}

#[test]
fn apply_request_rejects_inverted_and_negative_mass_and_year_ranges() {
    for (what, body) in [
        (
            "inverted mass range",
            r#"{"taxon":"Gentiana","mass_min":500.0,"mass_max":100.0}"#,
        ),
        (
            "negative mass minimum",
            r#"{"taxon":"Gentiana","mass_min":-5.0}"#,
        ),
        (
            "inverted year range",
            r#"{"taxon":"Gentiana","year_min":2020,"year_max":1990}"#,
        ),
    ] {
        let req: SearchRequest = serde_json::from_str(body).expect("a deserialisable request");
        let err = apply_request(&req).expect_err(what);
        assert_eq!(err.status, StatusCode::BAD_REQUEST, "{what}");
    }
}

#[tokio::test]
async fn resolve_taxon_with_maps_endpoint_timeout_to_504() {
    use lotus_search::testing::Scripted;

    let http = Scripted::new(vec![(429, "Operation timed out. Last operation: Sort")]);
    let err = resolve_taxon_with(&http, "Gentiana")
        .await
        .expect_err("QLever 429 timeout must fail");
    assert_eq!(
        err.status,
        StatusCode::GATEWAY_TIMEOUT,
        "endpoint timeout must map to 504: {}",
        err.message
    );
}

#[test]
fn resolve_count_stats_propagates_errors_only_when_capped() {
    use crate::{errors::ApiError, services::resolve_count_stats};
    use lotus_model::DatasetStats;

    let sample = DatasetStats {
        n_compounds: 2,
        n_taxa: 1,
        n_references: 1,
        n_entries: 3,
        n_entries_unique: 3,
        n_skeletons: 2,
    };

    let stats_json = serde_json::to_value(crate::dto::SearchStats::from(sample.clone()))
        .expect("SearchStats serializes");
    assert_eq!(
        stats_json.get("n_skeletons"),
        Some(&serde_json::json!(2)),
        "SearchStats JSON must expose n_skeletons: {stats_json}"
    );

    let uncapped = resolve_count_stats(false, sample.clone(), Err(ApiError::timed_out("timeout")))
        .expect("uncapped search falls back to exact displayed counts");
    assert_eq!(
        uncapped, sample,
        "uncapped fallback uses exact sample stats"
    );

    let err = resolve_count_stats(true, sample, Err(ApiError::timed_out("timeout")))
        .expect_err("capped search must not silently return truncated counts");
    assert_eq!(
        err.status,
        StatusCode::GATEWAY_TIMEOUT,
        "count query timeout error status must be preserved"
    );
}

#[test]
fn state_caches_prune_bounds_and_inflight_removal_behave_consistently() {
    use crate::dto::{SearchResponse, SearchStats};
    use crate::state::{
        CachedSearchResponse, CachedTaxonResolution, MAX_SEARCH_CACHE_ENTRIES, export_cache_get,
        export_cache_put, search_cache_get, search_cache_put, taxon_cache_get,
    };
    use lotus_model::DatasetStats;

    let state = AppState::new(&test_config());
    let prune_after = *state
        .taxon_cache_prune_after
        .lock()
        .expect("taxon prune timestamp lock");
    assert!(
        prune_after > std::time::Instant::now(),
        "initial cache prune deadline must be in the future"
    );

    let search_resp = std::sync::Arc::new(SearchResponse {
        resolved_taxon_qid: None,
        warning: None,
        query: "SELECT 1".to_string(),
        rows: Vec::new(),
        total_matches: 0,
        stats: SearchStats::from(DatasetStats::default()),
    });
    search_cache_put(&state, "k1".into(), search_resp.clone());
    assert_eq!(
        search_cache_get(&state, "k1").map(|r| r.query.clone()),
        Some("SELECT 1".to_string())
    );

    // Force immediate prune check across the `<` / `<=` / `+` boundary in maybe_prune_cache_at.
    *state.search_cache_prune_after.lock().expect("prune lock") = Instant::now()
        .checked_sub(Duration::from_secs(1))
        .expect("past instant");
    search_cache_put(&state, "k2".into(), search_resp.clone());
    assert!(
        search_cache_get(&state, "k1").is_some(),
        "fresh entry within TTL stays after prune"
    );
    *state.search_cache_prune_after.lock().expect("prune lock") = Instant::now()
        .checked_sub(Duration::from_secs(1))
        .expect("past instant");
    if let Ok(mut guard) = state.search_cache.lock() {
        let expired_at = Instant::now()
            .checked_sub(Duration::from_secs(600))
            .expect("past instant");
        for idx in 0..=MAX_SEARCH_CACHE_ENTRIES + 5 {
            guard.insert(
                format!("extra-{idx}"),
                CachedSearchResponse {
                    inserted_at: expired_at,
                    value: search_resp.clone(),
                },
            );
        }
    }
    search_cache_get(&state, "k2");
    assert!(
        state.search_cache.lock().expect("lock").len() <= MAX_SEARCH_CACHE_ENTRIES,
        "expired/excess entries must be pruned"
    );

    let export_resp = ExportUrlResponse {
        query: "SELECT 1".into(),
        csv_url: "https://example.org/out.csv".into(),
        json_url: "https://example.org/out.json".into(),
        rdf_url: "https://example.org/out.ttl".into(),
        csv_gz_url: "https://example.org/out.csv.gz".into(),
        json_gz_url: "https://example.org/out.json.gz".into(),
        rdf_gz_url: "https://example.org/out.ttl.gz".into(),
    };
    export_cache_put(&state, "ek".into(), export_resp);
    assert_eq!(
        export_cache_get(&state, "ek").map(|e| e.csv_url),
        Some("https://example.org/out.csv".to_string())
    );

    taxon_cache_put(&state, "Gentiana".into(), (Some("Q158572".into()), None));
    assert_eq!(
        taxon_cache_get(&state, "Gentiana"),
        Some((Some("Q158572".into()), None))
    );
    let _ = CachedTaxonResolution {
        inserted_at: Instant::now(),
        value: (None, None),
    };

    let mut criteria = lotus_model::SearchCriteria::up_to_year(2026);
    criteria.taxon = "Gentiana".into();
    crate::handlers::apply_resolved_taxon(&mut criteria, Some("Q158572"));
    assert_eq!(criteria.taxon, "Q158572");
    crate::handlers::apply_resolved_taxon(&mut criteria, Some("*"));
    assert_eq!(criteria.taxon, "Q158572");
}

#[test]
fn maybe_prune_cache_at_enforces_exact_deadline_boundary() {
    // Verify exact `<`, `<=`, and `+ CACHE_PRUNE_INTERVAL` branches on `maybe_prune_cache_at`.
    let base_now = Instant::now();
    let future = base_now + Duration::from_secs(60);
    let gate = std::sync::Arc::new(std::sync::Mutex::new(future));
    let mut map: HashMap<String, Instant> = HashMap::from([(
        "stale".into(),
        base_now
            .checked_sub(Duration::from_secs(500))
            .expect("past"),
    )]);
    crate::state::maybe_prune_cache_at(
        &mut map,
        &gate,
        Duration::from_secs(60),
        10,
        base_now,
        |v| *v,
    );
    assert_eq!(map.len(), 1, "before prune deadline, map must stay intact");

    crate::state::maybe_prune_cache_at(&mut map, &gate, Duration::from_secs(60), 10, future, |v| {
        *v
    });
    assert_eq!(
        map.len(),
        0,
        "at exact deadline (now == next_prune), map must prune"
    );
    let next_deadline = *gate.lock().expect("gate lock");
    assert!(next_deadline > future, "next_prune must advance forward");
}

#[tokio::test]
async fn shutdown_signal_waits_for_os_signal() {
    let result = tokio::time::timeout(Duration::from_millis(20), crate::shutdown_signal()).await;
    assert!(
        result.is_err(),
        "shutdown_signal must stay pending when no OS signal is delivered"
    );
}

#[test]
fn cache_rejects_expired_entry_and_bounds_size_before_prune_interval() {
    use crate::dto::{SearchResponse, SearchStats};
    use crate::state::{
        CachedSearchResponse, MAX_SEARCH_CACHE_ENTRIES, search_cache_get, search_cache_put,
    };

    let config = test_config();
    let state = AppState::new(&config);
    let sample = std::sync::Arc::new(SearchResponse {
        resolved_taxon_qid: None,
        warning: None,
        query: "SELECT 1".into(),
        rows: vec![],
        total_matches: 0,
        stats: SearchStats {
            compounds: 0,
            taxa: 0,
            references: 0,
            entries: 0,
            unique_entries: 0,
            skeletons: 0,
        },
    });
    if let Ok(mut guard) = state.search_cache.lock() {
        guard.insert(
            "expired".into(),
            CachedSearchResponse {
                inserted_at: Instant::now()
                    .checked_sub(Duration::from_secs(600))
                    .expect("past"),
                value: sample.clone(),
            },
        );
    }
    assert!(
        search_cache_get(&state, "expired").is_none(),
        "expired cache entry must not be served even before prune interval"
    );

    for idx in 0..MAX_SEARCH_CACHE_ENTRIES + 25 {
        search_cache_put(&state, format!("k-{idx}"), sample.clone());
    }
    assert!(
        state.search_cache.lock().expect("lock").len() <= MAX_SEARCH_CACHE_ENTRIES,
        "search cache must stay bounded even between prune ticks"
    );
}

#[test]
fn inflight_guard_removes_entry_when_dropped_early() {
    let config = test_config();
    let state = AppState::new(&config);
    {
        let guard = crate::state::search_inflight_guard(&state, "cancel-key").expect("guard");
        assert!(guard.is_leader());
        assert_eq!(state.search_inflight.lock().expect("lock").len(), 1);
    }
    assert_eq!(
        state.search_inflight.lock().expect("lock").len(),
        0,
        "dropping the only inflight guard must remove its entry"
    );
}

#[tokio::test]
async fn search_cache_hit_preserves_caller_taxon_warning_and_qid() {
    use crate::dto::{SearchResponse, SearchStats};
    use crate::state::search_cache_put;

    let mut config = test_config();
    config.request_timeout = Duration::from_millis(50);
    let state = AppState::new(&config);
    taxon_cache_put(
        &state,
        "gentiana syn".into(),
        (
            Some("Q158572".into()),
            Some("Resolved synonym Gentiana syn -> Q158572".into()),
        ),
    );
    let mut criteria = lotus_model::SearchCriteria::up_to_year(crate::clock::current_year());
    criteria.taxon = "Q158572".into();
    let req = lotus_search::SearchRequest::new(criteria.clone(), crate::clock::current_year());
    let query = lotus_search::build_execution_query(&req, Some("Q158572"));
    let cache_key = crate::cache_key::build_search_cache_key(&query, config.default_limit, true);
    search_cache_put(
        &state,
        cache_key,
        std::sync::Arc::new(SearchResponse {
            resolved_taxon_qid: Some("LEAKED".into()),
            warning: Some("LEAKED WARNING".into()),
            query,
            rows: vec![],
            total_matches: 0,
            stats: SearchStats {
                compounds: 0,
                taxa: 0,
                references: 0,
                entries: 0,
                unique_entries: 0,
                skeletons: 0,
            },
        }),
    );
    let app = build_router(config.max_body_bytes, &config, state);

    let syn_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/search")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"taxon":"Gentiana syn"}"#))
                .expect("syn req"),
        )
        .await
        .expect("syn resp");
    assert_eq!(syn_resp.status(), StatusCode::OK);
    let syn_json = body_json(syn_resp).await;
    assert_eq!(syn_json["resolved_taxon_qid"], "Q158572");
    assert_eq!(
        syn_json["warning"],
        "Resolved synonym Gentiana syn -> Q158572"
    );

    let qid_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/search")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"taxon":"Q158572"}"#))
                .expect("qid req"),
        )
        .await
        .expect("qid resp");
    assert_eq!(qid_resp.status(), StatusCode::OK);
    let qid_json = body_json(qid_resp).await;
    assert_eq!(qid_json["resolved_taxon_qid"], "Q158572");
    assert!(
        qid_json["warning"].is_null(),
        "direct QID lookup must not inherit synonym warning: {qid_json}"
    );
}

#[test]
fn config_bind_addr_accepts_unbracketed_ipv6() {
    let mut config = test_config();
    config.host = "::1".into();
    let addr = config.bind_addr().expect("IPv6 host must bind");
    assert_eq!(addr.to_string(), "[::1]:8787");
}

fn minimal_search_request() -> SearchRequest {
    serde_json::from_str(r#"{"taxon":"*"}"#).expect("minimal SearchRequest")
}

#[test]
fn apply_request_characterizes_toggles_and_full_fields() {
    let mut full = minimal_search_request();
    full.reference = Some("10.7554/eLife.70780".into());
    full.taxon_accepted_synonyms = Some(false);
    full.taxon_basionyms = Some(false);
    full.taxon_protonyms = Some(false);
    full.taxon_replacements = Some(false);
    full.smiles = Some("CCO".into());
    full.smiles_search_type = Some(lotus_explore_core::api::dto::ApiSmilesSearchType::Similarity);
    full.similarity_threshold = Some(0.01);
    full.mass_min = Some(10.0);
    full.mass_max = Some(500.0);
    full.year_min = Some(1990);
    full.year_max = Some(2024);
    full.formula_exact = Some(" C2H6O ".into());
    full.f_state = Some(lotus_explore_core::api::dto::ApiElementState::Required);
    full.cl_state = Some(lotus_explore_core::api::dto::ApiElementState::Excluded);
    full.br_state = Some(lotus_explore_core::api::dto::ApiElementState::Allowed);
    full.i_state = Some(lotus_explore_core::api::dto::ApiElementState::Required);

    let c = apply_request(&full).expect("valid full request");
    assert!(!c.taxon_names.accepted_synonyms);
    assert!(!c.taxon_names.basionyms);
    assert!(!c.taxon_names.protonyms);
    assert!(!c.taxon_names.replacements);
    assert_eq!(c.structure, "CCO");
    assert_eq!(
        c.structure_search,
        lotus_model::SmilesSearchType::Similarity
    );
    assert!((c.structure_threshold - 0.01).abs() < f64::EPSILON);
    assert!((c.mass_min - 10.0).abs() < f64::EPSILON);
    assert!((c.mass_max - 500.0).abs() < f64::EPSILON);
    assert_eq!(c.year_min, 1990);
    assert_eq!(c.year_max, 2024);
    assert!(c.formula_enabled);
    assert_eq!(c.formula_exact, "C2H6O");
    assert_eq!(c.f_state, lotus_model::ElementState::Required);
    assert_eq!(c.cl_state, lotus_model::ElementState::Excluded);
    assert_eq!(c.br_state, lotus_model::ElementState::Allowed);
    assert_eq!(c.i_state, lotus_model::ElementState::Required);
}

#[test]
fn apply_request_characterizes_bounds_and_formula_enabling() {
    for bad_t in [0.0, -0.5, 1.5, f64::NAN] {
        let mut req = minimal_search_request();
        req.similarity_threshold = Some(bad_t);
        let err = apply_request(&req).expect_err("bad threshold must fail");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert_eq!(
            err.message,
            "similarity_threshold must be a finite number in (0, 1]"
        );
    }
    let mut exact_one = minimal_search_request();
    exact_one.similarity_threshold = Some(1.0);
    assert!(apply_request(&exact_one).is_ok());

    let mut inv_c = minimal_search_request();
    inv_c.c_min = Some(10);
    inv_c.c_max = Some(5);
    let err = apply_request(&inv_c).expect_err("c_min > c_max");
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert_eq!(err.message, "Element min must be <= max");

    let mut inv_s = minimal_search_request();
    inv_s.s_min = Some(5);
    inv_s.s_max = Some(2);
    let err = apply_request(&inv_s).expect_err("s_min > s_max");
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert_eq!(err.message, "Element min must be <= max");

    let mut only_h = minimal_search_request();
    only_h.h_max = Some(20);
    assert!(
        apply_request(&only_h)
            .expect("h_max enables formula")
            .formula_enabled
    );

    let mut only_br = minimal_search_request();
    only_br.br_state = Some(lotus_explore_core::api::dto::ApiElementState::Excluded);
    assert!(
        apply_request(&only_br)
            .expect("br_state enables formula")
            .formula_enabled
    );

    assert!(
        !apply_request(&minimal_search_request())
            .expect("minimal request keeps formula disabled")
            .formula_enabled
    );

    let mut blank_formula = minimal_search_request();
    blank_formula.formula_exact = Some("   ".into());
    assert!(
        !apply_request(&blank_formula)
            .expect("whitespace formula keeps formula disabled")
            .formula_enabled
    );

    let mut eq_c = minimal_search_request();
    eq_c.c_min = Some(5);
    eq_c.c_max = Some(5);
    assert!(
        apply_request(&eq_c).is_ok(),
        "equal element min and max bounds must be accepted"
    );
}

#[tokio::test]
async fn request_overload_rejects_with_503_across_search_and_export_routes() {
    use std::sync::atomic::Ordering;

    let mut config = test_config();
    config.max_concurrency = 0;
    let state = AppState::new(&config);
    let metrics = state.metrics.clone();
    let app = build_router(config.max_body_bytes, &config, state);

    let search_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/search")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"taxon":"*"}"#))
                .expect("search req"),
        )
        .await
        .expect("search resp");
    assert_eq!(search_resp.status(), StatusCode::SERVICE_UNAVAILABLE);

    let export_url_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/export-url")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"taxon":"*"}"#))
                .expect("export url req"),
        )
        .await
        .expect("export url resp");
    assert_eq!(export_url_resp.status(), StatusCode::SERVICE_UNAVAILABLE);

    let export_file_resp = app
        .oneshot(
            Request::builder()
                .uri("/v1/export-file/export:missing/csv")
                .body(Body::empty())
                .expect("export file req"),
        )
        .await
        .expect("export file resp");
    assert_eq!(
        export_file_resp.status(),
        StatusCode::SERVICE_UNAVAILABLE,
        "expected 503 on overload"
    );
    assert_eq!(
        metrics.overload_rejections.load(Ordering::Relaxed),
        3,
        "expected 3 overload rejections"
    );
}

#[tokio::test]
async fn unknown_v1_route_returns_json_not_found_error() {
    let config = test_config();
    let app = build_router(config.max_body_bytes, &config, AppState::new(&config));
    let response = app
        .oneshot(
            Request::builder()
                .uri("/v1/nonexistent")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "unknown API route must return 404"
    );
    let body = body_json(response).await;
    assert!(
        body["error"].is_string(),
        "unknown API route must return structured JSON error: {body}"
    );
}

#[test]
fn apply_request_enables_formula_for_each_halogen_state_individually() {
    use lotus_explore_core::api::dto::ApiElementState;

    let base: SearchRequest = serde_json::from_str(r#"{"taxon":"*"}"#).expect("base req");
    assert!(!apply_request(&base).expect("valid").formula_enabled);

    for (f, cl, br, i) in [
        (Some(ApiElementState::Required), None, None, None),
        (None, Some(ApiElementState::Required), None, None),
        (None, None, Some(ApiElementState::Required), None),
        (None, None, None, Some(ApiElementState::Required)),
    ] {
        let mut req: SearchRequest = serde_json::from_str(r#"{"taxon":"*"}"#).expect("req");
        req.f_state = f;
        req.cl_state = cl;
        req.br_state = br;
        req.i_state = i;
        let criteria = apply_request(&req).expect("valid halogen request");
        assert!(criteria.formula_enabled);
    }
}

#[tokio::test]
async fn resolve_taxon_qid_cached_caches_non_empty_keys_only() {
    let state = AppState::new(&test_config());
    let prune_after = *state
        .taxon_cache_prune_after
        .lock()
        .expect("taxon prune timestamp lock");
    assert!(
        prune_after > std::time::Instant::now(),
        "initial cache prune deadline must be in the future"
    );

    let wildcard = resolve_taxon_qid_cached(&state, "*".to_string())
        .await
        .expect("wildcard resolves offline");
    assert_eq!(wildcard, (Some("*".to_string()), None));
    assert_eq!(
        taxon_cache_get(&state, "*"),
        Some((Some("*".to_string()), None))
    );

    let blank = resolve_taxon_qid_cached(&state, "   ".to_string())
        .await
        .expect("blank resolves offline");
    assert_eq!(blank, (None, None));
    assert_eq!(taxon_cache_get(&state, ""), None);
}

#[tokio::test]
async fn resolve_taxon_with_and_inputs_map_non_not_found_parse_errors_to_bad_gateway() {
    #[derive(Clone)]
    struct NonUtf8Http;

    struct NonUtf8Response;

    impl lotus_search::HttpResponse for NonUtf8Response {
        fn status(&self) -> u16 {
            200
        }

        fn bytes(
            self,
        ) -> impl std::future::Future<
            Output = Result<lotus_search::ResponseBody, lotus_search::FetchError>,
        > {
            std::future::ready(Ok(lotus_search::ResponseBody::from_static(b"\xff\xfe")))
        }

        fn text(
            self,
        ) -> impl std::future::Future<Output = Result<String, lotus_search::FetchError>> {
            std::future::ready(Err(lotus_search::FetchError::Parse("non-utf8".into())))
        }
    }

    impl lotus_search::Http for NonUtf8Http {
        type Response = NonUtf8Response;

        fn post(
            &self,
            _endpoint: &str,
            _accept: &str,
            _body: String,
        ) -> impl std::future::Future<Output = Result<Self::Response, lotus_search::FetchError>>
        {
            std::future::ready(Ok(NonUtf8Response))
        }

        fn get(
            &self,
            _url: &str,
            _accept: &str,
        ) -> impl std::future::Future<Output = Result<Self::Response, lotus_search::FetchError>>
        {
            std::future::ready(Ok(NonUtf8Response))
        }
    }

    let http = NonUtf8Http;
    let taxon_err = resolve_taxon_with(&http, "Gentiana lutea")
        .await
        .expect_err("non-UTF-8 taxon response must fail");
    assert_eq!(taxon_err.status, StatusCode::BAD_GATEWAY);

    let doi_criteria = lotus_model::SearchCriteria {
        taxon: "*".into(),
        reference: "10.1234/test".into(),
        ..lotus_model::SearchCriteria::up_to_year(crate::clock::current_year())
    };
    let ref_err = resolve_search_inputs_with(&http, &doi_criteria)
        .await
        .expect_err("non-UTF-8 reference response must fail");
    assert_eq!(ref_err.status, StatusCode::BAD_GATEWAY);

    let qid_criteria = lotus_model::SearchCriteria {
        taxon: "*".into(),
        reference: "Q23118".into(),
        ..lotus_model::SearchCriteria::up_to_year(crate::clock::current_year())
    };
    let state = AppState::new(&test_config());
    let prune_after = *state
        .taxon_cache_prune_after
        .lock()
        .expect("taxon prune timestamp lock");
    assert!(
        prune_after > std::time::Instant::now(),
        "initial cache prune deadline must be in the future"
    );
    let resolved = resolve_search_inputs(&state, &qid_criteria)
        .await
        .expect("QID reference resolves without HTTP");
    assert_eq!(resolved.reference_qid.as_deref(), Some("Q23118"));
}

#[test]
fn inflight_guard_finish_and_drop_respect_active_followers_and_stale_cells() {
    use std::sync::Arc;

    let state = AppState::new(&test_config());
    let prune_after = *state
        .taxon_cache_prune_after
        .lock()
        .expect("taxon prune timestamp lock");
    assert!(
        prune_after > std::time::Instant::now(),
        "initial cache prune deadline must be in the future"
    );

    // 1. `finish()` removes the entry even while a follower still holds a guard.
    let g1 = search_inflight_guard(&state, "k1").expect("leader");
    let g2 = search_inflight_guard(&state, "k1").expect("follower");
    assert!(g1.is_leader());
    assert!(!g2.is_leader());
    g1.finish();

    let g3 = search_inflight_guard(&state, "k1").expect("new leader after finish");
    assert!(g3.is_leader());
    assert!(!Arc::ptr_eq(g3.cell(), g2.cell()));
    // Dropping stale follower `g2` must not remove `g3`'s newer cell.
    drop(g2);
    let g4 = search_inflight_guard(&state, "k1").expect("follower of g3");
    assert!(!g4.is_leader());
    assert!(Arc::ptr_eq(g4.cell(), g3.cell()));
    drop(g4);
    g3.finish();

    // 2. Dropping a leader without `finish()` keeps the cell while another guard holds it.
    let d1 = search_inflight_guard(&state, "k2").expect("leader d1");
    let d2 = search_inflight_guard(&state, "k2").expect("follower d2");
    drop(d1);
    let d3 = search_inflight_guard(&state, "k2").expect("coalesced d3");
    assert!(!d3.is_leader());
    assert!(Arc::ptr_eq(d3.cell(), d2.cell()));
}

#[test]
fn a_search_response_too_large_to_pin_is_not_cached() {
    use crate::dto::{SearchResponse, SearchStats};
    use crate::state::{MAX_CACHED_SEARCH_ROWS, search_cache_get, search_cache_put};
    use lotus_explore_core::api::dto::RowDto;
    use lotus_model::DatasetStats;

    let state = AppState::new(&test_config());
    let row = RowDto {
        compound_qid: "Q1".into(),
        name: String::new(),
        inchikey: None,
        smiles: None,
        mass: None,
        formula: None,
        taxon_qid: "Q2".into(),
        taxon_name: String::new(),
        reference_qid: "Q3".into(),
        ref_title: None,
        ref_doi: None,
        pub_year: None,
        statement: None,
    };
    let response = |n: usize| {
        std::sync::Arc::new(SearchResponse {
            resolved_taxon_qid: None,
            warning: None,
            query: format!("rows={n}"),
            rows: vec![row.clone(); n],
            total_matches: n,
            stats: SearchStats::from(DatasetStats::default()),
        })
    };
    search_cache_put(&state, "small".into(), response(MAX_CACHED_SEARCH_ROWS));
    search_cache_put(&state, "large".into(), response(MAX_CACHED_SEARCH_ROWS + 1));
    assert!(
        search_cache_get(&state, "small").is_some(),
        "a response at the ceiling is cached"
    );
    assert!(
        search_cache_get(&state, "large").is_none(),
        "a response above the ceiling must not be pinned in memory"
    );
}
