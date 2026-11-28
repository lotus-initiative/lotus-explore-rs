# PROGRESS

Baseline commit: `908ecec` (`main`, matching `origin/main`)

## 1. Goal and roadmap

### Goal

`lotus-explore-rs` is a linked open data explorer, bulk exporter, HTTP API server, and read-only curation auditor for the LOTUS compound–taxon–reference natural-products knowledge graph in Wikidata (`https://doi.org/10.7554/eLife.70780`), queried over SPARQL (`QLever` primary, `WDQS` fallback, IDSM Sachem for structure similarity and substructure search). It serves natural-products researchers, cheminformaticians, and Wikidata curators via three front ends (Dioxus WASM web app, `lotus` CLI, and native Axum OpenAPI server) backed by shared pure-domain crates (`lotus-model`, `lotus-query`, `lotus-curation`, `lotus-jsonld`) so every surface builds identical validated SPARQL queries, applies identical identifier and nomenclatural closure rules, and writes reproducible CSV, SPARQL JSON, Bioschemas JSON-LD, RDF Turtle, PubChem tree, Zenodo archive, and QuickStatements V1 artifacts.

### Scientific specification summary

- **Occurrence model:** Reified `p:P703` / `ps:P703` statement linking compound (`?compound`) to taxon (`?taxon`) with provenance `prov:wasDerivedFrom / pr:P248` (`?r`), excluding `wikibase:DeprecatedRank`.
- **Distinctness:** `n_entries` counts returned rows; `n_entries_unique` counts distinct `(compound, taxon, reference)` triples; `n_compounds`, `n_taxa`, and `n_references` count distinct entities per column (`lotus_model::DatasetStats`).
- **Chemical identifiers:** `InChIKey` (`P235`) in canonical 27-character `14-10-1` format (2-block prefixes rejected); case-sensitive `SMILES` routed to `wdt:P2017` when stereochemical marks (`@`, `/`, `\`) are present and `wdt:P233` otherwise; V2000/V3000 Molfile 3-line header blocks preserved verbatim without leading-line trimming; Hill-system formula (`P274`) bounded by `element_max::{C=512, H=1024, N=256, O=256, P=128, S=64}`.
- **Units and bounds:** Molecular mass (`P2067`) in daltons (`Da`, `U483261`) over finite `[0.0, 10000.0]`; publication year (`P577`) integer over `[1800, current_year]` (negative/BCE years formatted per `xsd:gYear` `-YYYY` in Turtle exports); Tanimoto similarity threshold strictly in finite `(0.0, 1.0]`.
- **Taxonomic nomenclature closure:** Wikidata ancestry (`P171*`) over seeds expanded by four independent bidirectional name-relation pairs: accepted name/synonyms (`P1420`/`P12763`), basionym (`P566`/`P12766`), original combination/protonym (`P1403`/`P12765`), and replacement name (`P694`/`P12764`), excluding hybrid parentage (`P1531`).
- **Endpoint semantics:** `QLever` 429 `"Operation timed out"`, `WDQS` 504 `gateway_timeout`/`backend_timeout`, and legacy `TimeoutException` map to non-retryable `FetchError::TimedOut`; Wikimedia REST Gateway `429` rate limits remain retryable and never receive `LOTUS_QLEVER_TOKEN`.

### Canonical domain glossary and module map

- **Glossary:** `Compound` (`CompoundEntry`, `compound_qid`), `Taxon` (`TaxonResolution`, `TaxonNomenclature`), `Reference` (`reference`, `ReferenceMatch`, uppercase bare DOI via `P356`), `Occurrence` (`occurrences_query`, `p:P703`), `SearchCriteria` (`validate_criteria`, `SearchCriteria::up_to_year(year)`), `MolecularMass` (`mass_min`/`mass_max`/`MASS_MAX` in Da), `TanimotoThreshold` (`structure_threshold`/`similarity_threshold`), `ColumnarResultSet`, `QuickStatementsBundle`.
- **Layer 1 — Pure domain (`wasm32`-checked, zero I/O, no clock):** `lotus-model`, `lotus-query`, `lotus-jsonld`.
- **Layer 2 — Application core (injectable `Http` / port traits, no UI):** `lotus-search`, `lotus-curation`, `lotus-explore-core`, `lotus-export`.
- **Layer 3 — Delivery adapters:** `lotus-cli` (`lotus`), `lotus-server` (Axum OpenAPI HTTP API), `lotus-web-assets` (host asset/healthcheck tools), `apps/lotus-explore-rs` (Dioxus WASM client).

### Roadmap (DRAFT — derived from repository goal and gap analysis)

| Milestone | Scope | Status | Dependencies |
| --- | --- | --- | --- |
| **M1 — Scientific & Cross-Surface Correctness Parity** | Eliminate divergences between CLI/server and web explorer on permit gating, wildcard-taxon exact queries, taxon resolution, and specification docs | in progress | None for `GAP-01`, `GAP-02`; `OQ-1` for `GAP-06`; `OQ-2` for `GAP-09` |
| **M2 — Architectural Purity & Layer Hygiene** | Remove native `tempfile` I/O from `lotus-explore-core` so its zero-I/O contract holds on both native and `wasm32` | done | None |
| **M3 — Reliable & Memory-Bounded Bulk Operations** | Atomic CLI file writes across all output commands and streaming `frozen.csv` output from `lotus export` | done | None |
| **M4 — Supply-Chain & Verification Hardening** | Pinned asset versions and SHA-256 verification in `lotus-web-assets`, SPARQL 1.1 grammar checking, local-QLever set-completeness audit | blocked | `OQ-3`, `OQ-4` |

---

## 2. Gap ledger

| ID | type | location | evidence | blocks | status | commit |
| --- | --- | --- | --- | --- | --- | --- |
| `GAP-01` | FINDING | `crates/lotus-server/src/handlers/prepare.rs`, `crates/lotus-search/src/search/resolve_structure.rs` | `prepare_query` acquires `upstream_permits` only when `structure_search == Exact` and not a compound QID, skipping permit gating on all `Substructure`/`Similarity` input lookups (`QID`, `InChIKey`, name, SMILES) inside `resolve_search_inputs` | M1 | done | `d54323e` |
| `GAP-02` | FINDING | `crates/lotus-explore-core/src/explore/service/build_query.rs`, `docs/QUERY_MATRIX.md` | `build_sparql_query` drops `taxon = "*"` to optional `P703` in `Exact` mode, diverging from `lotus-search` and web `Substructure`/`Similarity`; `docs/QUERY_MATRIX.md` lists 4 cells as `optional` that `crates/lotus-search/tests/matrix.rs` asserts `required` | M1 | done | `17a57ff` |
| `GAP-03` | DEBT-BLOCKER | `crates/lotus-explore-core/Cargo.toml`, `crates/lotus-explore-core/src/ports.rs` | Native-only `tempfile` dependency and native tempfile-spool port method violated the zero-I/O contract of `lotus-explore-core`; used only by `apps/lotus-explore-rs` | M2 | done | `fce0bdf` |
| `GAP-04` | MISSING | `crates/lotus-cli/src/{archive_cmd.rs,export_cmd.rs,curate/mod.rs}` | All four CLI output writers write directly in place via `std::fs::write` or `std::fs::File::create`, risking truncated files on failure (`.github/ai/PITFALLS.md` Known gap #3) | M3 | done | `69fb0fd` |
| `GAP-05` | MISSING | `crates/lotus-export/src/pipeline/mod.rs`, `crates/lotus-cli/src/export_cmd.rs` | `run_lotus_exporter` materializes the full `frozen.csv` payload in a heap `Vec<u8>` and `String` alongside all four entity tables even though `write_joined_rows` streams to `W: Write` (`.github/ai/PITFALLS.md` Known gap #1) | M3 | done | `5874c2c` |
| `GAP-06` | FINDING | `crates/lotus-search/src/search/resolve_taxon.rs`, `apps/lotus-explore-rs/src/features/explore/service/resolve_taxon/match_selection.rs` | `lotus-search` uses ASCII case-folding (`eq_ignore_ascii_case`) and `candidates.len() > 1` for ambiguity, whereas the web app uses Unicode case-folding, prefers `TaxonNameSource::Scientific`, and checks `exact > 1 \|\| (exact == 0 && matches.len() > 1)` | M1 | blocked (`OQ-1`) | — |
| `GAP-07` | MISSING | `crates/lotus-web-assets/src/fetch_assets/{vendor.rs,ketcher.rs}` | `fetch-assets` pulls RDKit, Ketcher, and Citation.js at `latest`/`main` without pinned default versions or SHA-256 verification (`.github/ai/PITFALLS.md` Known gap #2) | M4 | blocked (`OQ-3`) | — |
| `GAP-08` | MISSING | `crates/lotus-search/tests/matrix.rs`, `docs/QUERY_MATRIX.md` | Matrix tests check balanced braces/parens and scoped `^` rather than full SPARQL 1.1 grammar (`spargebra`); set completeness over live data is unverified against a local QLever instance | M4 | blocked (`OQ-4`) | — |
| `GAP-09` | DEBT-OTHER | `crates/lotus-search/src/search/resolve_structure.rs` | `resolve_inputs` executes a cutoff-1.0 IDSM lookup for raw SMILES even in `Substructure`/`Similarity` mode (pinned by 3 tests in `search_pipeline.rs`), unlike the web app's `passthrough_structure` | M1 | blocked (`OQ-2`) | — |
| `GAP-10` | DEBT-OTHER | `crates/lotus-export/src/pipeline/`, `docs/STRUCTURE-SEARCH.md` | Exact raw-SMILES searches use IDSM Tanimoto `1.0` instead of local `InChIKey` calculation; `lotus export` still indexes all four SPARQL entity tables in RAM | M3/M4 | open (`OQ-5`) | — |

---

## 3. Slice log

| Slice | Gap | Acceptance criteria | Tests added | Docs updated | Gates passed | Commit(s) |
| --- | --- | --- | --- | --- | --- | --- |
| Slice 1 | `GAP-01` | `lotus_search::inputs_require_lookup` matches `resolve_inputs` network behavior; `lotus-server` gates all upstream input lookups behind `upstream_permits` | `inputs_require_lookup_matches_resolve_inputs_network_calls` (72-case Cartesian matrix in `lotus-search`), `input_lookup_routes_shed_with_retry_after_when_upstream_slots_are_busy` (5 shed cases + exact QID bypass in `lotus-server`) | Docstrings on `inputs_require_lookup`, `PROGRESS.md` | `./mk check -p lotus-search`, `./mk check -p lotus-server`, `./mk test-fast -p lotus-search`, `./mk test-fast -p lotus-server`, `./mk mutants-diff --iterate` (11 caught, 1 unviable, 0 missed) | `d54323e` |
| Slice 2 | `GAP-02` | `build_sparql_query` matches `lotus-search` across all 12 matrix cells including `taxon = "*"` in `Exact` mode; `docs/QUERY_MATRIX.md` matches `matrix.rs` | `build_sparql_query_matches_lotus_search_across_the_matrix` (24 cross-surface exact SPARQL parity cases), updated `an_exact_search_filters_by_real_taxon_or_wildcard_and_keeps_empty_optional` | `docs/QUERY_MATRIX.md`, `PROGRESS.md` | `./mk check -p lotus-explore-core`, `./mk test-fast -p lotus-explore-core`, `./mk test-fast -p lotus-search`, `./mk test-fast -p lotus-explore-rs`, `./mk refquiem`, `./mk mutants-diff --iterate` (5 caught, 0 missed) | `17a57ff` |
| Slice 3 | `GAP-03` | `lotus-explore-core` drops `tempfile` dependency and `sparql_tempfile`; app-local `AppRepository` owns native spooling | `default_sparql_tempfile_spools_body_and_rewinds`, `default_sparql_tempfile_propagates_transport_error` in `apps/lotus-explore-rs/src/repositories/mod.rs` | Docstrings on `AppRepository`, `apps/lotus-explore-rs/docs/ARCHITECTURE.md`, `CONTRIBUTING.md`, `PROGRESS.md` | `./mk check`, `./mk local:boundary`, `./mk local:lint-wasm`, `./mk test-fast -p lotus-explore-core`, `./mk test-fast -p lotus-explore-rs`, `./mk refquiem`, `./mk mutants-diff --iterate` (0 surviving) | `fce0bdf` |
| Slice 4 | `GAP-04` | All CLI output files (`archive`, `export`, `export-pubchem-tree`, `curate --output`) write atomically via same-directory tempfiles | `parent_dir_for_handles_bare_and_nested_paths`, `write_bytes_atomic_creates_nested_dirs_and_writes_exact_bytes`, `write_bytes_atomic_overwrites_existing_file_without_temp_debris`, `write_with_atomic_preserves_existing_file_and_cleans_up_on_writer_error`, `curate_run_writes_output_file_atomically_in_nested_dir`, `write_pubchem_trees_writes_all_six_json_files_atomically` | `.github/ai/PITFALLS.md`, `docs/cli.md`, `PROGRESS.md` | `./mk check -p lotus-cli`, `./mk test-fast -p lotus-cli`, `./mk local:license-headers`, `./mk refquiem`, `./mk mutants-diff --iterate` (8 caught, 1 unviable, 0 missed) | `69fb0fd` |
| Slice 5 | `GAP-05` | `lotus-export` exposes streaming `run_lotus_exporter_to_writer`; `lotus export` streams `frozen.csv` to a same-directory tempfile | `run_lotus_exporter_to_writer_is_bit_identical_to_run_lotus_exporter`, `run_lotus_exporter_to_writer_propagates_write_errors`, `run_export_to_dir_streams_frozen_csv_and_metadata_atomically`, `run_export_to_dir_preserves_existing_files_and_cleans_up_on_fetch_error`, `lazy_atomic_writer_defers_dir_creation_until_first_write_and_flushes` | Docstrings on `run_lotus_exporter_to_writer` and `LazyAtomicWriter`, `docs/cli.md`, `.github/ai/PITFALLS.md`, `DEBT.md`, `PROGRESS.md` | `./mk check`, `./mk test`, `./mk local:lint-wasm`, `./mk refquiem`, `./mk ci`, `./mk mutants-diff` (36 caught, 2 unviable, 0 missed across `908ecec..HEAD`) | `5874c2c`, `9c96f4b` |

---

## 4. Metrics before -> after

| Metric | Baseline (`908ecec`) | After Slices 1–5 (`9c96f4b`) | Delta |
| --- | --- | --- | --- |
| Tracked files (`git ls-files`) | 793 | 796 | +3 (`PROGRESS.md`, `atomic_write.rs`, `atomic_write/tests.rs`) |
| `./mk check` real time | 7.15s | 4.22s | -2.93s (warm) |
| `./mk test` real time | 49.71s | 30.42s | -19.29s |
| Test count (`nextest` + doctests) | 1,945 + 8 | 1,961 + 8 | +16 nextest (+1 server route test) |
| TODO/FIXME/HACK/XXX count (`crates/`, `apps/`) | 0 | 0 | 0 |
| Production `unsafe` count | 0 | 0 | 0 |
| Non-test `#[allow(` count | 1 (`apps/lotus-explore-rs/build.rs:9`) | 1 (`apps/lotus-explore-rs/build.rs:9`) | 0 |
| Banned-vocabulary sweep hits | 0 | 0 | 0 |
| `lotus-explore-core` native `tempfile` dep | present | removed | eliminated |
| `mutants-diff` (`908ecec..HEAD`) | — | 38 tested: 36 caught, 2 unviable, 0 missed | 0 survivors |

---

## 5. Behavior changes

- **Slice 2 (`GAP-02`):** `lotus_explore_core::explore::service::build_query::build_sparql_query` with `SmilesSearchType::Exact` and `taxon = "*"` (with no reference filter) now passes `Some("*")` to `lotus_query::exact_compounds_query` (requiring at least one `p:P703` occurrence without a Biota `P171*` closure), instead of passing `None` (optional `p:P703`). This aligns the web explorer with `lotus-search` (CLI and HTTP API) and with `Substructure`/`Similarity` modes. Empty `taxon` (`""`) with empty `reference` remains optional.

---

## 6. API changes and migrations

- `lotus_search`: Added `pub fn inputs_require_lookup(criteria: &SearchCriteria) -> bool` (additive; no migration required).
- `lotus_explore_core`: Removed native `tempfile` dependency and native tempfile spooling from `LotusRepository` (only internal consumer `apps/lotus-explore-rs` migrated to `crate::repositories::AppRepository::sparql_tempfile`).
- `lotus_export`: Added `pub async fn run_lotus_exporter_to_writer` (additive; existing `run_lotus_exporter` delegates to it with identical output).

---

## 7. Open questions

1. **`OQ-1` (`GAP-06` — Taxon resolution divergence between `lotus-search` and web app):**
   - Options: (a) Move web `pick_best_match` (Unicode case-folding, `TaxonNameSource::Scientific` priority, `exact > 1 || (exact == 0 && matches.len() > 1)` ambiguity, and `TaxonNameSource::Common` notice) into `lotus-search` / `lotus-model`; (b) keep CLI/API behavior and restrict web app to `lotus-search`.
   - Recommendation: Option (a), aligning both front ends on Unicode case-folding, scientific-name priority, and explicit common-name notice while preserving `taxon_has_compounds_query` homonym disambiguation.
2. **`OQ-2` (`GAP-09` — Non-Exact raw-SMILES IDSM pre-lookup in `lotus-search`):**
   - Options: (a) Skip `structure_compound_lookup_query` in `lotus-search::resolve_inputs` when `structure_search != Exact` and `!names_a_compound(trimmed)` (matching web `passthrough_structure`); (b) keep the existing `resolve_inputs` behavior pinned by `search_pipeline.rs`.
   - Recommendation: Option (a) once maintainers approve updating the 3 scripted tests in `crates/lotus-search/tests/search_pipeline.rs` (`a_molfile_asked_for_as_similarity_runs_as_a_similarity_search`, `a_molfile_asked_for_as_substructure_still_runs_as_one`, `a_smiles_asked_for_as_similarity_keeps_its_cutoff`).
3. **`OQ-3` (`GAP-07` — Default pinning and SHA-256 verification in `lotus-web-assets`):**
   - Options: (a) Pin default RDKit/Ketcher/Citation.js versions and commit a SHA-256 checksum manifest verified on extract/write; (b) retain `latest`/`main` defaults and add optional checksum enforcement.
   - Recommendation: Option (a) with explicit version-bump override env vars.
4. **`OQ-4` (`GAP-08` — SPARQL grammar dependency and local QLever set-completeness audit):**
   - Options: (a) Add `spargebra` as a `dev-dependency` in `lotus-query`/`lotus-search` to parse generated queries against the SPARQL 1.1 grammar, plus an ignored local-QLever set-comparison test; (b) retain current structural checks.
   - Recommendation: Option (a), keeping `spargebra` strictly in `[dev-dependencies]` so the release WASM binary is unaffected.
5. **`OQ-5` (`GAP-10` — Exact raw-SMILES identity matching & disk-backed `lotus export` table join):**
   - Options: (a) Keep IDSM Tanimoto `1.0` for raw SMILES and in-memory 4-table join for `lotus export`; (b) add native/WASM InChIKey derivation for exact SMILES matching and external/SQLite merge-join for `lotus export`.
   - Recommendation: Defer until RDKit/InChI dependency footprint on WASM and memory targets for `lotus export` are decided.

---

## 8. Deliberately not done

- **Curation `run_second_pass` prefetch reuse (`apps/lotus-explore-rs/src/features/curation/page_controller.rs`):** Reusing the first pass's batch prefetch saves 3 bounded queries at the cost of threading run-state through the controller; left unchanged per `docs/QLEVER-POLITENESS.md`.
- **i18n static translation table refactoring (`apps/lotus-explore-rs/src/i18n/{en,fr,de,it}.rs`):** Flat static match tables are data rather than control-flow complexity; kept unchanged for translator grepability.
- **Unblocking `GAP-06`–`GAP-10` without maintainer confirmation:** Left in `Open questions` per non-negotiable correctness and stop conditions.

---

## 9. Residual risk and debt

- `lotus export` still indexes the four SPARQL dimension tables (`triplets`, `compounds`, `taxa`, `references`) in RAM before streaming `frozen.csv` (Slice 5 removes the extra full-file `frozen.csv` output buffer copy).
- Taxon resolution (`GAP-06`) and non-Exact raw-SMILES pre-lookup (`GAP-09`) remain subtly different between CLI/API and web app pending `OQ-1` and `OQ-2`.
- `lotus-web-assets` fetches unpinned third-party assets without SHA-256 verification pending `OQ-3`.
