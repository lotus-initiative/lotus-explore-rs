# lotus-web-assets

Host-only helper binaries for building, packaging, and health-checking the
LOTUS Explorer web client:

- `fetch-assets` (behind the default `fetch` feature): downloads and atomically
  stages Ketcher, RDKit, and Citation.js into `apps/lotus-explore-rs/public/assets/`.
- `inject-wasm-preload` (dependency-free with `--no-default-features`): injects
  a `<link rel="preload" as="fetch" type="application/wasm">` tag for the
  content-hashed wasm module into the built `index.html`.
- `lotus-healthcheck` (dependency-free with `--no-default-features`): static
  HTTP/1.0 health probe used by the distroless container `HEALTHCHECK`.

See the [root README](../../README.md) for the workspace layout.
