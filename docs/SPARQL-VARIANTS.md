# SPARQL variants: what was measured against the live endpoint

Measurements of alternative query forms for the search matrix, taken against
`QLever` (`https://qlever.dev/api/wikidata`). Everything here was run by hand and
recorded; **none of it is a test**, because a test that reaches a live endpoint
fails when the endpoint is busy.

The queries themselves come from `lotus search --explain`, which builds the query
without sending it. That is the only reason this file is possible without adding
code: the harness reads what the application would actually send.

## The measurements

Taxon `Q21754` (_Gentianales_), nomenclature all on. Completeness is measured
first and separately from speed, because a variant that is faster because it
joins less is not an optimisation. 2026-10-04.

### Step 1 — completeness, via `COUNT` (cheap, not subject to result truncation)

| Form                     | distinct compounds | total rows             |
| ------------------------ | ------------------ | ---------------------- |
| two subqueries (current) | **11,087**         | not stable — see below |
| interleaved single path  | 11,008             | 27,831                 |

**The row counts in this document are not reproducible, and never were.** Two
tables below recorded the _same_ query as 27,952 and as 32,160. Running it three
times on one day gives 31,519, then 0, then a hard failure:

```
$ lotus search --taxon Q21754 --format csv | wc -l
31520
$ lotus search --taxon Q21754 --format csv | wc -l
1            # header only, exit 0
$ lotus search --taxon Q21754 --format csv
lotus: the results query failed: the query exceeded the endpoint's time limit
(30s): 429 Too Many Requests
```

QLever answers HTTP `429` when a query exceeds its 30 s execution/transfer
budget (`Operation timed out`; see [`QLEVER-POLITENESS.md`](QLEVER-POLITENESS.md)),
and a truncated response can also return HTTP `200` with zero rows. So earlier
row counts captured under differing endpoint load did not measure the query
itself. **Distinct compounds is the stable invariant here — 11,087 on every
completed run (`2026-10-04`).**

**The interleaved form loses 79 distinct compounds.** It is disqualified, and
this count difference decides it: a 19% speed advantage on a form that answers a
narrower question is not an optimisation. An earlier snapshot on `Q21754`
recorded `11,009` vs `11,088` compounds, confirming the same 79-compound gap as
the graph evolved.

### Step 2 — a third form that is both complete and faster

`VALUES ?root { … }` inlined, where the list is the seed's nomenclatural closure
computed once beforehand instead of by a subquery at query time.

The closure for this taxon is **two taxa** — `Q21754` and one synonym,
`Q2102991` — which is what `build_nomenclature_path` predicts ("a handful of items, not
a subtree; measured at 1 to 2 hops on every taxon tested").

| Form                     | distinct compounds | **server ms** | wall        |
| ------------------------ | ------------------ | ------------- | ----------- |
| two subqueries (current) | 11,087             | 9,716         | 61.85 s     |
| interleaved              | 11,008 — lossy     | —             | —           |
| **inlined `VALUES`**     | **11,087**         | **4,860**     | **41.90 s** |

The `total rows` column is gone from this table on purpose. It read 32,160 for both
surviving forms, which is what made the inlined form look byte-identical; the rows
are not stable (see Step 1), so that agreement was never evidence. What the
inlining actually buys is the server time: **4,860 ms against 9,716 ms**, on the
compounds, which are stable.

**This is the answer to the question, for one taxon on one day: on `Q21754`
on 2026-10-04 (single hand-timed run per form), the inlined form returned the
same distinct counts in half the server time.** 50% off the endpoint's compute,
32% off wall clock including result transfer. Other taxa were not timed, and the
figures will drift as the graph changes.

The saving is far larger on the full query (4,856 ms) than on the bare `COUNT`
(528 ms), which is the interesting part. Removing a join _early_ in a query that
then computes `DISTINCT` over fifteen projected columns saves a great deal of
duplicate intermediate work — the `COUNT` never pays that cost, so a count-based
comparison would have understated this by an order of magnitude. **Compare on the
query the application actually sends.**

### The cost, stated plainly

Computing the closure costs **1,316 ms** — one extra round trip — so a naive
implementation is 1,316 ms to save 4,856 ms: a net win of ~3.5 s on this query,
but only if the closure is not recomputed per search.

It does not have to be. The closure is a function of `(taxon, nomenclature)` alone
and does not depend on any user filter, so it is cacheable per taxon. Amortised,
the cost is ~0 and the saving is the full 4.9 s per search.

**Why this is not committed directly:** it changes what the query _is_. The query
text stops being a pure function of the form input and becomes a function of
`(taxon, nomenclature, closure-at-time-T)`. Consequences, all of which a caller
has to agree to:

1. **A new network round trip in the query-build path**, and therefore a new
   failure mode. If the closure lookup fails there must be a fallback to the
   subquery form, or the search fails for a reason that has nothing to do with the
   search.
2. **An empty closure must be guarded.** A `VALUES` list with nothing in it is a
   valid query that returns nothing — a silent wrong answer rather than an error.
   The seed is always in its own closure, so this should not happen, and "should
   not happen" is not a guard.
3. **Nomenclature off costs nothing** — `build_nomenclature_path` already returns `None`
   and there is no closure to resolve — so the extra round trip applies only to the
   cases where relationships are enabled.
4. The query remains **self-contained and pasteable** (the `VALUES` are literal in
   the text), so `docs/cli.md`'s promise still holds. This is the one risk that
   turns out not to be real.

Both front ends and the cache keys change, because the query text changes. First
search after a deploy misses cache, which is expected.

## What was not measured, and why

**The whole-graph cells were not timed to completion in this pass.** `taxon=absent`
and `taxon="*"` omit any taxon constraint and request the full projection (an
attempted `taxon="*"` JSON run returned 572 MB before hitting client limits; a
full graph holds 674,505 referenced, non-deprecated statement × reference edges
(227,287 compounds, 37,507 taxa, 91,436 references; counted on QLever on
2026-12-19), and the interactive projection has more rows than edges where
multi-valued properties multiply them; it is benchmarked in
`crates/lotus-query/tests/bench.rs`).

- On the web path the query carries **no `LIMIT` and no cap** — see
  [`QUERY_MATRIX.md`](QUERY_MATRIX.md), where the deliberate removal of the old 500-row ceiling
  is recorded. A blank taxon box asks for the whole graph unless constrained;
  whether to cap it or alter empty-box semantics is tracked in
  [`QUESTIONS.md`](../QUESTIONS.md#oq-1-unconstrained-web-search-policy).
- On the _library_ path `DEFAULT_ROW_CAP` (500) adds a `LIMIT` in the query.

Trims dropping `rdfs:label`/`FILTER(LANG(…))` and `counts_query` vs full `SELECT`
are candidates for bounded-taxon profiling and were left unrun once `429` query
timeouts occurred on QLever.

## Limits, and hitting them

`QLever` is a free academic service and queries were bounded accordingly:

- Bounded taxa only, never repeated whole-graph cells.
- Two repeats, six seconds apart, reading `query-time-ms` from metadata.
- Stopped after receiving `429` query timeouts rather than retrying through them.

Two `429 Too Many Requests` timeout responses and one 572 MB JSON transfer
occurred during capture. Remaining variant benchmarks require either a local
QLever instance or recorded fixtures.

## Reproducing

```bash
# The query the app would send, without sending it.
lotus search --taxon Q21754 --explain

# One timed request. `query-time-ms` is QLever's own compute time, which is a
# better number to compare than wall time on a shared machine.
curl -s -G https://qlever.dev/api/wikidata \
  --data-urlencode "query=$(lotus search --taxon Q21754 --explain)" \
  --data-urlencode "action=json_export" | jq '.meta'
```

The interleaved variant is the same query with the two-subquery closure block
replaced by:

```sparql
?t (wdt:P171*|(wdt:P1420|wdt:P12763|wdt:P566|wdt:P12766|wdt:P1403|wdt:P12765|wdt:P694|wdt:P12764|^wdt:P1420|^wdt:P12763|^wdt:P566|^wdt:P12766|^wdt:P1403|^wdt:P12765|^wdt:P694|^wdt:P12764)*) wd:Q21754 .
```

**Measure the row count as well as the time.** A form that is faster because it
joins less is not an optimisation, and a timing on its own cannot tell the
difference.

## Projection: why `?ref_node` (`?ref`), `?statement_id`, and `?ref_year` are projected as compact identities

Dropping the reference node variable from the outer `SELECT` cut 13.1% of raw CSV
size and 16.4% of gzipped wire size on `Q21754` (`400 MB` unnarrowed reference
snapshot over `723,990` occurrences), but broke `RowExporter`'s Turtle output: without
the reference node, statements lose provenance subject identity and collapse distinct
reference records into duplicate compound triples. Casting `?ref` to an integer also
fails silently because `?ref` is a 40-hex reference hash URI rather than a `Q<digits>` item.

Instead, the outer `SELECT` strips repeated URI prefixes on the server:

    (STRAFTER(STR(?ref), "reference/")       AS ?ref_node)
    (STRAFTER(STR(?statement), "statement/") AS ?statement_id)
    (SUBSTR(STR(?ref_date), 1, 4)            AS ?ref_year)

They use distinct projected names because QLever rejects `AS` targets whose name
already binds inside the `WHERE` body (`?ref_date` is bound when the year filter
is enabled). `RowExporter` restores full namespaces when serialising Turtle.

Measured on `Q21754` (`32,160` rows, `Accept-Encoding: gzip`, `2026-10-04`):

| Projection form                | raw        | wire      |
| ------------------------------ | ---------- | --------- |
| full URIs + `xsd:dateTime`     | 18,385,046 | 4,217,812 |
| compact `?ref_node`/`?statement_id` | 15,973,054 | 4,089,281 |
| compact identities + `?ref_year` | 15,143,494 | 4,007,601 |

Three test gates lock this projection: `ref_node` in `SELECT_COLUMNS`, full Wikidata
URI namespaces absent from `SELECT`, and Turtle round-trip fidelity for `p:P703` and
`prov:wasDerivedFrom`. Projecting 4-digit `?ref_year` preserves distinct compound
counts (`11,087` on `Q21754`) while merging occurrences differing only by day/month.

### Coalescing the two SMILES columns: measured, and rejected

The obvious next move is the pair `compound_smiles_conn` / `compound_smiles_iso`.
The parser picks the isomeric one when it is there (`decode.rs`, `build_raw_row`), so
`compound_smiles_conn` crosses the network and is then discarded on every row that
also has the other. On the unnarrowed query that is **40 MB of 400 MB, and 27 MB
of it recoverable**, and it looks like the same kind of free win as `?ref`.

It is not, and the reason is `SELECT DISTINCT`.

Measured on the unnarrowed query: 0 rows carry only the isomeric SMILES, 484,788
carry both, and 239,202 carry only the connection-table one. So 67% of rows send
a `compound_smiles_conn` that is thrown away -- and the projection is what
`DISTINCT` distinguishes on. Sending one coalesced column merges rows that were
distinct _only_ in `compound_smiles_conn`:

| Form                   | rows       |
| ---------------------- | ---------- |
| both columns projected | 32,160     |
| one coalesced column   | **31,024** |

1,136 rows fewer, and they are not duplicates in any sense the table can show. An
example, differing in nothing else:

```
compound 418599   taxon 156354 (Coffea)   ref 44023965   statement Q418599-5015D525-...
compound_smiles_iso  (empty)
compound_smiles_conn c1cc(c(cc1C(=O)O)O)O   vs   C1=CC(=C(C=C1C(=O)O)O)O
```

Two spellings of the same structure, aromatic and kekulised, on one Wikidata
item. Because the isomeric column is empty here, the parser was _displaying_ the
connection-table value -- so the table showed two rows for one occurrence with two
different SMILES strings, and coalescing deletes one of them.

**So this is a content change and a product decision, not an optimisation.** It is
recorded here so the next person does not spend the afternoon finding it again.
Recovering those 27 MB requires either accepting the merge, or carrying a
discriminator alongside the coalesced column, which gives the bytes back.

The Turtle would have been fine, incidentally: the `CONSTRUCT` template names both
variables and both are bound by the `WHERE`, so the two rewritten queries were
equivalent. It was the CSV that could not afford it.

## Sort performance: direct value comparison vs pre-ranking

Pre-ranking string dictionary values into `u32` ordinals via `BTreeSet` is slower than
comparing dictionary strings directly during `sort_unstable_by`: assigning ranks still
performs `O(distinct log distinct)` string comparisons, turning a single comparison pass into
two passes. Keying ranks by dictionary slot instead of resolved string value is also
invalid because two distinct slots with absent values compare unequally by slot ID and
break tie-breaking. Direct by-value sorting in `ColumnarResultSet` stays authoritative;
release sort scaling measurements are run with:

```bash
cargo test -p lotus-query --release --locked -- --ignored --nocapture bench_sort_scaling
```
