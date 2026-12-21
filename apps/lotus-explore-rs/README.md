# lotus-explore-rs

[![AGPL-3.0
license](https://img.shields.io/badge/License-AGPL%203.0-blue.svg)](https://www.gnu.org/licenses/agpl-3.0.html)
[![CI](https://github.com/lotus-initiative/lotus-explore-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/lotus-initiative/lotus-explore-rs/actions/workflows/ci.yml)

`lotus-explore-rs` --- LOTUS Explorer.

A linked open data (LOD) explorer for the LOTUS compound-taxon-reference
knowledge graph from Wikidata, queried via SPARQL. Built on the `lotus-*` crates
under `crates/`, which the CLI and the tests share, and the QLever SPARQL
endpoint.

## Quick start

From the app directory:

```bash
cargo run -p lotus-web-assets --bin fetch-assets
dx serve --platform web --package lotus-explore-rs --locked
```

To also run the optional HTTP API server:

```bash
cargo run --locked -p lotus-server --bin lotus-server
```

Then open `http://localhost:8080/?api_base=http://127.0.0.1:8787`.

Without the server, the explorer falls back to direct QLever/SPARQL queries.

## Running the full stack (API + WASM client) in Docker

The included [`Dockerfile`](../../Dockerfile) builds both the API server and the
WASM web bundle (including Ketcher) in a multi-stage build. The runtime image
serves static files via the built-in `ServeDir` fallback.

```bash
# Build the image
docker build -t lotus-explore-rs .

# Run (serves API on :8787 and static files at /app/public)
docker run -p 8080:8787 lotus-explore-rs

# Open http://localhost:8080
```

Environment variables:

| Variable               | Default       | Description                                                          |
| ---------------------- | ------------- | -------------------------------------------------------------------- |
| `HOST`                 | `0.0.0.0`     | Bind address                                                         |
| `PORT`                 | `8787`        | Listen port                                                          |
| `PUBLIC_DIR`           | `/app/public` | Static files directory                                               |
| `LOTUS_API_BASE`       | _(none)_      | Optional `lotus-server` HTTP API base URL                            |
| `APP_ENV`              | `development` | Use `production` with `CORS_ALLOWED_ORIGINS`                         |
| `CORS_ALLOWED_ORIGINS` | _(none)_      | Comma-separated allowed origins (required when `APP_ENV=production`) |

## Architecture

See [`docs/ARCHITECTURE.md`](./docs/ARCHITECTURE.md) for the full architectural
overview, and [`../../docs/FRONTENDS.md`](../../docs/FRONTENDS.md) for how the
web, CLI and HTTP API front ends differ from each other.

## Development testing

```bash
./mk test   # nextest for every build, then the doctests
```

For production-sized local performance and Lighthouse checks, build the release
bundle first and serve that directory with any static file server:

```bash
cd apps/lotus-explore-rs
cargo run -p lotus-web-assets --bin fetch-assets
dx build --release --platform web --package lotus-explore-rs --locked \
  --debug-symbols=false --rustc-args=-Copt-level=z
cd ../..
cargo run -p lotus-web-assets --bin inject-wasm-preload
```

That writes the bundle to `target/dx/lotus-explore-rs/release/web/public`, which
is what the deploy publishes: 1.6 MiB raw / 527 KiB brotli, against the dev
server's 6.4 MiB. `./mk web-bytes` prints the current figure and refuses to run
against a stale bundle. `dx serve` intentionally serves the debug WASM bundle for
hot reload, which is why the two are not interchangeable for measurement.

## Setup: external assets

`fetch-assets` downloads ~115 MB of Ketcher, RDKit and the Scholia Citation.js
bundle into `public/assets/ketcher` (Ketcher) and `public/assets/vendor` (RDKit
and Citation.js). It must run before serving or deploying:

```bash
cd apps/lotus-explore-rs   # from repo root
cargo run -p lotus-web-assets --bin fetch-assets
```

It fetches the versions pinned in
`crates/lotus-web-assets/src/fetch_assets/pins.rs` and refuses any executable
file whose SHA-256 differs from the pinned digest. `KETCHER_VERSION`,
`RDKIT_VERSION`, `CITATION_JS_REF` and `KETCHER_URL` select another version or
mirror only together with `LOTUS_ALLOW_UNPINNED_ASSETS=1`, which fetches it
unverified and is meant for trying an upgrade locally; to upgrade, change the pin
and its digests in one commit. The curation bridges load the files on
demand. The static `index.html` owns early metadata, CSS and boot
discovery; `document_head::CurationScripts` adds the route-specific bridges.

`dx serve` and `dx build` generate and watch Tailwind automatically, so Node.js
and npm are not required.

## Citation

- Paper (DOI): <https://doi.org/10.7554/eLife.70780>
- BibTeX: [`public/docs/references.bib`](./public/docs/references.bib)

## Site metadata

`public/llms.txt`, `public/humans.txt`, `public/robots.txt`,
`public/sitemap.xml`, `public/site.webmanifest`, `public/_headers`,
`public/_redirects`, `public/.well-known/ai-catalog.json`,
`public/.well-known/agent-skills.json`, and `public/.well-known/security.txt`
are generated from [`metadata/site-metadata.json`](./metadata/site-metadata.json).

## Explorer ⇄ API integration

| Scenario                | `api_base` source                     | API used            |
| ----------------------- | ------------------------------------- | ------------------- |
| GitHub Pages (public)   | none                                  | ✗ direct SPARQL     |
| Local dev (default)     | none (unless configured)              | ✗ direct SPARQL     |
| Build-time              | `LOTUS_API_BASE` env var              | ✓                   |
| Runtime override        | `?api_base=…` query param, loopback hosts only | ✓          |

`api_base` must identify the LOTUS REST API. The runtime `?api_base=` override is
honoured only for `localhost`, `127.x.x.x` and `[::1]`, so a link cannot point the
published site at a third-party data source; a remote API is set at build time with
`LOTUS_API_BASE`; QLever/Wikidata SPARQL URLs are
ignored and the explorer uses its direct SPARQL path instead.

## URL automation

The client uses typed routes:

- `/` and `/search` --- Explore (the search form)
- `/network` --- Network graph
- `/curation` --- Curation
- `/draw` --- Structure editor
- `/faq` --- FAQ and user guide

URL-driven execution and exports:

- `?execute=true` --- run query on load
- `?download=true&format=csv` --- download CSV
- `?download=true&format=json` --- download SPARQL Results JSON
- `?download=true&format=ttl` --- download RDF (Turtle). `format=rdf` still works, for links made before the rename.

When both `download` and `execute` are present, `download` takes priority.

`/network` combines the search query parameters (with `execute=true` when results are active) and visualization state:

- `?projection=compound_taxon|compound_reference|taxon_reference|tripartite` --- active entity projection (omitted when `auto`)
- `?mode=2d` --- 2D view mode (omitted for default 3D)
- `?paused=true` --- pause layout motion
- `?max_nodes=<n>` --- overview node cap (up to `50000`, omitted for default `5000`)
- `?focus=<kind>-Q<id>` --- 1-hop ego neighborhood center (`compound-Q121802`, `taxon-Q158572`, `reference-Q...`)
- `?max_neighbors=<n>` --- ego neighbor cap when `focus` is set (up to `10000`, omitted for default `500`)
- `?selected=<kind>-Q<id>` --- selected node in the inspector (omitted when equal to `focus`)

## Archive

A frozen version is archived on Zenodo: <https://doi.org/10.5281/zenodo.5794106>

## License

`AGPL-3.0-only` --- see [`LICENSE`](https://www.gnu.org/licenses/agpl-3.0.html)
for details.
