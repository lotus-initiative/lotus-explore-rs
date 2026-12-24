# Structure search and compound identity

> **Reader-facing answer lives on the FAQ.** What a search does and what each switch
> changes is now on `/faq`, translated. This file keeps the _engineering rationale_:
> why the query is shaped this way, what was measured, and which failure each decision
> avoids.

The structure field is the second free-text field in the LOTUS Explorer. It takes four
kinds of thing in one box, resolves all four to a Wikidata compound, and then
searches that compound in one of three ways:

| Input           | Example                       | Resolved by                                               |
| --------------- | ----------------------------- | --------------------------------------------------------- |
| a Wikidata QID  | `Q23118`                      | `compound_by_qid_query`                                   |
| an `InChIKey`   | `DBOVHQOUSDWAPQ-WTONXPSSSA-N` | `compound_inchikey_query` (`P235`)                        |
| its first block | `DBOVHQOUSDWAPQ`              | `compound_inchikey_skeleton_query` — every stereoisomer   |
| a compound name | `amarogentina`                | `compound_label_query`, then `compound_alias_query`       |
| a structure     | `C[C@H](O)CO`                 | `structure_compound_lookup_query` — the structure service |

## Resolution first, then the mode

In `Exact` mode (the default) and for every compound name, `InChIKey`, or QID,
the input is resolved to a Wikidata compound before anything is searched, because
the exact route needs a QID and a structure is not one. Only raw SMILES or
Molfiles in `Substructure` or `Similarity` mode go straight to the structure
service in the web pipeline without an extra identity lookup. Then the mode
decides what happens:

| Mode                | Question                            | Route                                         |
| ------------------- | ----------------------------------- | --------------------------------------------- |
| **exact** (default) | this compound, and nothing else     | `VALUES ?c { wd:Q… }` — no structure service  |
| substructure        | every compound containing it        | the structure service                         |
| similarity          | every compound at least _n_ similar | the structure service, at the reader's cutoff |

Two consequences follow, and both are deliberate.

**The mode is available for every input kind.** A reader who types `amarogentina`
and wants the compounds that contain it is asking a real question, and knowing
which compound it named does not answer it. Reserving the two narrower modes for
SMILES would have made them unreachable from the input people actually use.

**The mode never touches the resolution query.** Resolution asks its own question
— _is this a compound you have?_ — and asks it at a cutoff of 1.0 whatever the
reader set. `structure_compound_lookup_query` has no threshold parameter to borrow.
If it borrowed the reader's, a lenient search would resolve a structure to a
near-neighbour and the exact route would then report that near-neighbour as the
compound they named.

The two routes differ by an order of magnitude, which is why exact is the default
rather than a coincidence: an index scan on one QID against a load-and-score pass
over every candidate compound. But when the input resolved to nothing, exact has
no QID to scan, and the closest thing the service can offer is the same molecule —
an identical fingerprint, which is a similarity search at a cutoff of 1.

### What exact means for a structure

For a name, an `InChIKey` or a QID, exact is one Wikidata compound. For a SMILES
or a molfile it is whatever the structure service scores at a similarity of 1,
up to `STRUCTURE_LOOKUP_LIMIT` (500) compounds, with a warning when more
matched: a fingerprint match, which is not an identity
test. `C[C@H](O)CO` returns the (R), the (S) and the unspecified compound, and the
carnosol SMILES returns stereoisomers of carnosol alongside it. The interface
says so on the mode's label, and the similarity cutoff names its measure
(Tanimoto) and the service (IDSM). Matching a structure on its `InChIKey` instead
needs an `InChIKey` computed from the input; structure-to-identity lookup
uses IDSM fingerprint similarity at a fixed cutoff of `1`. That cutoff is not the
similarity mode's: similarity defaults to `DEFAULT_STRUCTURE_THRESHOLD` (`0.85`),
because at `1.0` a similarity search returned no more than an exact one.

## The six lookups

| Route      | Property                                                         | Recognised by                         | Lookup                                                            |
| ---------- | ---------------------------------------------------------------- | ------------------------------------- | ----------------------------------------------------------------- |
| QID        | —                                                                | `Q` + digits                          | `compound_by_qid_query` — a `VALUES`, and nothing to match        |
| identifier | [`P235`](https://www.wikidata.org/wiki/Property:P235) _InChIKey_ | the standard's fixed 14-10-1 shape    | `compound_inchikey_query`                                         |
| skeleton   | [`P235`](https://www.wikidata.org/wiki/Property:P235) _InChIKey_ | 14 upper-case letters alone           | `compound_inchikey_skeleton_query` — a prefix match on `BLOCK-`   |
| name       | `rdfs:label`                                                     | `could_be_a_compound_name`            | `compound_label_query`                                            |
| alias      | `skos:altLabel`                                                  | could be a name, and no label matched | `compound_alias_query`                                            |
| structure  | —                                                                | anything else, incl. molfiles         | `structure_compound_lookup_query` — the service, at a cutoff of 1 |

All six return the same four columns — QID, label, SMILES (the isomeric `P2017`
when the item has one, else the canonical `P233`), and which route answered — and
one parser reads them all. The SMILES is there
because a substructure or similarity search has to hand the service a structure,
and for an input that named a compound the structure it has is that compound's own.

The structure route is the only one that asks the structure service, and only
because nothing else can answer it: there is no property that maps a SMILES string
to an item.

In the web app a QID still costs one query. `Q18216` is already Wikidata's own
name for a compound, so the lookup learns nothing about _which_ compound is
meant. What it does is confirm the item exists: without it a mistyped QID builds
an identity query that matches nothing and returns an empty table, which reads as
"this compound has no results" rather than "that is not a compound". The CLI and
the HTTP API (`lotus_search::resolve_structure`) skip that confirmation for an
exact search and run the lookup only when a broader mode needs the compound's
structure.

The `InChIKey` route is the cheapest of the name-like routes by a wide margin — one indexed
equality on a value that is unique in practice, against a name lookup's `VALUES`
over sixteen language tags and casing variants plus a fallback query behind it.

The first block of an `InChIKey` hashes the 2D skeleton alone, so it is shared
by every stereoisomer, isotopologue and protonation state of one molecule.
Typed on its own it finds all of them in one query (for aspirin's
`BSYNRYMUTXBXSQ` on WDQS, 2026-12-19: the acid, acetylsalicylate, and three
labelled forms, in 1.9 s), a prefix match that keeps the trailing hyphen so
it can only match a first block. It is the "same 2D structure" search that an
exact search on a full key or a stereo SMILES deliberately is not.

An `InChIKey` and a QID each stop at their own query. An `InChIKey` names one
compound by construction, and a QID names one outright, so if neither is known a
name lookup is not going to find what the reader meant. A name is the only kind
that can be wrong in a way another kind would catch, which is why it is the only
one that falls through: label first, then alias, because a label is the item's
preferred name and so is the one a reader meant.

## A miss is an error — except for a structure

A QID, a name or an `InChIKey` that matched nothing is a claim about a compound
that does not exist, and there is nothing to guess at. The reader gets `Compound
not found`, with the input quoted back, rather than rows for a search they did not
ask for. That is the taxon field's rule, for the same reason.

A **structure** that Wikidata has no compound for is not a miss at all. It is a
good structure that is not yet in the database, and searching it is what the
reader asked for. Nothing about a SMILES is a claim that can turn out to be wrong,
which is why this is the one asymmetry in the resolver — and why refusing it would
break every structure search there ever was.

The miss is remembered along with the candidate list, so a repeat search of the same
typo refuses in the same way and does not spend a second round trip. That
consistency is the point: the alternative is a first search that says "not found" and
a second one that quietly returns a substructure search for the word.

In `Substructure` or `Similarity` mode, a raw **structure** skips compound identity
lookup altogether and goes straight to the structure service — so nothing here can
start failing for input that worked before. In `Exact` mode, an unindexed structure
simply falls through as unresolved, and the structure service's own rejection of an
unparsable structure is still the message a reader gets for bad structures.

## Why the label and alias lookups are two queries

Measured, not stylistic. QLever will not push a `VALUES` down into both arms of a
`UNION`, so it falls back to scanning each property — and scanning `rdfs:label` means
17.9M rows.

| Query                                              | Result on QLever                      |
| -------------------------------------------------- | ------------------------------------- |
| `compound_by_qid_query`                            | instant — one `VALUES`                |
| `compound_inchikey_query`                          | ~0.2s                                 |
| `compound_label_query`                             | ~0.2–0.5s (~0.75s on WDQS)            |
| `compound_alias_query`                             | ~0.2–0.4s (~0.74s on WDQS)            |
| `structure_compound_lookup_query`                  | one service call, at most 501 rows    |
| label `UNION` alias                                | **times out**                         |
| `FILTER(LCASE(STR(?label)) = …)` over `rdfs:label` | **times out**                         |
| `?label ql:contains-word "…"`                      | returns nothing — index not loaded    |

So the two are separate requests, and the label query is a `VALUES` over
language-tagged literals rather than a filter on lexical forms. A label _is_
language-tagged, so the tag has to be part of the match rather than discarded from
it. `NAME_LANGUAGES` is the resulting list of sixteen tags.

Because SPARQL literal equality is also case-sensitive (`"comphene"@en` does not
match `"Comphene"@en` on `Q416775`), `compound_label_query` and
`compound_alias_query` expand deduplicated casing variants of the input across
`NAME_LANGUAGES`: the verbatim input, lowercase, sentence case
(capitalizing the first alphabetic character so stereodescriptors like
`(+)-camphene` become `(+)-Camphene`), title case (`citric acid` -> `Citric
Acid`), and hyphen-stem case (`β-carotin` -> `β-Carotin`). Uncased scripts collapse
to one variant. `SELECT DISTINCT` collapses multiple tag/case hits per compound,
and `lotus_search::resolve_structure` deduplicates QIDs in first-seen order.

### What that language list costs

A compound name in one of the remaining ~284 tags will not resolve. The
alternative — a lexical-form filter — times out, so the choice is between a
list covering most names and no name lookup at all.

Three further guards on the name routes:

`?compound wdt:P235 ?_inchikey .` restricts matches to chemical entities carrying
an `InChIKey` (matching the main result queries). Without it, capitalized
variants of common names (`Aspirin`, `Caffeine`, `Morphine`, `Taxol`) match trade
names, scholarly articles, songs, bands, or disambiguation pages, and shadow
chemical `skos:altLabel` hits (such as `Taxol` -> paclitaxel `Q423762`).

`STRSTARTS(…, "…/entity/Q")` keeps lexemes out. `?compound rdfs:label "aspirin"@en`
also matches three senses of the English lexeme, which are not compounds.

A compound with no SMILES is still a perfectly good answer to an
exact search, which needs only the QID. A substructure or similarity search does
need a structure, and falls back to the reader's own input when the compound has
none — for a name that is not a structure, and the service will say so, which is
the right place for that to surface.

The result query fetches P233 independently of any occurrence and uses P2017
when available. Depictions and downloaded CSV, JSON, and RDF therefore retain
P233 for compounds such as aspirin that have no P2017; a compound without
either SMILES still appears without a depiction. Each row records which property
its SMILES was read from (`smiles_isomeric`), and the RDF export states it under
that property.

## Why a SMILES is never silently replaced

The guard is `could_be_a_compound_name` in `lotus-model`. It refuses input
carrying SMILES punctuation, a bare run of uppercase letters, and anything
written only in SMILES atom letters with an inner capital or a parenthesis; a
digit is accepted only beside a separator and a letter no SMILES uses
(`vitamin B12`). Without it, every structure search would first cost a name lookup — and
`CC` would go looking for a compound Wikidata happens to have spelled the same
way.

The second rule has a cost: **`ATP`, `GDP` and `NAD` are
compound names Wikidata knows, and they are refused**, because they are written the
same way as `CC` and `CCC` — both of which are plausible things to type in a
structure box. A structure silently replaced by a same-spelled Wikidata item is a
failure the reader cannot detect; a name they have to type as SMILES or as an
`InChIKey` is a friction they can route around. The rule is written so that changing
it has to be deliberate.

## Notices

An input that resolves reports what it became — the label that was typed and the
compound it named — because that is the actionable part: the search is now running
against a _different compound_ than the one in the box, and in the two broader
modes against a different structure as well. Several matching compounds
add an ambiguity notice on top, and the resolution is cached with its candidate list
so a repeat search says the same thing.

## Where the structure lookup lives

| Surface | How                                                                                                                                                                                                      |
| ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Model   | `names_a_compound` (the one gate the panel and the resolver share), `could_be_a_compound_name`, `looks_like_inchikey`, `looks_like_inchikey_skeleton`, `is_qid`, `STRUCTURE_INPUT_EXAMPLES`, `SmilesSearchType` |
| Query   | `compound_by_qid_query`, `compound_inchikey_query`, `compound_inchikey_skeleton_query`, `compound_label_query`, `compound_alias_query`, `structure_compound_lookup_query`, `NAME_LANGUAGES`, `exact_compound_query`                 |
| Parse   | `parse_compound_lookup_csv`                                                                                                                                                                              |
| Search  | `resolve_structure::resolve`, called in `build_execution_plan` before the query is built; it returns `ResolvedStructure { compound, compounds, structure }`, and `build_sparql_query` picks the route from the mode |
| Cache   | `structure_cache::CachedCompound`; `Cached::Unresolved` records a remembered miss, and a remembered miss still refuses                                                                                   |
| Notice  | `LookupNotice::CompoundResolved`, formatted by `warn_compound_resolved` in all four locales                                                                                                              |

And where the mode itself is carried:

| Surface | How                                                                                                         |
| ------- | ----------------------------------------------------------------------------------------------------------- |
| Model   | `SmilesSearchType::{Exact, Substructure, Similarity}`, `Exact` is `Default`                                 |
| URL     | `structure_search_type=exact\|substructure\|similarity`, and `similarity_threshold` for the third                                   |
| API     | `SearchRequest.smiles_search_type` (alias `structure_search`), plus `similarity_threshold` (aliases `smiles_threshold`, `structure_threshold`); `smiles` also accepts `structure` |
| CLI     | `--structure-search exact\|substructure\|similarity`, `--threshold`                                         |
| UI      | three radios under the structure field; the cutoff appears only for similarity                              |

The web app (`resolve_structure::resolve`), `lotus search`
(`lotus_search::resolve_structure`), and the HTTP REST API (`/v1/search` and
`/v1/export-url`, via `lotus_search::resolve_inputs`) all resolve compound
names, InChIKeys, QIDs, and exact structures before building the query. Only
`lotus search --explain` skips network resolution (staying offline by design and
seeding bare QIDs directly).

## The example buttons

`STRUCTURE_INPUT_EXAMPLES` in `lotus-model` holds one compound, _carnosol_
([Q16634054](https://www.wikidata.org/wiki/Q16634054)), as a name, as its
`InChIKey` and as its isomeric SMILES, and one name in another language,
_amarogentina_ (Italian, [Q3613679](https://www.wikidata.org/wiki/Q3613679)). The buttons read that constant rather than
keeping their own list, so the test that checks how each one is classified checks
the same strings a reader can click.

| Example                       | Kind       | Route                         |
| ----------------------------- | ---------- | ----------------------------- |
| `carnosol`                    | name       | label, then alias             |
| `XUSYGBPHQBWGAD-PJSUUKDQSA-N` | `InChIKey` | `P235`                        |
| the isomeric SMILES           | SMILES     | the service, at a cutoff of 1 |
| `amarogentina`                | name       | label, then alias             |
