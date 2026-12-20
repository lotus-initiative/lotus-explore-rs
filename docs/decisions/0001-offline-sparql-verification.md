# 0001: Offline Structural SPARQL Verification

> Superseded by [0004](0004-parse-and-execute-queries-in-tests.md): queries are now parsed and executed in tests, with `spargebra` and `oxigraph` as dev-dependencies.

## Context

`lotus-query` generates SPARQL 1.1 queries across six base shapes, four nomenclatural closure relations, structure/taxon/reference lookups, and query rewrites (`counts_query`, `occurrences_query`, `wdqs_fallback`, `construct_from_select`). Validating these queries could either:
1. Embed a full Rust SPARQL parser crate (`spareval` or `oxigraph`),
2. Hit live QLever / WDQS endpoints in CI, or
3. Perform structural grammar checks (balanced braces/parens, scoped `^` property paths, clause placement) combined with scripted `Http` contract tests and periodic external audits against a local QLever instance.

## Decision

Keep offline structural verification and scripted `Http` contract tests in CI without adding `spareval` or `oxigraph` to workspace dependencies. Complete end-to-end set-completeness validation remains an external audit run against a local QLever instance rather than a CI gate.

## Consequences

- CI remains deterministic, offline, and free of public-endpoint rate limits or transient network failures.
- Adding a SPARQL parser dependency later remains an explicit, reversible choice if query complexity outgrows structural assertions.
- Structural contract tests cannot independently verify Wikidata graph completeness without an external SPARQL engine run.

## Alternatives Rejected

- **Live endpoint tests in CI:** Rejected because public QLever and WDQS endpoints enforce 30 s timeouts and rate limits, making CI flaky and loading shared academic infrastructure.
- **Adding `oxigraph` / `spareval` now:** Rejected to avoid dependency bloat and compile-time overhead in pure `wasm32`-checked crates when structural invariants and scripted fixtures already cover every query shape.
