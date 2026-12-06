# 0002: Single-Query Nomenclatural Subquery

## Context

Taxon searches expand a seed QID across enabled nomenclatural relations (`P1420`/`P12763`, `P566`/`P12766`, `P1403`/`P12765`, `P694`/`P12764`) before descending `wdt:P171*`. Benchmarks against QLever on `Q21754` (*Gentianales*) showed:
- Interleaved single path `(wdt:P171*|SYN*)*` loses 79 distinct compounds (`11,008` vs `11,087`) and is semantically wrong (matches synonyms of descendants).
- Pre-resolving the closure into an inlined `VALUES ?root { ... }` cuts server compute roughly in half (`4,860 ms` vs `9,716 ms`), but adds a network round trip, a new failure mode, and makes query construction time-dependent instead of a pure function of form inputs.

## Decision

Keep the two-step single-query subquery form (`SELECT DISTINCT ?root` expansion followed by `?t (wdt:P171*) ?root`) as the sole implementation, and remove the unused `compounds_by_taxon_query_with_resolved_closure` and `export_query` builders.

## Consequences

- Every search query remains a pure, deterministic function of validated criteria and resolved seed QIDs, with no extra failure mode or empty-`VALUES` edge case.
- Broad clades incur the subquery join cost on QLever (~9.7 s vs ~4.9 s on `Q21754`) unless pre-resolution is later added as an explicit, fallback-safe pipeline step.

## Alternatives Rejected

- **Interleaved single property path:** Rejected for incorrect semantics and verified loss of 79 compounds on `Q21754`.
- **Inlined `VALUES` closure at query-build time:** Rejected for introducing a network dependency, cache-key coupling to closure state at time T, and dead speculative API surface (`compounds_by_taxon_query_with_resolved_closure`).
