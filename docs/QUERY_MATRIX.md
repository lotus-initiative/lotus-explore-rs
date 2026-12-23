# Which query runs when

The twelve combinations of taxon, structure, and reference arguments are checked
in `crates/lotus-search/tests/matrix.rs` for the constraints they apply and the
scope of their occurrence patterns. Query-text byte and triple counts are not
behavioral contracts: fetching another display property changes them without
changing which results are returned.

| taxon    | structure | reference | occurrence |
| -------- | --------- | --------- | ---------- |
| absent   | absent    | absent    | optional   |
| absent   | absent    | present   | required   |
| absent   | present   | absent    | optional   |
| absent   | present   | present   | required   |
| specific | absent    | absent    | required   |
| specific | absent    | present   | required   |
| specific | present   | absent    | required   |
| specific | present   | present   | required   |
| "*"      | absent    | absent    | required   |
| "*"      | absent    | present   | required   |
| "*"      | present   | absent    | required   |
| "*"      | present   | present   | required   |

## How to read it

**`occurrence` is the column that matters.** `required` means `P703` is a plain
triple, so every row is an occurrence somebody recorded. `optional` means the
occurrence sits inside one `OPTIONAL` block -- taxon and reference bound
together, never per triple -- so compounds with no organism come back with empty
cells instead of being dropped.

Three rules produce the whole column:

1. **A named taxon or `*` requires an occurrence**, with or without a structure.
   A match that is not an occurrence in the requested taxon (or any recorded
   taxon for `*`) is not an answer.
2. **A reference requires an occurrence**, with or without a taxon or structure,
   because `?r` is bound inside the occurrence block and `FILTER(BOUND(?statement_id))`
   excludes unbound occurrences.
3. **No taxon and no reference makes it optional**, because a compound nobody
   has tied to an organism is one of the things being asked for.

## A reference is a constraint on `?r`, not a filter on a projected value

`criteria.reference` becomes `VALUES ?r { wd:Q… }` spliced into the base query's
outermost `WHERE`, and it makes the occurrence required:

- `base_query_for_criteria` treats a reference like the `*` taxon, so the base
  query it picks has no optional occurrence block.
- `FILTER(BOUND(?statement_id))` is added alongside the `VALUES`. An unbound `?r`
  is compatible with any `VALUES` row in SPARQL, so without the filter a compound
  with no occurrence would join and be reported under a reference that never
  mentioned it.

## `*` is read from the text, not from the resolved QID

`resolve_taxon` resolves `"*"` to `qid: None`, because the wildcard names no
Wikidata entity. By the time the query is built, `*` and an empty box therefore
look identical, and a builder that reads the difference off the QID alone cannot
tell them apart.

`base_query_for_criteria` therefore reads `criteria.taxon`, and
`a_wildcard_taxon_requires_an_occurrence_and_an_empty_taxon_does_not` in
`matrix.rs` fails if `*` and an empty box ever build the same query again.

In the structure and exact-compound branches, `*` is passed as `Some("*")`
(without expanding a `P171*` closure over Biota `Q2382443`), so `p:P703` is
required directly whenever `taxon` is `*` or a `reference` is set.

## The empty-taxon cells return the whole graph

`taxon=absent structure=absent` asks for every compound in the projection with no
constraint at all. That is the largest answer this app can produce, and the
narrowest reading of "I typed nothing" is that nothing is constrained.

**This is deliberate**; the reasoning is in
`crates/lotus-explore-core/src/table_budget.rs`. An earlier 500-row ceiling was
removed on purpose, because it was a row-count bound standing in for a memory
bound, and it had three bad consequences:

- It was applied server-side by a `LIMIT`, so the table's filters could only ever
  see the first 500 rows while the toolbar reported the whole set's count. The
  two disagreed by construction.
- It stepped down per device, so a phone was told a smaller lie than a desktop.
- It is why a second `COUNT` query existed at all.

The interactive path now asks for **every** row, streams the answer into a
columnar set, and takes its counts from that set rather than from a second query.
Rendering cost is decoupled from result size: the set holds a row as three
dictionary ids and the table materialises only the thirty rows on screen.

So for these cells there is deliberately **no `LIMIT`** and no `truncated` or
display-cap flag on the web path — the browser holds every returned row in its
columnar store. What remains is a ceiling on a single request's payload, which
belongs to the server rather than to the query.

Two things follow:

- The **CLI** goes through `lotus-search::search` with
  `args.limit.unwrap_or(usize::MAX)` (`crates/lotus-cli/src/search_cmd.rs`), so
  without `--limit` it does **not** cap at `DEFAULT_ROW_CAP` (500). Only direct
  library callers leaving `request.limit` as `None` hit `DEFAULT_ROW_CAP`
  (`crates/lotus-search/src/pipeline/runner.rs`) and get `truncated = true`.
- An empty taxon therefore really does ask the endpoint for the entire
  projection — 674,505 statement × reference edges counted on QLever on
  2026-12-19, and more rows than that where multi-valued properties multiply
  them. The FAQ entry `empty-taxon-box` documents this cost; whether to cap
  empty searches or alter their semantics remains an open policy decision.

## What this table does not cover

- **Row counts.** Nothing here was run against a live endpoint, deliberately: a
  test that reaches Wikidata fails when Wikidata is busy. The row counts for these
  twelve cells are **not measured** and no numbers are claimed for them.
- **Endpoint execution coverage.** Generated queries are parsed with `spargebra`
  and executed in-memory against `oxigraph` dev-dependencies in tests (see
  [ADR 0004](decisions/0004-parse-and-execute-queries-in-tests.md)). That
  validates standard SPARQL 1.1 syntax and semantics, not QLever-specific
  extensions, planner behaviour, or live-dataset row counts.

## The distinct shapes

The twelve cells are not twelve queries. They collapse into **seven base shapes**
plus **orthogonal filter layers**, and the layers compose with any shape. An
eighth shape sits outside the matrix: an exact structure search that resolved to
compound QIDs runs `exact_compounds_query`, a `VALUES ?c` over those QIDs, with
the same taxon rules (`plan_base_query`).

| Base shape                    | taxon closure                        | occurrence   | structure service |
| ----------------------------- | ------------------------------------ | ------------ | ----------------- |
| nothing given                 | none                                 | **optional** | no                |
| `*`                           | none                                 | required     | no                |
| named taxon, nomenclature on  | nomenclatural subquery, then `P171*` | required     | no                |
| named taxon, nomenclature off | bare `P171*`                         | required     | no                |
| structure only (no taxon, no ref) | none                               | **optional** | yes               |
| structure + `*`                   | none                               | required     | yes               |
| structure + named taxon           | nomenclatural subquery, then `P171*` | required     | yes               |

| Filter layer | What it adds                                                           | Composes with |
| ------------ | ---------------------------------------------------------------------- | ------------- |
| reference    | `VALUES ?r { wd:… }` in the outer `WHERE`                              | every shape   |
| mass         | `?c wdt:P2067` + a `FILTER` on the projected mass                      | every shape   |
| year         | `FILTER(BOUND(?ref_date) && YEAR(?ref_date) …)` — no triple of its own | every shape   |
| formula      | element-count binds + a `FILTER`                                       | every shape   |

So it is not one query with filters bolted on: the taxon argument alone selects
between three closure forms, and the occurrence flips between required and
optional.

## Completeness is checked structurally, not by result

**Every claim in this file is about the shape of the query. None of it is a
statement that the query returns every row it should.** The structural tests pin
which `OPTIONAL` a pattern sits in and which subquery it lands in; they cannot
tell you a compound was dropped.

Live set-equivalence verification of each query shape against an independently
written SPARQL query requires comparing distinct compound QID sets (not row
counts) against a local QLever instance, because the public endpoint enforces
a 30 s query timeout (`429`) on broad scans and verifying a control query on the
same shared service introduces circularity. Offline tests assert the structural
query invariants only.

### `Q16521` is the taxon class, not a taxon

`taxon=Q16521` returns zero rows, and that is correct. `Q16521` is Wikidata's
_taxon_ class, the item every taxon is an instance of, and not itself a taxon in
the tree: `crates/lotus-curation/src/wikidata.rs` names it `WD_TAXON_QID` for
that use, and `crates/lotus-jsonld` pairs it with a species name in a synthetic
fixture. It was once read as a taxon, reported as a query bug, and used as the
runnable example in `docs/cli.md`. The examples use `Q21754`, which has compounds
(11,087 distinct, measured).

**The general rule: verify a QID against the graph before using it as an example,
and never promote a fixture identifier into reference data without doing so.**
