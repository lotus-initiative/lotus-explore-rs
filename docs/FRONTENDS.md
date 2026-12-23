# The three front ends

LOTUS ships one core and three ways to reach it. They are not three
implementations of the search: `lotus-model`, `lotus-query`, `lotus-search`,
`lotus-explore-core`, `lotus-export`, `lotus-curation`, and `lotus-jsonld` hold
all of the logic, and each front end is a thin shell over them. This document is
about what differs between them, and why.

| Front end | Crate                                  | Built by                                      | Talks to                 |
| --------- | -------------------------------------- | --------------------------------------------- | ------------------------ |
| Web       | `apps/lotus-explore-rs` (`dioxus/web`) | `dx build --platform web`                     | QLever / WDQS over HTTPS |
| CLI       | `crates/lotus-cli`                     | `cargo build -p lotus-cli`                    | QLever / WDQS over HTTPS |
| HTTP API  | `crates/lotus-server`                  | `cargo build -p lotus-server --bin lotus-server` | QLever / WDQS over HTTPS |

All three hit the same public endpoints, so a query that works in one works in
all three. The API exists so that bulk callers can cap a response and get an
export URL, which is why it is the one front end that sets a row limit of its
own. The endpoints are overridable with `LOTUS_QLEVER_ENDPOINT`,
`LOTUS_WDQS_ENDPOINT` and `LOTUS_WDQS_SCHOLARLY_ENDPOINT`.

## Shared rules

- **`lotus curate` never writes.** It is a read-only auditor: it looks up each
  entry in Wikidata, labels what is missing, and exits. There is no code path
  that submits a statement, and that is deliberate. See [`cli.md`](cli.md).
- **Licence.** Everything here is AGPL-3.0-only, including the docs.

## Web

```bash
./mk web-dev
```

That fetches the assets and starts the dev server, with the rustc flags that
make it usable: the dev bundle is dominated by debug info rather than code.
Running `dx serve` by hand does not, and the difference is 63.6 MiB of payload
against 6.4 MiB. `apps/lotus-explore-rs/docs/PERFORMANCE.md` has the measurements.

The commands underneath, if you want to run them directly:

```bash
cd apps/lotus-explore-rs
cargo run -p lotus-web-assets --bin fetch-assets   # fetches RDKit/Ketcher, ~115 MB
dx serve --platform web --package lotus-explore-rs --locked \
  --rustc-args="-Cdebuginfo=0 -Cstrip=debuginfo"
```

Optional API alongside it, from the repository root:

```bash
./mk web-dev-api
# then open http://localhost:8080/?api_base=http://127.0.0.1:8787
```

Without the server the explorer queries QLever and WDQS directly from the
browser.

Two things are specific to the web build:

- **The document is static HTML.** `index.html` is checked in and owns the early
  metadata and the inline boot script. That script creates the stylesheet link,
  so its address is right on a sub-path route, before the wasm module has booted;
  this is what stops the first paint from flashing an unstyled page.
- **Third-party scripts are named to the bundler.** `document_head` tags the
  RDKit loader through `asset!`, because `dx` bundles only what `asset!` names
  and a path assembled at runtime is invisible to it.

## CLI

```bash
cargo run -p lotus-cli -- search --help
cargo run -p lotus-cli -- curate --help
```

`lotus` is the same search and curation logic without a browser. It is the
fastest way to check a query, and the only front end that is easy to put in a
pipeline.

- Output is plain text by default, with `--format` for JSON, CSV and TSV.
- `lotus curate` audits a TSV or CSV table against Wikidata and reports per entry.
- `docs/cli.md` is the reference, and `crates/lotus-cli/tests/docs_in_sync.rs`
  fails if it drifts from `--help`.

## HTTP API

```bash
./mk web-dev-api
```

`lotus-server` serves the same search over HTTP with an OpenAPI description, and
can host the built web client from `PUBLIC_DIR`. Routes and configuration are in
[`crates/lotus-server/README.md`](../crates/lotus-server/README.md).

## When a fix belongs in more than one place

Search and curation behaviour belongs in the shared crates, not in the front
ends. If a change makes the web app show a different result, the fix belongs in
`lotus-query` or `lotus-search` and all three front ends get it. The front ends
differ in transport, in how they reach a file, and in what they do with the
answer --- not in what the answer is.

A front end that carries its own copy of the dispatch drifts, and its own tests
keep passing because they cannot see the other copy.
`crates/lotus-server/src/tests.rs` asserts that the API and the library build the
same query for the same request. **If you find yourself writing a query builder, a
taxon parser or a QID test inside a front end, that is the bug.**
