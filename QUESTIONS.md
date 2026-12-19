# Open Domain & Product Questions

Unresolved product or supply-chain policy decisions are collected here rather than scattered in code or documentation.

## OQ-1: Unconstrained Web Search Policy

- **Question:** Should an unconstrained web search (empty taxon field and no active mass, year, formula, structure, or reference filters) continue to issue an uncapped query for the entire ~2.99M-row LOTUS graph, or be capped / redirected to `*` / gated behind an explicit confirmation?
- **Options:**
  1. Keep uncapped full-graph query with explicit user confirmation before dispatch (the UI currently shows a warning notice, and `is_unnarrowed_query` detects unconstrained queries).
  2. Apply an explicit server-side `LIMIT` (matching the CLI/library `DEFAULT_ROW_LIMIT = 500` or `API_MAX_ROWS`), making browser and CLI row limits consistent at the cost of client-side filters seeing only the capped subset.
  3. Interpret an empty taxon box (when no other filters are set) as `*` (compounds with at least one taxon occurrence) or require at least one filter before searching.
- **Consequences:** Option 1 risks 30 s QLever timeouts (`429`) and multi-hundred-MB payloads (~873 MB CSV) on accidental empty searches; Option 2 makes client-side table counts/filters incomplete relative to the full graph; Option 3 alters the semantic distinction between untaxonomised (`""`) and taxonomised (`"*"`) compounds.
- **Recommendation:** Require explicit user confirmation (or an explicit `--allow-unbounded` / UI confirmation step) before dispatching an `is_unnarrowed_query` on the web path, keeping `""` semantically distinct from `"*"`.
- **Affected code path:** `crates/lotus-query/src/query/clause.rs` (`is_unnarrowed_query`), `crates/lotus-explore-core/src/table_budget.rs`, `crates/lotus-explore-core/src/explore/outcome.rs`, `apps/lotus-explore-rs/src/features/explore/service/fetch_results/no_limit_gate.rs`.
