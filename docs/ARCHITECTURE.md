# Architecture

The repository is structured around a strict one-way dependency rule across three layers:

1. **Pure Domain** (`wasm32`-checked, zero I/O, no clock, no async runtime)
2. **Application / Use-Case Services** (injectable `Http` transport or synchronous framework-free state; no UI framework)
3. **Adapters / Delivery Front Ends** (Dioxus web client, native Axum HTTP API server, `lotus` CLI, build/deploy host tools)

This layering prevents the same query, validation, or curation logic from being implemented independently per front end, and allows every domain rule to be verified offline.

---

## Domain Glossary

One canonical term per concept across crates, CLI flags, UI, and tests:

| Term | Canonical symbol(s) | Meaning |
| --- | --- | --- |
| **Compound** | `CompoundEntry`, `compound_qid` | A chemical entity in Wikidata carrying `InChIKey` (`P235`), canonical/isomeric SMILES (`P233`/`P2017`), formula (`P274`), or exact mass (`P2067`). |
| **Taxon** | `TaxonResolution`, `TaxonNomenclature` | A biological taxon (`Q…`) matched by QID, scientific name (`P225`), or common name (`P1843`), optionally expanded across accepted/basionym/protonym/replacement links. |
| **Reference** | `reference_by_doi_query`, `reference_by_qid_query`, `resolve_reference` | A scholarly article (`Q…` or upper-cased bare DOI via `P356`) grounding a compound–taxon occurrence (`prov:wasDerivedFrom`). |
| **Occurrence** | `occurrences_query`, `p:P703` | A reified Wikidata statement linking a compound to a reporting taxon (`P703`) and its reference provenance. |
| **Search criteria** | `SearchCriteria`, `validate_criteria` | Validated filter state (taxon, structure, reference, mass, year, molecular formula, halogens); constructed via `SearchCriteria::up_to_year(year)`. |
| **Execution query** | `build_execution_query_with`, `with_filters` | The 15-column `SELECT` SPARQL string emitted after input resolution and server-side filter splicing. |
| **Columnar result set** | `ColumnarResultSet`, `CsvColumnarReader` | Deduplicated per-entity dictionaries plus flat occurrence edge arrays, streamed in chunks from `QLever` or `WDQS`. |
| **Export** | `ExportFormat`, `RowExporter` | Serialization of search results or full-graph tables to CSV, SPARQL JSON, or RDF Turtle (`gzip`-optional on native API). |
| **Curation row** | `CurationInputRow`, `CurationResultRow`, `parse_tabular` | A candidate `(name, smiles, taxon, doi)` batch record ingested from TSV/CSV and reconciled against Wikidata into `QuickStatementsBundle` blocks. |
| **Endpoint** | `Endpoint`, `Service`, `SparqlEndpoint` | Upstream SPARQL target (`Qlever` primary at `QLEVER_WIKIDATA`, `Wdqs` fallback across `WDQS_WIKIDATA` / `WDQS_SCHOLARLY`). |

---

## Crate Map & One-Line Responsibilities

### 11 Workspace Crates (Three Layers)

| Crate | Layer | One-line responsibility | Workspace dependencies |
| --- | --- | --- | --- |
| [`lotus-model`](../crates/lotus-model/README.md) | Pure Domain | Core LOTUS vocabulary, identifier normalization, search criteria, columnar store, and filters | *(none)* |
| [`lotus-query`](../crates/lotus-query/README.md) | Pure Domain | Pure SPARQL query builders, query rewriters and inspection (`needs_split_occurrences`, `is_unnarrowed_query`), streaming CSV/JSON fold, and row exporters | `lotus-model` |
| [`lotus-jsonld`](../crates/lotus-jsonld/README.md) | Pure Domain | Bioschemas JSON-LD, CodeMeta (`codemeta.json`), and `CITATION.cff` generation | `lotus-model` |
| [`lotus-search`](../crates/lotus-search/README.md) | Application | Transport-abstracted SPARQL execution, retry/fallback, and input resolution | `lotus-model`, `lotus-query` |
| [`lotus-curation`](../crates/lotus-curation/README.md) | Application | Curation TSV/CSV ingestion (`parse_tabular`), Wikidata reconciliation queries, and QuickStatements V1 bundling | `lotus-model`, `lotus-search` |
| [`lotus-explore-core`](../crates/lotus-explore-core/README.md) | Application | Framework-free explorer state machine, URL codec, client filter/sort, graph projection, and API DTOs | `lotus-model`, `lotus-query`, `lotus-search`, `lotus-jsonld` |
| [`lotus-export`](../crates/lotus-export/README.md) | Application | Full-graph bulk ETL pipelines (frozen CSV export, PubChem trees, Zenodo archive) over injectable `Http` | `lotus-model`, `lotus-query`, `lotus-search` |
| [`lotus-server`](../crates/lotus-server/README.md) | Adapter | Native Axum OpenAPI HTTP server binary (`/v1/*`, `/health`, `/metrics`, static SPA hosting) | `lotus-model`, `lotus-query`, `lotus-search` (`reqwest`), `lotus-explore-core` (`openapi`) |
| [`lotus-cli`](../crates/lotus-cli/README.md) | Adapter | The `lotus` terminal binary (`search`, `curate`, `export`, `export-pubchem-tree`, `archive`) | `lotus-model`, `lotus-query`, `lotus-search` (`reqwest`), `lotus-curation`, `lotus-jsonld`, `lotus-export` |
| [`apps/lotus-explore-rs`](../apps/lotus-explore-rs/README.md) | Adapter | Dioxus WASM web client and browser platform adapters | `lotus-model`, `lotus-query`, `lotus-search` (`reqwest`), `lotus-curation`, `lotus-explore-core` |
| [`lotus-web-assets`](../crates/lotus-web-assets/README.md) | Adapter | Host-only build and container utilities (`fetch-assets`, `inject-wasm-preload`, `lotus-healthcheck`) | *(none)* |

---

## Layering & Boundary Rules (Mechanically Checked)

1. **Pure crates stay pure (`./mk check-wasm-pure`):**
   `lotus-model`, `lotus-query`, and `lotus-jsonld` have zero HTTP, clock, or async runtime dependencies and compile for `wasm32-unknown-unknown` in isolation. Because pure crates cannot read a clock, `SearchCriteria` has no `Default` — callers supply `year` via `SearchCriteria::up_to_year(year)`.
2. **Transformation is separate from transport (`./mk check-wasm-search`):**
   `lotus-query` turns criteria into SPARQL strings and parses CSV bytes into model types. `lotus-search` owns endpoint selection, retry, QLever→WDQS fallback, and resolution over the `Http` trait (tested offline against [`Scripted`](../crates/lotus-search/src/testing/mod.rs)). `[workspace.dependencies]` declares `lotus-search` with `default-features = false` so crates that only need the `Http` trait (`lotus-curation`, `lotus-explore-core`, `lotus-export`) never pull in `reqwest`/`tokio`, while adapter crates opt into `features = ["reqwest"]`.
3. **Application core contains no UI framework (`./mk boundary`):**
   `lotus-explore-core` (and `lotus-export`, `lotus-server`) must never depend on or reference `dioxus`.
4. **Error handling strategy:**
   Library crates and `lotus-server` expose typed `thiserror` error enums carrying structured context (`ValidationError`, `ParseError`, `FetchError`, `CurationError`, `RepositoryError`, etc.) rather than `String` or `anyhow::Error`. `anyhow` is used only at the `lotus-cli` binary edge.
5. **Concurrency & async strategy:**
   - **Pure domain:** synchronous, zero locks.
   - **Browser WASM:** single-threaded executor; `lotus-search` yields cooperatively to the browser event loop via `MessageChannel` (`yield_to_browser`) instead of `setTimeout(0)` to avoid Firefox background-tab throttling.
   - **Native server & CLI:** `tokio` multi-threaded runtime; server concurrency is bounded by explicit `tokio::sync::Semaphore` permits (separating client admission `max_concurrency` from polite upstream `upstream_concurrency`) and single-flight coalescing cells.
6. **Cargo hygiene:**
   `[workspace.dependencies]` and `[workspace.lints]` are the single sources of truth for versions, features (`default-features = false` where HTTP/runtime is optional), MSRV (`rust-version`), and strict clippy/rustdoc rules.

---

## End-to-End Request Lifecycle

When tracing a search result, count discrepancy, or export bug, follow the four stages below:

```text
1. Input resolution          taxon name/QID ──► TaxonResolution (QID + nomenclatural roots)
   (lotus-search / app)      structure box  ──► ResolvedStructure (compound QIDs + SMILES)
                             reference box  ──► reference QID (from DOI or QID)
                                      │
2. Base SPARQL construction           ▼
   (lotus-query::query)      One of 6 base 15-column SELECT shapes + with_filters(...)
                                      │
                    ┌─────────────────┴─────────────────┐
                    ▼                                   ▼
3a. CLI / API / WDQS fallback             3b. Browser & search_columnar split-stream
    limit_query(&base, limit)                 occurrences_query(&base)  [4 cols: c, t, taxon_name, r]
    + counts_query(&base)                     + dictionary_queries(...) [compound & ref metadata]
                    │                                   │
                    └─────────────────┬─────────────────┘
                                      ▼
4. Columnar store & views    CsvColumnarReader ──► ColumnarResultSet (crates/lotus-model/src/store/)
                                      ├──► Client filter/sort/virtual table (lotus-explore-core + app)
                                      └──► RowExporter CSV / SPARQL JSON / RDF Turtle (crates/lotus-query/src/export/)
```

### Stage 1: Input resolution (turning user text into Wikidata QIDs)

- **Taxon (`crates/lotus-query/src/query/probes.rs` + `crates/lotus-search/src/pipeline/`):**
  - Empty string `""` means *all compounds, including untaxonomised ones*.
  - Wildcard `"*"` means *all compounds with at least one taxon occurrence*.
  - A bare QID (`Q16521`) is used without a network lookup.
  - Otherwise `taxon_lookup_query` checks scientific names (`wdt:P225` exact index match), falling back to `taxon_common_name_lookup_query` (`p:P1843/ps:P1843` scan). See [`TAXON-SEARCH.md`](TAXON-SEARCH.md).
- **Structure / Compound (`crates/lotus-query/src/query/probes.rs` + `crates/lotus-search/src/pipeline/`):**
  - Dispatched by shape (`lotus-model`):
    1. QID (`Q18216`) -> `compound_by_qid_query` (web app) or direct QID seed (CLI).
    2. InChIKey (`BSYNRYMUTXBXSQ-UHFFFAOYSA-N`) -> `compound_inchikey_query` (`wdt:P235`).
    3. Plausible chemical name (`aspirin`) -> `compound_label_query` (`rdfs:label` across 16 language tags and deduplicated casing variants, guarded by `wdt:P235` and `SELECT DISTINCT`), then `compound_alias_query` (`skos:altLabel`).
    4. SMILES or V2000/V3000 molfile -> `structure_compound_lookup_query` (IDSM Sachem similarity at cutoff `1.0`).
  - See [`STRUCTURE-SEARCH.md`](STRUCTURE-SEARCH.md).
- **Reference (`reference_by_doi_query` / `reference_by_qid_query`):**
  - Uppercases DOIs (`wdt:P356`) and resolves them to a reference QID (`?r`).

### Stage 2: Base SPARQL construction (`crates/lotus-query/src/query/`)

Both `lotus_search::build_execution_query_with` and `lotus_explore_core::explore::service::build_query::build_sparql_query` produce one of **six base 15-column `SELECT` queries**:

| Base shape | Builder in `lotus-query` | Inner helper | Occurrence (`p:P703`) |
| --- | --- | --- | --- |
| Empty taxon (`""`), no structure | `all_compounds_including_untaxonomised_query` | `select.rs` (inline) | `OPTIONAL` |
| Wildcard taxon (`"*"`), no structure | `all_compounds_query` | `select.rs` (inline) | Required |
| Named taxon (`Q16521`), no structure | `compounds_by_taxon_query_with` | `taxon_closure_pattern` | Required |
| Exact compound seed (`Q18216`), optional taxon | `exact_compounds_query` | `SEEDED_OCCURRENCE_CHAIN` | `OPTIONAL` without taxon; Required with taxon |
| Structure search (Substructure / Similarity), no taxon | `structure_search_query_with(..., None, ...)` | `sachem_service_clause`, called once in a `SELECT DISTINCT` sub-select | `OPTIONAL` |
| Structure search (Substructure / Similarity), with taxon | `structure_search_query_with(..., Some(qid), ...)` | `sachem_service_clause` (once, in a sub-select), `taxon_closure_pattern` | Required |

Every base query embeds `COMPOUND_PROPS_BLOCK` and `REF_METADATA_BLOCK` near the outer `WHERE`, and `with_filters(&base, &criteria, year_max)` splices active server-side constraints before the closing `}`. See [`QUERY_MATRIX.md`](QUERY_MATRIX.md).

### Stage 3: Query rewrites and the two execution paths

`lotus-query` provides pure query rewriters and inspection helpers (`crates/lotus-query/src/query/transform.rs`: `needs_split_occurrences`, `is_unnarrowed_query`) on top of any base query:
1. **`occurrences_query(&base)`** — rewrites header to 4 columns (`compound`, `taxon`, `taxon_name`, `ref_qid`) and strips display metadata constants.
2. **`dictionary_queries(compound_qids, reference_qids)`** — builds `entity_dictionary_query`, `compound_dictionary_query`, and `reference_dictionary_query`.
3. **`counts_query(&base)`** — strips display metadata and wraps in `COUNT(*)` / `COUNT(DISTINCT ...)`.
4. **`construct_from_select(&base)` and `wdqs_fallback(&base)`** — builds `CONSTRUCT` graphs for RDF exports or moves `REF_METADATA_BLOCK` into the scholarly subgraph `SERVICE` clause for WDQS v2 fallback.

> **Important invariant:** Because `counts_query` and `occurrences_query` strip `COMPOUND_PROPS_BLOCK` and `REF_METADATA_BLOCK` by literal substring match, any variable used by a `FILTER` in `with_filters` must be bound outside those two constants (enforced by contract tests in `lotus-query`).

### Stage 4: Streaming fold into `ColumnarResultSet`, table views, and exports

- **`CsvColumnarReader` (`crates/lotus-query/src/parse/stream.rs`)** ingests either a 4-column occurrence stream + dictionary streams (`search_columnar` / browser path) or a 15-column CSV stream (WDQS fallback / fixtures).
- **`ColumnarResultSet` (`crates/lotus-model/src/store/`)** stores deduplicated per-entity arenas indexed by numeric QIDs plus a flat edge array.
- **Client-side filtering, sorting, and graph projection (`crates/lotus-explore-core`)** operate directly on `ColumnarResultSet` indices in memory.
- **Downloads (`crates/lotus-query/src/export/`)** stream `ColumnarResultSet` rows through `RowExporter` to CSV, SPARQL JSON, or RDF/Turtle.

---

## Testing

- Pure crates (`lotus-model`, `lotus-query`, `lotus-jsonld`) run offline with no runtime: string/fixture assertions and deterministic property tests.
- `lotus-search` and `lotus-curation` are tested offline through the `Http` trait using `lotus_search::testing::Scripted`.
- `lotus-cli` integration tests assert on `--explain` and verify `docs/cli.md` parity with `--help`.
- Server HTTP routes are tested in-process via `tower::ServiceExt` without binding live sockets.

## See also

- [`apps/lotus-explore-rs/docs/ARCHITECTURE.md`](../apps/lotus-explore-rs/docs/ARCHITECTURE.md) — web client internals and clock placement
- [`cli.md`](cli.md) — CLI reference
- [`TAXON-SEARCH.md`](TAXON-SEARCH.md) — taxon resolution and nomenclatural relationships
- [`STRUCTURE-SEARCH.md`](STRUCTURE-SEARCH.md) — compound identity and structure resolution
- [`QUERY_MATRIX.md`](QUERY_MATRIX.md) — argument combinations and generated queries
- [`SPARQL-VARIANTS.md`](SPARQL-VARIANTS.md) — measured SPARQL variants
