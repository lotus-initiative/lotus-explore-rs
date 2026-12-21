// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![doc = include_str!("../README.md")]
#![allow(
    unreachable_pub,
    reason = "binary crate; `pub` items only cross internal module boundaries"
)]

//! Native HTTP API and static SPA host for the LOTUS Explorer.

mod cache_key;
mod clock;
mod config;
mod dto;
mod errors;
mod export_urls;
mod handlers;
mod logging;
mod query_logic;
mod services;
mod state;

#[cfg(test)]
mod characterization_tests;
#[cfg(test)]
mod tests;

use axum::{
    Json, Router,
    body::Body,
    extract::DefaultBodyLimit,
    http::{HeaderName, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::Response,
    routing::{any, get, get_service, post},
};
use tower_http::{
    compression::{
        CompressionLayer,
        predicate::{DefaultPredicate, NotForContentType, Predicate as _},
    },
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    services::{ServeDir, ServeFile},
};
use utoipa::OpenApi;

use crate::{
    config::{AppConfig, build_cors_layer},
    dto::{ExportUrlResponse, HealthResponse, SearchRequest, SearchResponse, SearchStats},
    errors::ErrorResponse,
    handlers::{export_file, export_urls, health, metrics, search},
    state::AppState,
};
use lotus_explore_core::api::dto::{ApiElementState, ApiSmilesSearchType, RowDto};

const X_REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

#[derive(OpenApi)]
#[openapi(
    paths(
        handlers::health,
        handlers::metrics,
        handlers::search,
        handlers::export_urls,
        handlers::export_file
    ),
    components(
        schemas(
            HealthResponse,
            SearchRequest,
            SearchResponse,
            SearchStats,
            RowDto,
            ExportUrlResponse,
            ErrorResponse,
            ApiSmilesSearchType,
            ApiElementState
        )
    ),
    tags((name = "lotus-explore-rs", description = "LOTUS explorer programmatic API"))
)]
struct ApiDoc;

async fn api_not_found() -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::NOT_FOUND,
        Json(ErrorResponse {
            error: "API route not found".to_owned(),
        }),
    )
}

async fn openapi_json() -> (
    [(axum::http::HeaderName, &'static str); 1],
    axum::body::Bytes,
) {
    static OPENAPI_BYTES: std::sync::LazyLock<axum::body::Bytes> = std::sync::LazyLock::new(|| {
        axum::body::Bytes::from(serde_json::to_vec(&ApiDoc::openapi()).unwrap_or_default())
    });
    (
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        OPENAPI_BYTES.clone(),
    )
}

fn build_router(max_body_bytes: usize, config: &AppConfig, state: AppState) -> Router {
    let mut router = Router::new()
        .route("/health", get(health))
        .route("/metrics", get(metrics))
        .route("/openapi.json", get(openapi_json))
        .route("/v1/search", post(search))
        .route("/v1/export-url", post(export_urls))
        .route("/v1/export-file/{cache_key}/{format}", get(export_file))
        .route("/v1/{*path}", any(api_not_found))
        .with_state(state)
        .layer(DefaultBodyLimit::max(max_body_bytes));

    if let Some(public_dir) = &config.public_dir {
        let route_index = |route: &str| {
            let candidate = public_dir.join(route).join("index.html");
            let file = if candidate.exists() {
                candidate
            } else {
                public_dir.join("index.html")
            };
            get_service(ServeFile::new(file).precompressed_br())
        };
        router = router
            .route("/search", route_index("search"))
            .route("/network", route_index("network"))
            .route("/curation", route_index("curation"))
            .route("/draw", route_index("draw"))
            .route("/faq", route_index("faq"))
            .fallback_service(
                ServeDir::new(public_dir)
                    .precompressed_br()
                    .not_found_service(ServeFile::new(public_dir.join("404.html"))),
            );
    }

    router
        .layer(middleware::from_fn(log_request))
        .layer(PropagateRequestIdLayer::new(X_REQUEST_ID))
        .layer(SetRequestIdLayer::new(X_REQUEST_ID, MakeRequestUuid))
        .layer(
            CompressionLayer::new().compress_when(
                DefaultPredicate::new().and(NotForContentType::new("application/gzip")),
            ),
        )
        .layer(build_cors_layer(config))
        .layer(middleware::from_fn(add_security_headers))
}

async fn log_request(req: axum::http::Request<Body>, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_owned();
    let request_id = req
        .headers()
        .get(X_REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-")
        .to_owned();
    let started = std::time::Instant::now();
    let response = next.run(req).await;
    let status = response.status().as_u16();
    let elapsed_ms = started.elapsed().as_millis();
    if response.status().is_server_error() {
        log::warn!(
            "event=http method={method} path={path} status={status} elapsed_ms={elapsed_ms} request_id={request_id}"
        );
    } else {
        log::info!(
            "event=http method={method} path={path} status={status} elapsed_ms={elapsed_ms} request_id={request_id}"
        );
    }
    response
}

async fn add_security_headers(req: axum::http::Request<Body>, next: Next) -> Response {
    let mut response = next.run(req).await;
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    logging::init();

    let config = config::AppConfig::from_env()?;
    let state = state::AppState::try_new(&config)?;
    let app = build_router(config.max_body_bytes, &config, state);

    let addr = config.bind_addr()?;
    log::info!(
        "lotus-server listening on http://{addr} timeout_ms={} max_concurrency={} max_body_bytes={}",
        config.request_timeout.as_millis(),
        config.max_concurrency,
        config.max_body_bytes,
    );

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                let _ = signal.recv().await;
            }
            Err(err) => {
                log::error!("failed to install SIGTERM handler: {err}");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => { log::info!("event=shutdown signal=ctrl_c"); },
        () = terminate => { log::info!("event=shutdown signal=terminate"); },
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    run().await
}
