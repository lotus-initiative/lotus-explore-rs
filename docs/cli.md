# lotus - the command line

Search the LOTUS knowledge graph: chemical compounds, the organisms they occur
in, and the references that report them. The data is the Wikidata projection of
the LOTUS database, queried over SPARQL.

Every filter the [web explorer](https://lotus-initiative.github.io/lotus-explore-rs) offers
is available here, and both run the same SPARQL queries against Wikidata.

This file is checked against `--help` by `tests/docs_in_sync.rs`. If a flag
changes and this file does not, the test fails.

## Install

```bash
cargo install --path crates/lotus-cli
```

Or build without installing:

```bash
cargo build --release -p lotus-cli
./target/release/lotus --help
```

## search

```bash
lotus search --taxon Q21754
lotus search --structure c1ccccc1 --structure-search similarity --threshold 0.9
lotus search --taxon Q21754 --carbon 10..20 --bromine excluded
lotus search --taxon Q21754 --reference Q34460861
```

`--reference` also takes a DOI --- `--reference 10.1021/JF60160A010` --- which is
looked up and resolved to the QID it names before the query is built. A DOI needs
that round trip, so it is refused by `--explain`, which resolves nothing: pass a QID
there, or drop `--explain`.

`--taxon` also takes a scientific name --- `--taxon "Gentiana lutea"` is looked
up through Wikidata's `P225` and the best match used, reporting when the name was
ambiguous or had to be respelled. The examples above use QIDs because a QID needs
no lookup: each example is then exactly reproducible, and every one of them can be
checked offline without sending anything. That matters for `--explain` below, and
for the test that runs every example in this file.

### Filters

| Flag                                                                           | Meaning                                                                     |
| ------------------------------------------------------------------------------ | --------------------------------------------------------------------------- |
| `--taxon`                                                                      | Scientific name, Wikidata QID, or `*` for every compound with an occurrence |
| `--no-accepted-synonyms`                                                       | Ignore the accepted name's synonyms (`P1420`)                               |
| `--no-basionyms`                                                               | Ignore the basionym, the name first described under (`P566`)                |
| `--no-protonyms`                                                               | Ignore the original combination, as first published (`P1403`)               |
| `--no-replacements`                                                            | Ignore replacement names and what they replaced (`P694`)                    |
| `--structure`                                                                  | Compound name, InChIKey, Wikidata QID, SMILES, or MDL molfile (V2000/V3000) |
| `--structure-search`                                                           | `exact` (default), `substructure` or `similarity`                           |
| `--threshold`                                                                  | Tanimoto cutoff for a similarity search, in (0, 1], scored by the IDSM service |
| `--mass-min`, `--mass-max`                                                     | Molecular mass range, in daltons                                            |
| `--mz`, `--adduct`, `--ppm`                                                    | A measured m/z, its ion (`[M+H]+` by default) and accuracy (5 ppm by default), searched as the neutral monoisotopic mass it came from |
| `--year-min`, `--year-max`                                                     | Publication year range                                                      |
| `--formula`                                                                    | Exact molecular formula; subscripts are accepted                            |
| `--limit`                                                                      | How many rows to return. The counts still describe the whole set            |
| `--format`                                                                     | How to write the rows; see below                                            |
| `--log`                                                                        | Verbosity on stderr: `error`, `warn`, `info`, `debug`                       |
| `--explain`                                                                    | Print the SPARQL and send nothing                                           |
| `--carbon`, `--hydrogen`, `--nitrogen`, `--oxygen`, `--phosphorus`, `--sulfur` | Atom-count range, e.g. `10..20`                                             |
| `--fluorine`, `--chlorine`, `--bromine`, `--iodine`                            | Halogen presence: `allowed`, `required`, `excluded`                         |

A taxon search follows the taxon's _nomenclatural closure_ by default: the name
you gave, plus the other names Wikidata links to it, plus the descendants of all
of them. That is four independent relationships, each with its own `--no-…` flag
to switch it off: accepted name and synonyms (`P1420`), basionym and new
combination (`P566`), original combination / protonym (`P1403`), and replacement
name (`P694`).

Accepted/synonym and old/new are kept apart deliberately: the first is a
taxonomic judgement that can change, the second a nomenclatural fact that does
not, and Wikidata stores them under four separate property pairs.
[TAXON-SEARCH.md](TAXON-SEARCH.md) has the vocabulary, the properties, the
traversal, and the measured table of what each switch changes.

`--structure-search exact` asks for one compound when the input is a name, an
InChIKey or a QID. A SMILES or molfile is matched by the IDSM structure service at
a similarity of 1, which can also return stereoisomers and other close isomers of
it. At most 500 matching compounds are searched, and a note on stderr says when
there were more. Like the web app, `lotus search` resolves a compound name, an InChIKey or an
exact SMILES/molfile to Wikidata compound QIDs before running the occurrence
query (`--explain` stays offline and leaves non-QID inputs unresolved, printing a
note on stderr).
See [STRUCTURE-SEARCH.md](STRUCTURE-SEARCH.md) for the resolution routes.

`--mz` turns a peak into a mass search: `--mz 181.0495 --adduct "[M+H]+" --ppm 5`
searches compounds whose monoisotopic mass (`P2067`, which Wikidata stores as
the monoisotopic value) is within 5 ppm of the molecule that ion came from.
A compound that is itself charged is stored with the mass of its ion, so a singly
charged cation such as berberine is found with `--adduct "[M]+"` at that m/z, and
the other ions leave charged compounds out. The charge is read from the formula.
The ions known are `[M+H]+`, `[M+Na]+`, `[M+K]+`, `[M+NH4]+`, `[M+H-H2O]+`,
`[M+2H]2+`, `[2M+H]+`, `[M]+`, `[M-H]-`, `[M+Cl]-`, `[M+HCOO]-` and `[2M-H]-`.

An element range is written `MIN..MAX`, and either end may be omitted:
`--carbon ..20` is at most 20 carbons, `--carbon 5..` is at least 5. A bare
number is an upper bound, because that is the bound a chemist narrows with.
Element ranges are evaluated server-side against Wikidata's flat Hill-order
`P274` formulas (such as `C₁₅H₁₀O₇`); repeated element tokens, parenthesized
groups, and hydrate multipliers are not summed in SPARQL 1.1, while halogen
`required`/`excluded` checks and exact-formula Hill folding apply regardless.

Any of the formula filters turns the formula section on by itself: typing
`--carbon 10..20` is filtering by formula, and you do not also need `--formula`.

### Output

`--format` takes `table`, `tsv`, `csv`, `json`, `jsonl`, `jsonld`, `rdf`
(also spelled `ttl` or `turtle`), `candidates`, or `query`.

Data goes to stdout and diagnostics to stderr, so redirection captures the data
and nothing else:

```bash
lotus search --taxon Q21754 --format csv > gentianales.csv
lotus search --taxon Q21754 --format jsonl | jq -r .name
```

- `table` is aligned for a terminal and is not meant for parsing. It omits the
  structure column, which is too wide to read and too useful to lose --- use
  `--format json` when you want it.
- `tsv` and `csv` are one header row followed by the rows, with values quoted
  when they contain the separator.
- `json` is one object with the query, the rows, the counts and a `truncated`
  flag. `jsonl` is one row per line, for streaming.
- `candidates` is a CSV for annotating mass spectra: one row per compound, with
  how many taxa and references in the result report it, its monoisotopic mass
  (`P2067`) and an `mz [M+H]+`, `mz [M+Na]+`, … column for each supported ion.
  A singly charged cation has only `mz [M]+`, which is its
  own mass; any other charged compound has none.
  Search a taxon, get the m/z of everything it is reported to contain:
  `lotus search --taxon Q21754 --format candidates > candidates.csv`.
- `jsonld` is Bioschemas JSON-LD: a `Dataset` for the result set, the LOTUS
  source, and a `MolecularEntity` per compound. See
  [`lotus-jsonld`](../crates/lotus-jsonld).
- `rdf` is RDF Turtle, for ingestion into a triple store. It is written from the
  rows already fetched rather than by asking the endpoint to run the `CONSTRUCT`,
  so an export does not fetch the same result a second time just to change its
  syntax. Each occurrence is emitted as the reified chain the endpoint produces --
  `compound p:P703 statement`, `statement ps:P703 taxon`,
  `statement prov:wasDerivedFrom reference-node`, `reference-node pr:P248
publication` -- so a consumer that parses an endpoint export parses this one.
  A triple whose value is absent is omitted rather than emitted as `[]`.
  Every `wdt:` value is one Wikidata holds: a formula is written with
  Wikidata's subscripts (`C₁₅H₁₀O₇`), and a SMILES goes under the property it
  was read from, `P2017` when Wikidata holds an isomeric SMILES for the compound
  and `P233` otherwise. The publication year is
  all a search keeps of `P577`, which Wikidata stores as a full date, so it is
  written as `lotus:publicationYear` (`https://lotus-initiative.github.io/lotus-explore-rs/ns#`)
  rather than as a `P577` value Wikidata does not hold.
- `query` prints the SPARQL and no rows.

### Looking at the query without running it

`--explain` builds the query and prints it without sending anything, so it works
offline:

```bash
lotus search --taxon Q21754 --carbon 10..20 --explain
lotus search --structure c1ccccc1 --structure-search similarity --explain
lotus search --taxon "*" --explain
```

The printed query is the query for the request you made, taxonomy filter and all.
A bare QID needs no lookup, so `--taxon Q21754` prints a query carrying the
`P171` ancestry filter for that taxon.

A taxon _name_ is the one thing `--explain` cannot do, because turning a name
into a QID is the request it exists to avoid making. Rather than print the query
for the un-resolved request, it refuses:

```console
$ lotus search --taxon "Gentiana lutea" --explain
lotus: --explain does not resolve taxon names, because that needs the network.
Pass a Wikidata QID (--taxon Q21754), or '*', or drop --explain to run the
search that resolves it.
```

Drop `--explain` to run the search and read the query it reports, or pass the
QID the name resolves to.

The query `--explain` prints is not capped by `--limit`, so pasting it returns
the whole result set rather than the first page.

## curate

Check a set of findings against what Wikidata already has, and emit the
statements a curator would submit.

```bash
lotus curate findings.tsv
lotus curate --format jsonl < findings.tsv
lotus curate findings.tsv --output statements.txt
```

The input is a TSV or CSV table with `name` (or `compound_name`, `compound`,
`compound_id`) and `smiles` (or `isomeric_smiles`) columns, and optionally `taxon` (or `organism`, `organism_name`, `source_organism`,
`species`), `doi` (`reference_doi`), and `status`. When `status` is `revised`,
automatic `CREATE` statement emission is suppressed so a curator can review and
deprecate or update the superseded claim manually. Columns are matched by name, so
extra metadata columns (`compound_number`, `inchikey`, `organism_id`, `tissue`,
`evidence`; see [`examples/curation_example.tsv`](../examples/curation_example.tsv))
are ignored rather than shifting everything:

```tsv
name	smiles	taxon	doi
Quercetin	O=c1c(O)c(-c2ccc(O)c(O)c2)oc2cc(O)cc(O)c12	Gentiana lutea	10.7554/eLife.70780
```

Pass `-` or nothing to read stdin. `--format` takes `table`, `tsv`, `json` or
`jsonl`. `--log` sets stderr verbosity (`error`, `warn`, `info`, `debug`).

File outputs (`--output` here, and the files written by `export`,
`export-pubchem-tree`, and `archive`) are staged in a same-directory temporary
file and renamed atomically once complete.

### What a run looks up

Wikidata identifies a compound by its InChIKey, and a curator's file has SMILES,
so a run converts each structure first and then asks Wikidata about the result.
That is two or more requests per row, against two public services, so the
command tells you when it cannot reach either.

A row is reported as one of:

| Status                 | Meaning                                             |
| ---------------------- | --------------------------------------------------- |
| `existing_complete`    | Wikidata has the compound and the occurrence                                      |
| `existing_updates`     | Missing properties or occurrence, or marked `status=revised` for manual review |
| `new_compound`         | No such item, and statements to create one          |
| `pending_dependencies` | A taxon or reference the row needs is not there yet |
| `not_checked`          | Not looked up, so nothing is known                  |
| `error`                | The lookup failed; this is not the same as "absent" |

`not_checked` and `error` are the two that matter. A row reported as
`new_compound` has been shown to be absent; a row reported as `not_checked` has
not, and a network failure that read as "absent" would put a duplicate of a
compound that has been in Wikidata for years into every run.

The lookups read a query index, which trails Wikidata: an item the previous
batch created can be missing from it. So before anything is created, live
Wikidata is asked through its search API (`haswbstatement:P235=…`, `P225=…` and
`P356=…`). A taxon or reference found there is linked instead of created. A
compound found there is reported as `pending_dependencies` with its QID and no
statements, because what it lacks cannot be read until the index has it; run
curation again later. When a DOI is still absent from Wikidata, its metadata is
fetched from `doi.org` as CSL-JSON (resolving journal `P236` ISSNs and author
`P496` ORCIDs against Wikidata) to emit a full scholarly-article `CREATE` block;
if `doi.org` is unavailable, a minimal `P31`/`P356` stub is kept with a note
explaining why. Compound monoisotopic mass (`P2067`) is derived from the `InChI`
formula and net charge using NIST relative isotopic masses and the CODATA
electron mass. If the live check cannot run (rate limit, network), the
`CREATE` is kept and the row's note says to confirm the item is absent before
submitting.

Neither the index nor the search knows about a batch that was generated but
not submitted yet. `--ledger FILE` remembers, per InChIKey, taxon name and DOI,
which run first emitted a `CREATE`; a later run with the same file holds such a
row back as `pending_dependencies` instead of creating the item twice. The file
is JSON: delete an entry when its batch was discarded rather than submitted.
An `--offline` run reads the ledger but does not record its drafts.

```bash
lotus curate findings.tsv --ledger curation-ledger.json
```

Because matching is on the InChIKey rather than the SMILES, a compound written
`CCO` in one row and `OCC` in another is one compound, not two.

A genus on its own (`Gentiana`) or open nomenclature (`Gentiana sp.`) is not
resolved: it matches hundreds of species, and curating an occurrence against an
ambiguous taxon is a data error. Curation matches taxon scientific names
(`P225`) only so vernacular common-name (`P1843`) homonyms cannot misattribute
`P703` occurrences, and selects the lowest numeric QID on ties. Author
citations such as `(Pers.) Fr.` or `L.` are stripped to the canonical binomial
or infraspecific name (`subsp.`, `var.`, `f.`), while rows without a resolved
taxonomic epithet are reported instead of guessed at.

### Offline

`--offline` makes no requests at all and reports every row as `not_checked`
(except rows with `status = revised`, which are marked `existing_updates` with a
manual-review status and no `CREATE` block):

```bash
lotus curate findings.tsv --offline
```

For non-revised rows, each row still gets its compound statement, drafted from
the SMILES, because there is something to read either way; the status says it
is a draft. The occurrence and the reference are left out, and the row's note
says so: `P703` and `P248` take Wikidata items, and offline the taxon and the DOI
are never resolved to one. Rows with `status = revised` suppress item creation
and omit `CREATE` blocks cleanly offline as well.

The statements are plain QuickStatements V1 commands, one per line, ready to
paste: V1 has no `#` comment lines, so the per-row headings a draft carries
are left out, and the table above the statements says which row is which.

**Nothing is submitted to Wikidata, and there is no flag that would.** The
output is QuickStatements for a person to read and submit, and the command says
so on stderr every time; `--quiet` silences that reminder and the count of
unchecked rows, for when stderr is noise. There is deliberately no `--apply`: a
batch of statements arriving from a script at 3am is not a decision anybody made
on purpose.

Each row becomes one compound statement plus, when the row names them, a
separate occurrence and a separate reference. They are separate because a
`QuickStatements` run stops at the first failure --- an occurrence pointing at a
taxon nobody has created would take down the compound statement in the same
block, which is the part a curator most wants.

The formats differ in what they carry. `table` lists the rows and then appends
the statements below them. `json` carries the rows, the statements and the
citation. `tsv` and `jsonl` are one row per line and carry neither the
statements nor the citation, so they are for piping into something else, not for
curation.

Rows that name the same structure, taxon and DOI under different names are one
finding, because a spreadsheet duplicate is an artefact rather than a second
thing to curate. The comparison folds case on taxon and DOI while preserving
SMILES case, because in SMILES lowercase letters encode aromaticity (for
example, `c1ccccc1` versus `C1CCCCC1`).

## completions

```bash
lotus completions bash > /etc/bash_completion.d/lotus
lotus completions zsh  > "${fpath[1]}/_lotus"
lotus completions fish > ~/.config/fish/completions/lotus.fish
```

`elvish` is also available.

## man

```bash
lotus man | man -l -
```

## export

Write the full LOTUS compound–taxon–reference graph as `frozen.csv`,
`frozen_metadata.csv`, `frozen.manifest.json`, and `frozen.SHA256SUMS` into a
directory you pick. No filters: this is the bulk
exporter, and it writes every referenced occurrence. If QLever cuts a table short
(it answers 200 and appends a truncation notice), the export fails rather than
writing a partial file.

```bash
lotus export --output ./lotus-export
lotus export --output ./lotus-export --year 2025 --now 2026-01-15T00:00:00Z
```

`--output` defaults to the current working directory. `--year` defaults to this
year, and `--now` to the current UTC time. Both are written into the metadata
file, so you can reproduce an export exactly by passing the same values.

While fetching the 4 SPARQL entity tables (`compound_taxon_reference`,
`compounds`, `taxa`, `references`), an interactive terminal shows a transient
progress bar (`[====>---]`) on `stderr` with the completed-table count and the
table currently being fetched. The count is not a percentage of rows or an
estimate of time remaining. Redirected output stays quiet until the final
summary.

The files are:

| File | Contents |
| ---- | -------- |
| `frozen.csv` | One row per compound–taxon–reference association |
| `frozen_metadata.csv` | Key/value export metadata: `endpoint`, `date_created`, `year`, `triplets`, `rows_written` |
| `frozen.manifest.json` | Provenance for citing the export: when, which endpoint, the tool version, the SHA-256 of each query, the counts, and the SHA-256 of each file |
| `frozen.SHA256SUMS` | Checksums of the three files above; `sha256sum -c frozen.SHA256SUMS` verifies them |

`taxon_gbif` is Wikidata's P846: the numeric key GBIF gave a taxon before it
changed identifiers in 2026, which resolves at `https://www.gbif.org/species/<key>`.
It is not the GBIF taxon ID Wikidata now records under P14607
(`https://www.gbif.org/taxon/<id>`). That one is a different, alphanumeric
identifier, few taxa have it yet, and the export does not carry it.

The rows are what the endpoint's index held when the export ran, and the index
trails Wikidata; the manifest records the time so a citation can say so.

Memory: the four SPARQL entity tables (`compound_taxon_reference`, `compounds`,
`taxa`, `references`) are fetched and indexed in memory during the join, while
`frozen.csv` is streamed directly to a same-directory temporary file and renamed
atomically rather than buffered as a full output string in RAM. Run it on a
machine with room for the indexed entity tables.

## export-pubchem-tree

Build three PubChem-format trees as JSON: biological (taxa with the
compounds a reference reports in them), chemical (compound classes from Wikidata subclass-of links), and
NPClassifier (pathway → superclass → class → InChIKey). Each tree is written in
both full form (documentation + metadata + tree) and PubChem compact form
(name-as-key).

```bash
lotus export-pubchem-tree --output ./lotus-trees
lotus export-pubchem-tree --output ./lotus-trees --now 2026-01-15T00:00:00Z
```

Writes six files:

| File | Meaning |
| ---- | ------- |
| `lotus_biological_tree.json` | Full biological tree |
| `lotus_chemical_tree.json` | Full chemical tree |
| `lotus_npclassifier_tree.json` | Full NPClassifier tree |
| `lotus_biological_tree_pubchem.json` | Biological tree, PubChem compact |
| `lotus_chemical_tree_pubchem.json` | Chemical tree, PubChem compact |
| `lotus_npclassifier_tree_pubchem.json` | NPClassifier tree, PubChem compact |

`--output` defaults to the current working directory. `--now` sets the ISO-8601
UTC timestamp recorded in document metadata (defaults to now), and
`--npclassifier-cache-url` overrides the NPClassifier cache CSV URL. The command
fails with an error if the NPClassifier cache CSV cannot be fetched or parsed, or
if QLever cuts a table short. On
an interactive terminal, `stderr` shows the same transient `[====>---]` progress
bar across the 13 fetches (12 SPARQL tables plus the NPClassifier cache CSV).

## archive

Fetch the full set of LOTUS InChIKey-to-SMILES mappings from Wikidata via
QLever, deduplicate by InChIKey (preferring isomeric P2017 over canonical P233),
and package the result as a versioned `tar.gz` with a manifest and SHA-256
checksums. The SMILES are archived as Wikidata holds them; none is parsed or
validated.

```bash
lotus archive --output ./lotus-archive
lotus archive --output ./lotus-archive --now 2026-01-15T00:00:00Z
lotus archive --output ./lotus-archive --publish --dry-run
```

`--output` defaults to the current working directory. `--now` defaults to the
current UTC time and stamps the archive filename and manifest. `--creator` sets
the creator name required by Zenodo metadata (defaults to
`"The LOTUS Initiative"`). The QLever
endpoint is set with the `LOTUS_QLEVER_ENDPOINT` environment variable, the same
override the other subcommands use.

### Zenodo publishing

Deposits declare the CC0 1.0 Universal (`cc-zero`) data license to match Wikidata.

By default, `lotus archive` writes the three files and exits without contacting
Zenodo. Real publishing requires `--publish` **and** the `ZENODO_TOKEN`
environment variable (`ZENODO_SANDBOX_TOKEN` for the sandbox); `archive.yml` only enables both when manually dispatched
with `publish=true` and `secrets.ZENODO_TOKEN`.

`--publish --dry-run` validates the Zenodo metadata and upload plan — checking
that `SOURCE_CODE_URL` is an `https` URL with a `/commit/<40-hex-SHA>` suffix,
and that the three files can be uploaded under distinct names — without sending
anything to Zenodo. A plan that fails either check exits with status 1.

```bash
lotus archive --output ./lotus-archive --publish --dry-run
# With ZENODO_ROOT_DEPOSITION_ID set, a new version is drafted from that record.
# Without it, a fresh record is created.
```

To publish for real:

```bash
export ZENODO_TOKEN=your-token-here
export SOURCE_CODE_URL=https://github.com/lotus-initiative/lotus-explore-rs/commit/abc123...
lotus archive --output ./lotus-archive --publish
```

If `ZENODO_SANDBOX_TOKEN` is set the archive goes to the Zenodo sandbox;
otherwise `ZENODO_TOKEN` publishes to production.

## Exit codes

| Code | Meaning                                       |
| ---- | --------------------------------------------- |
| 0    | Success                                       |
| 1    | The command could not be completed, including a value that parses but is out of range (a mass above the maximum, an inverted year range) |
| 2    | The command line could not be parsed (an unknown flag, a missing value) |

## Endpoints

Queries go to QLever's Wikidata endpoint, and fall back to the Wikidata Query
Service when QLever is unreachable. A query that is _rejected_ is not retried
elsewhere: WDQS would reject it too, and trying would only double the load.

To point the CLI at a different endpoint, set `LOTUS_QLEVER_ENDPOINT`; the
fallback pair is `LOTUS_WDQS_ENDPOINT` and `LOTUS_WDQS_SCHOLARLY_ENDPOINT`.
