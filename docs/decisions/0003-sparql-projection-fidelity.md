# 0003: Dual SMILES Projection and `RowExporter` SPARQL JSON Dialect

## Context

1. Result queries project both `compound_smiles_conn` (`P233`) and `compound_smiles_iso` (`P2017`). Roughly 67% of rows carry both, and `CsvColumnarReader` prefers `compound_smiles_iso` for display. However, coalescing both columns in SPARQL changes the multiplicity of rows produced by the `OPTIONAL` `P233`/`P2017` joins: on `Q21754`, coalescing collapses `32,160` rows to `31,024`, silently dropping distinct connection-table SMILES variants where `P2017` is absent.
2. `RowExporter` (`crates/lotus-query/src/export/mod.rs`) serializes `ColumnarResultSet` in a SPARQL-Results-JSON-shaped envelope (`{"head":{"vars":[...]},"results":{"bindings":[...]}}`), emitting all binding values as `"type": "literal"` bare strings/QIDs rather than full Wikidata IRIs (`"type": "uri"`), matching existing golden tests and client expectations.

## Decision

1. Keep both `compound_smiles_conn` and `compound_smiles_iso` projected in the 15-column `SELECT` so every distinct structure string is preserved and each row records which property its SMILES was read from (`smiles_isomeric`).
2. Preserve `RowExporter`'s existing bare-literal SPARQL-JSON wire output for compatibility, and document its exact dialect (bare QIDs/strings as `"type": "literal"`, no `"type": "uri"` IRI expansion or XSD datatypes) rather than claiming drop-in equivalence with endpoint responses.

## Consequences

- Full row fidelity is preserved without an unapproved product change to merge distinct SMILES variants.
- `RowExporter` JSON golden outputs remain unchanged, while callers and documentation accurately reflect the wire schema.

## Alternatives Rejected

- **Coalescing `P2017`/`P233` in SPARQL:** Rejected because it silently alters result row cardinality (`-1,136` rows on `Q21754`).
- **Changing `RowExporter` JSON bindings to `"type": "uri"`:** Rejected without explicit consumer migration because it changes golden export outputs.
