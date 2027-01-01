# lotus-server

Native Axum `OpenAPI` HTTP API server and static SPA host for the LOTUS Explorer.

Exposes:

- `GET /health` and `GET /metrics` for runtime observability and Prometheus scraping
- `GET /openapi.json` `OpenAPI` 3 specification
- `POST /v1/search` for bounded, single-flight coalesced search execution
- `POST /v1/export-url` and `GET /v1/export-file/{cache_key}/{format}` for streaming downloads
- Optional precompressed static asset serving when `PUBLIC_DIR` is configured

```sh
cargo run --locked -p lotus-server --bin lotus-server
```

## Configuration

Each setting is an environment variable or the matching flag (`--default-limit` for
`DEFAULT_LIMIT`). Values outside the range are clamped.

| Variable | Default | Range | Meaning |
| --- | --- | --- | --- |
| `HOST` | `127.0.0.1` | | Bind address |
| `PORT` | `8787` | | Listen port |
| `DEFAULT_LIMIT` | `500` | 1–50000 | Rows returned when a search gives no limit |
| `REQUEST_TIMEOUT_MS` | `45000` | 1000–300000 | Request timeout |
| `MAX_CONCURRENCY` | `256` | 8–4096 | Requests this server handles at once |
| `UPSTREAM_CONCURRENCY` | `4` | 1–64 | Queries in flight to `QLever` at once |
| `MAX_BODY_BYTES` | `1048576` | 4 KiB–16 MiB | Largest accepted request body |
| `APP_ENV` | `development` | | `production` requires `CORS_ALLOWED_ORIGINS` |
| `CORS_ALLOWED_ORIGINS` | none | | Comma-separated allowed origins |
| `PUBLIC_DIR` | none | | Directory of static files to serve |

## License

AGPL-3.0-only.
