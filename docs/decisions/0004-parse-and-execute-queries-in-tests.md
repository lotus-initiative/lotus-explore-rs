# 0004: Parse and Execute Generated Queries in Tests

Supersedes [0001](0001-offline-sparql-verification.md).

## Context

ADR 0001 kept SPARQL verification to structural checks on query text, to
keep a SPARQL engine out of the workspace's dependencies. In practice the
text checks pinned what a query *said*, and two classes of fault got through:

- a rewrite that produced invalid SPARQL (an unbalanced brace, or a `BIND` to
  a variable already in scope) still passed every `contains` check;
- a rewrite that was valid but answered something else. The WDQS fallback
  routed every reference's metadata to the scholarly graph and inner-joined
  it there, which silently dropped books, theses and database references. No
  test could notice this, because none ran a query.

The objection in 0001 was dependency weight in crates that must stay
`wasm32`-clean. That objection holds for a runtime dependency. It does not
hold for a dev-dependency, which never reaches the browser bundle.

## Decision

Keep building queries as strings at runtime. In `lotus-query`'s tests:

1. **Parse** every built query, and every WDQS fallback rewrite of it, with
   `spargebra` (`tests/sparql_grammar.rs`).
2. **Execute** them with `oxigraph`'s in-memory store over a hand-built
   Wikidata fixture, `tests/fixtures/wikidata-mini.ttl`, and assert result
   *sets* (`tests/fixture_answers.rs`). The fixture has one case on each side
   of every rule: a descendant and a synonym included; an unrelated taxon, a
   deprecated statement, an unreferenced one and one cited without `P248`
   excluded; one statement with two references.
3. **Execute the fallback across the split.** The scholarly article's
   metadata lives in a second graph, served to the rewritten query through a
   custom `SERVICE` handler. The fallback must answer what the single-graph
   QLever query answers.

Both crates are dev-dependencies only, so `cargo build` and the `wasm32`
bundle are unchanged.

## Consequences

- A test now fails when a rewrite changes an answer, not only when it
  changes text. A mutation check confirmed this: making the deprecated
  statement normal fails three tests, and removing the `SERVICE` handler
  fails the fallback test.
- The fixture is small by design. It shows that a query's logic is right on
  the cases it encodes. It does not show that Wikidata contains what we
  think, or that QLever runs the query in time. The weekly live-contract job
  covers that.
- `oxigraph` evaluates standard SPARQL 1.1. QLever-specific behaviour, such
  as text search or its 429-on-timeout and truncation notice, stays covered by
  the transport tests in `lotus-search`.
- The lockfile pins `spareval`'s `sha1` to 0.11. That keeps the `digest`
  version it shares with `sha2` consistent; with `sha1` at 0.10 it does not
  compile.

## Alternatives Rejected

- **A typed SPARQL IR in place of string builders.** It would remove the
  substring rewrites at the root, but it means porting every builder and
  rewrite at once. Parsing and executing in tests catches the faults the IR
  would prevent, at a fraction of the change, and leaves the IR open as a
  later refactor that these tests would then protect.
- **Live endpoints in blocking CI.** Still rejected, for 0001's reasons: rate
  limits, 30 s timeouts, and load on shared academic infrastructure.
