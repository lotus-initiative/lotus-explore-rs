# Deployment

The site is published by `.github/workflows/deploy.yml` with
`actions/upload-pages-artifact` + `actions/deploy-pages`, and is served from
`https://lotus-initiative.github.io/lotus-explore-rs/`. The measurements further
down were taken with `curl` against whichever host was live at the time; where
they name `lotus.nprod.net`, that is history.

## The canonical host is `lotus-initiative.github.io`

There is no custom domain. The `github.io` name _is_ the site, published from
the `lotus-initiative` organisation, and the path segment is the repository name.
That is the reverse of the previous arrangement, where `lotus.nprod.net` was a
CNAME and GitHub Pages 301'd `lotusnprod.github.io` to it -- which made the
`github.io` name a redirect rather than an address, and the reason the generated
artefacts were once pinned to the custom domain.

Measured against the current host:

| Request                                                        | Result                      |
| -------------------------------------------------------------- | --------------------------- |
| `https://lotus-initiative.github.io/lotus-explore-rs/`         | 200                         |
| `https://lotus-initiative.github.io/lotus-explore-rs/search`   | 301 -> `.../search/`        |
| `https://lotus-initiative.github.io/lotus-explore-rs/search/`  | 200, byte-identical to root |
| `https://lotus-initiative.github.io/lotus-explore-rs/llms.txt` | 200 `text/plain`            |

GitHub Pages serves a directory only when the request has the slash, and the client-side routes are directories
in the published artefact rather than a server rewrite. `search/` and `/` serve
the same bytes, so a refresh on any route boots the app rather than
GitHub's 404. The per-route directories are what do the work, which is the
opposite of the SPA-rewrite approach the `_redirects` file describes for the
Cloudflare path. The artefact still carries a `404.html`: the `Dockerfile`
copies the app's `index.html` to it, so a route with no directory (a typo, an
old link) boots the app and lets its router show the not-found page instead of
GitHub's, and `deploy.yml` fails the deploy if it is missing.

`base_url` in `metadata/site-metadata.json` is the one value every generated
artefact derives from: `llms.txt`, `robots.txt`'s `Sitemap:`, `sitemap.xml`,
`humans.txt`, `security.txt`'s `Canonical:`, and the `ai-catalog.json`
`documentationUrl`, `logoUrl` and per-tool `url` fields. `lotus_home_url` is
optional and defaults to the origin of `base_url`.

### Changing the host

`rg --hidden lotus-initiative.github.io` returns some fifty hits (`--hidden`
because `.well-known/` is a dotfile directory), but almost every hit is generated
output that is committed to the tree. There is exactly **one** value to edit,
plus one hand-written mirror of it, and tests fail if either is missed.

| File                          | Kind          | On a host change                                                      |
| ----------------------------- | ------------- | --------------------------------------------------------------------- |
| `metadata/site-metadata.json` | **source**    | **Edit `base_url`. This is the change.**                              |
| `index.html`                  | hand-written  | **Edit 3 URLs**: `og:url`, JSON-LD `@id`, JSON-LD `url`. A test fails if you do not. |
| `build.rs`, `build/tests.rs`  | test fixtures | No action. Pinned to the real host on purpose.                        |
| `docs/DEPLOYMENT.md`, `docs/PERFORMANCE.md`, `docs/CITATION.md` | prose | No action for the measurements, which are history; update the citation link. |
| `src/vendor_assets.rs` and its tests | comment | No action. Names the published subpath to explain a relative URL.    |

Nothing else in the tree names the host as a value; the list is
`HOST_BEARING_SOURCES` in `build/tests.rs`.

The 10 generated files listed in `GENERATED_METADATA` in `build.rs` are
`public/llms.txt`, `public/humans.txt`, `public/robots.txt`,
`public/sitemap.xml`, `public/site.webmanifest`, `public/_headers`,
`public/_redirects`, `public/.well-known/ai-catalog.json`,
`public/.well-known/agent-skills.json`, and `public/.well-known/security.txt`.
They are committed, regenerated from `base_url` on every build, and never edited
by hand. `public/.well-known/api-catalog.json` is the exception: it is
hand-maintained.

`index.html` is the one file that stays hand-written: it is what dx serves, and
having build.rs write into it would fight the dev server's `watch_path` on that
path. Its inline script rewrites `rel=canonical`, the `hreflang` alternates and
`og:url` from `window.location.origin`, so those cannot go stale for a browser;
the JSON-LD `@id` / `url` have no such rewrite, and a scraper that runs no
script reads the static `og:url`. Those are the three URLs to edit by hand.

```sh
# 1. edit base_url in metadata/site-metadata.json
# 2. edit og:url and the JSON-LD @id / url in index.html
# 3. regenerate, and let the tests confirm nothing was missed
cargo build -p lotus-explore-rs
cargo nextest run -p lotus-explore-rs --test buildrs
```

- `index_html_agrees_with_base_url` fails if `index.html` and `base_url`
  disagree.
- `only_the_documented_files_name_the_live_host` walks the whole app and fails
  if any file names the live host without being generated or being one of the
  exceptions above, so a new hardcoded copy is a build failure and not something
  the next host change silently misses.
- `every_host_bearing_artefact_follows_base_url` re-derives all seven generated
  files from three different `base_url` values, so a generator that stops
  following the source is caught without touching the real config.

These run under `./mk test` and CI as the `buildrs` test target declared in
`apps/lotus-explore-rs/Cargo.toml`.

## `llms.txt` fails the Lighthouse audit, and the file is fine

Lighthouse reports "llms.txt does not follow recommendations -- The llms.txt
file should be a Markdown file containing at least one H1 header", unscored. The
description is generic; the actual failure is that **Lighthouse fetches
`/llms.txt` at the origin root, and this app is served from a subpath.**

| Request                                             | Result                       |
| --------------------------------------------------- | ---------------------------- |
| `https://lotus-initiative.github.io/llms.txt`                  | **404** `text/html` |
| `https://lotus-initiative.github.io/lotus-explore-rs/llms.txt` | 200 `text/plain`    |

The origin root is the organisation's own Pages site, a different deployment that
this repository does not publish to, so the 404 body is that site's HTML. The same
holds for `robots.txt`, which crawlers also read only at the origin root. The file
this repo generates is served correctly and does have an H1 on line 1, a
blockquote summary, H2 sections and absolute Markdown links.

The audit is marked **not applicable**, not failed, which is Chrome's documented
behaviour for a 404, and `agentic-browsing` scores 100 with it in that state.
Nothing is being penalised; the "should contain an H1" wording is the audit's
boilerplate description, not a finding about this file.

The audit has two outcomes for this file, and the message text is the same for
both. Read
`core/audits/agentic/llms-txt.js`: a **404 is `notApplicable`**, and only a
**2xx with unusable content** scores 0 and prints "does not follow
recommendations". The boilerplate blames a missing `# H1` header, which this
file has on line 1. If a report shows that failure title, the fetch succeeded
and returned something that is not Markdown, which is what a root that answers
200 instead of 404 for unknown paths would serve. The fix is the same either way:
publish `llms.txt` at the origin root.

There are two ways an audit can find the file, and the second is now correct:

1. **`/llms.txt` at the origin** --- needs a file at the origin root, which is
   the other site's repository. Not reachable from here.
2. **A `Link` header advertising it** --- emitted by `_headers`, which GitHub
   Pages ignores, so nothing is sent on the live host. Measured: no `Link`
   header at all. These targets used to be root-relative, which resolved to the
   domain root and 404'd on the subpath deploy; they are now absolute from
   `base_url`, so they are correct on any host that honours `_headers`, and all
   seven are verified 200 against the live host.

## The `webmcp-*` audits report no tools, and that was not a markup gap

The three WebMCP audits come back empty or not applicable:

| Audit                     | Result against the live host |
| ------------------------- | ---------------------------- |
| `webmcp-registered-tools` | informative, empty list      |
| `webmcp-form-coverage`    | not applicable               |
| `webmcp-schema-validity`  | not applicable               |

Measured with Lighthouse 13.5.0 against the host of the time,
`lotus.nprod.net/lotus-explore-rs/`. Every form in the client did carry
`toolname` and `tooldescription` (`search_panel.rs`,
`data_curation_page/sections/add_row.rs` and `tsv_import.rs`), so the markup was
never the problem. The cause is **when** those attributes exist:

- `webmcp.js` (the gatherer) subscribes to CDP `WebMCP.toolsAdded` and reads
  `artifacts.Inputs.forms`, which is the accessibility tree at load;
- the forms are rendered by the WASM client, so their annotations appear seconds
  after the document loaded.

At document start there is no form and no tool, so there is nothing to report.
`assets/js/webmcp.js` now registers the same capabilities imperatively with
`document.modelContext.registerTool` from a deferred script in the head, which
is before the app has rendered. `DESIGN_SYSTEM.md` has the rules that script
follows; `the_webmcp_tool_surface_is_loaded_and_names_real_elements` in
`build/tests.rs` is the gate.

What this cannot fix looks like the same failure: a tool registered in a browser is visible to an agent that
opens the page. There is no endpoint an agent can fetch. For that, the
`.well-known/` documents and `llms.txt` are the surface, and they are all served
from the subpath.

## HTTPS is enforced by the host, not by `_redirects`

Measured on the live host on 2026-12-23:

| Request                                                 | Result                         |
| ------------------------------------------------------- | ------------------------------ |
| `http://lotus-initiative.github.io/lotus-explore-rs/`   | 301 to the `https://` address  |
| `https://lotus-initiative.github.io/lotus-explore-rs/`  | 200, `strict-transport-security: max-age=31556952` |
| `/lotus-explore-rs/no-such-route`                       | **404**, served `404.html`     |

The redirect and the HSTS header are GitHub's own for `github.io`. They do not
come from this repository: GitHub Pages implements neither `_redirects` nor
`_headers`, which the 404 for an unknown route shows (the `/* 200` SPA rewrite in
`_redirects` would answer 200). The HSTS value is also GitHub's, not the
`max-age=63072000` that `_headers` asks for.

For a host that does honour these files, `_redirects` carries a host-level
HTTP-to-HTTPS rule ahead of the SPA rewrite. Moving to Cloudflare Pages or
Netlify activates that, and `_headers`, unchanged.

## No `Cross-Origin-Opener-Policy` is delivered

Scanners also report "Ensure proper origin isolation with COOP", unscored. The
cause is that GitHub Pages ignores `_headers`, so it is not fixable from this
repository. Measured on the live host, **no `cross-origin-*` header is sent at
all** --- not `Cross-Origin-Opener-Policy`, not `Cross-Origin-Embedder-Policy`,
not `Cross-Origin-Resource-Policy` --- even though `_headers` requests all
three. GitHub Pages ignores the file.

Turning COOP on is **safe for this app**. The three things that break under
`same-origin` were each checked:

| Risk under COOP                                                                | This app                                                                                                                                            |
| ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| A popup that writes back through `window.opener`                               | No read of `window.opener` anywhere. The two `open_with_url*` call sites are download triggers, where severing the opener is the desired behaviour. |
| `target="_blank"` links losing their opener                                    | Every one already carries `rel="noopener noreferrer"`, so the protection COOP adds is already in place per-link.                                    |
| COOP+COEP together setting `crossOriginIsolated`, which some apps then require | No `SharedArrayBuffer`, no `Atomics`, no `crossOriginIsolated` check. The wasm module needs neither.                                                |

The Ketcher iframe at `assets/ketcher/index.html` is same-origin, so it is
unaffected by COEP `credentialless`, and COOP does not gate iframes at all.

So `same-origin` plus `credentialless` is available as pure hardening at no
functional cost. Like the HTTPS redirect, it needs a host that honours the
headers: moving off GitHub Pages, or fronting it with a CDN that sets them.

## `_headers` is not honoured on the production path

`apps/lotus-explore-rs/build.rs` generates `public/_headers` with a full policy:
HSTS, `Content-Security-Policy`, `X-Frame-Options`, `Referrer-Policy`,
`Permissions-Policy`, plus the corrected cache rules. That file is Cloudflare
Pages / Netlify syntax. GitHub Pages has no equivalent and ignores it.

Measured on the live host:

| Header                      | In `_headers`  | Actually sent               |
| --------------------------- | -------------- | --------------------------- |
| `Content-Security-Policy`   | yes            | absent                      |
| `X-Frame-Options`           | yes            | absent                      |
| `Strict-Transport-Security` | `max-age=63072000` | GitHub's own `max-age=31556952` |
| `Cache-Control`             | per-path rules | `max-age=600` on everything |

So the security headers and the cache policy in `_headers` are documentation of
intent for a future CDN, not a description of the current host. `_headers` is
kept because it is correct and costs nothing, and because the Ketcher iframe
rule in it is the only place the `frame-ancestors` conflict is resolved in
writing --- but do not read it as a claim about production.

### What honouring it does to the app, measured

Turning `_headers` on is not a no-op for the page. Lighthouse 13.5.0 against the
release bundle behind a static server that applies this file, mobile, before and
after the three fixes below:

| Category                | Before                                      | After |
| ----------------------- | ------------------------------------------- | ----- |
| accessibility           | 95                                          | 100   |
| best-practices          | 92                                          | 100   |
| seo                     | 91                                          | 100   |
| agentic-browsing        | 100                                         | 100   |

Before the fixes the browser showed an unstyled "Loading the explorer…" forever.

Three separate faults, all of them invisible on GitHub Pages precisely because
it sends no CSP:

1. **The `script-src` hash did not match `index.html`.** CSP runs an inline
   script only when its exact text is in the policy, and the digest in `_headers`
   was a hand-copied `sha256-o1bjP…` left over from an earlier revision of the
   head script. Chrome's own error named the digest it wanted:
   `sha256-xDkQ79YpS0oeYWZEU34MuSh30V9OGoPPH4ce6t+fFUA=`. So the document's
   only inline script --- the one that sets `rel=canonical`, the hreflang set,
   the manifest link, the base path and the stylesheet link --- never ran. That
   is where the hreflang and `landmark-one-main` failures came from too.
   `build.rs` now computes the sources from `index.html` itself
   (`inline_script_hashes`), and `the_csp_carries_the_digest_of_every_inline_script`
   in `build/tests.rs` fails if the two files ever disagree again.
2. **The Trusted Types policy was created after the first sink.** Under
   `require-trusted-types-for 'script'`, `bootstrap.src = …` is a sink, it
   throws with no default policy, and an exception inside that IIFE ends it
   before the `createPolicy` call at the bottom --- so the policy was never
   created and the WASM client's `innerHTML` sinks threw as well. It is now the
   first statement in the script.
3. **`script-src` had no `'unsafe-eval'`.** `'wasm-unsafe-eval'` permits
   WebAssembly compilation and nothing else, and this client evaluates strings:
   the theme effect, the RDKit bridge, the example buttons. Measured without it,
   the theme effect threw an `EvalError`, an effect in the same flush panicked
   (`RuntimeError: unreachable`), and the boot shell was never removed --- the
   page rendered _behind_ "Loading the explorer…" forever.

   `'unsafe-eval'` is now in the policy, and `require-trusted-types-for
'script'` is out of it, which is not a preference: `eval` is a Trusted Types
   sink, and a policy written in JavaScript cannot return a `TrustedScript`, so
   the two directives cannot both stand with a Dioxus client. The default policy
   `index.html` creates is still there --- first in its inline script, ahead of
   every sink --- so putting enforcement back is adding the directive to the
   generated string once nothing evaluates strings.

The cache rules were broken in the same file, and this measurement is what found
it. Two of the rules never applied to anything:

- the hashed-bundle rule was `/**/assets/*`, which needs a directory in front of
  `assets` and therefore does not match `/assets/<name>-<hash>.<ext>`, which is
  where `dx` writes it. Lighthouse `cache-insight` reported the 12 KiB glue with
  a zero cache lifetime;
- `/assets/lotus-explore.css` was written indented, which in this syntax reads as
  another header of the block above rather than as a path, so that rule had no
  effect either.

Both are fixed, `every_headers_path_starts_its_line` in `build/tests.rs` is the
gate, and the unhashed assets (`/assets/lotus-explore.css`, `/assets/js/*`,
`/assets/vendor/*`) still revalidate because they are written after `/assets/*`.

The cache rule is still the largest host-level performance win, because the
content-hashed glue and the 2.1 MiB module are immutable by construction while
every returning visitor revalidates both after 600 s:

| Asset                                       | `_headers` asks for           | Actually sent |
| ------------------------------------------- | ----------------------------- | ------------- |
| `assets/lotus-explore-rs-dxh<hash>.js`      | `max-age=31536000, immutable` | `max-age=600` |
| `assets/lotus-explore-rs_bg-dxh<hash>.wasm` | `max-age=31536000, immutable` | `max-age=600` |

Until this moves to a CDN host, that part is a deployment decision (move off
GitHub Pages or front it), not something a change to this repository can fix.

## `.br` files are uploaded and never served

`pre_compress = true` in `Dioxus.toml` makes `dx` emit a `.br` sibling for
everything under `assets/`. Those siblings are uploaded and are individually
fetchable:

| Request                       | Result                                  |
| ----------------------------- | --------------------------------------- |
| `assets/lotus-explore.css`    | 200, `content-encoding: gzip`, 11500 B  |
| `assets/lotus-explore.css.br` | 200, `application/octet-stream`, 9730 B |

The host gzips on the fly and never negotiates the precompressed brotli. The
consequence is measurable on the critical path, measured 2026-12-23 against the
live host with `curl`:

| Encoding | wasm transfer | how it is reached                     |
| -------- | ------------- | ------------------------------------- |
| brotli   | 665 KiB       | requested directly; nothing links it  |
| gzip     | 891 KiB       | what `Accept-Encoding: br` still gets |

226 KiB, worth roughly 1.1 s at mobile throttling --- a larger LCP lever than
every optimisation in [`PERFORMANCE.md`](PERFORMANCE.md) combined. The `.br`
files remain in the artifact because they are the right thing to ship for any
host that does negotiate them.

The brotli sibling **is deployed and is never fetched**. A link to it is not the fix either — the host
serves `.br` as `application/octet-stream`, so `instantiateStreaming` would
reject it. This needs a host that negotiates encoding, which is the same
conclusion the section above reaches about `_headers`.

## What GitHub Pages actually honours

Three things, and none of them is a header this repository controls:

- **`filename` hashing** --- trivially, because it is just static file serving.
  All correctness therefore rests on hashed bundle names; nothing depends on a
  `Cache-Control` the host will not send.
- **HTTPS**, enforced with its own HSTS header, and a custom domain.
- **`.nojekyll`**, if added, to skip Jekyll processing.

There is no mechanism for setting a response header. The one lever that does work is
reducing what has to be transferred, which is why the release profile work went
where it did.

## Practical consequences

1. `max-age=600` on everything means users revalidate the whole bundle roughly
   every ten minutes. Since the bundle names are content-hashed, a revalidation
   returns 304 and costs almost nothing; this is why the hashed-asset strategy
   matters more on Pages than the header policy does.
2. Nothing may depend on a long-lived immutable cache for correctness. The
   unhashed assets (`assets/lotus-explore.css`, `assets/js/*` and
   `assets/ketcher/*`) would be pinned stale for an hour on a host that honoured
   the 1 hour rule. They are the only assets that would suffer, and an hour of staleness is a CSS refresh,
   not a broken app.
3. Moving to Cloudflare Pages or Netlify would activate `_headers` unchanged,
   turning brotli negotiation and the security headers on with no code change.
   That is the cheapest available win on this page and it is a hosting decision,
   not an engineering one.

## Local measurement

The Dioxus dev server serves the bundle without the `.br` siblings and without
`_headers`, so Lighthouse against it overstates transfer and understates cache
behaviour. To measure what a real host does, serve
`target/dx/lotus-explore-rs/release/web/public` with a static server that serves
the `.br` sibling when the request carries `Accept-Encoding: br` **and sends an
ETag or `Last-Modified`** --- without a validator, Chrome re-fetches the same
URL for every reference and reports a phantom cost. See `PERFORMANCE.md` for the
size this caught.
