# 0002: Single-Query Nomenclatural Subquery

## Context

Taxon searches expand a seed QID one link across the enabled nomenclatural relations (`P1420`/`P12763`, `P566`/`P12766`, `P1403`/`P12765`, `P694`/`P12764`), descend `wdt:P171*`, and then admit a taxon with an occurrence when it is a descendant or one such link away from one. Benchmarks against QLever on `Q21754` (*Gentianales*) showed:
- Interleaved single path `(wdt:P171*|SYN*)*` loses 79 distinct compounds (`11,008` vs `11,087`) and re-walks the nomenclatural links at every node of the tree.
- Pre-resolving the closure into an inlined `VALUES ?root { ... }` cuts server compute roughly in half (`4,860 ms` vs `9,716 ms`), but adds a network round trip, a new failure mode, and makes query construction time-dependent instead of a pure function of form inputs.

## Decision

Keep the single-query subquery form (`SELECT DISTINCT ?root` expansion, `?desc (wdt:P171*) ?root`, then `?t (SYN)? ?desc` over the taxa that have an occurrence) as the sole implementation, and omit speculative pre-resolved-closure and separate export-query builder variants.

## Consequences

- Every search query remains a pure, deterministic function of validated criteria and resolved seed QIDs, with no extra failure mode or empty-`VALUES` edge case.
- Broad clades incur the subquery join cost on QLever (~9.7 s vs ~4.9 s on `Q21754`) unless pre-resolution is later added as an explicit, fallback-safe pipeline step.

## Alternatives Rejected

- **Interleaved single property path:** Rejected for its cost and verified loss of 79 compounds on `Q21754`.
- **Inlined `VALUES` closure at query-build time:** Rejected for introducing a network dependency, cache-key coupling to closure state at time T, and dead speculative API surface.
