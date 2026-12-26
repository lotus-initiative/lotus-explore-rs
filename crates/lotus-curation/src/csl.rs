// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Fetch CSL-JSON metadata from `doi.org` and format full Wikidata
//! `QuickStatements` V1 `CREATE` blocks for missing scholarly references.
//!
//! Resolves journal ISSNs (`P236`) and author ORCIDs (`P496`) against Wikidata
//! when available, degrading gracefully to `P2093` author name strings when an
//! ORCID is absent or unmapped and to the minimal `P31`/`P356` stub when
//! `doi.org` cannot be reached.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use lotus_search::{Http, HttpResponse as _, ResponseFormat};
use serde_json::Value;

use crate::{
    CURATION_SPARQL_PREFIXES, CurationResultRow, escape_quickstatements, escape_sparql_string,
    property, qid_from_uri, qid_number,
};

/// HTTP `Accept` header requesting CSL-JSON via `doi.org` content negotiation.
pub const DOI_CSL_ACCEPT: &str = "application/vnd.citationstyles.csl+json, application/json;q=0.9";

const DEFAULT_SCHOLARLY_TYPE_QID: &str = "Q13442814";
const MAX_LABEL_CHARS: usize = 250;
const MAX_TITLE_CHARS: usize = 400;

const CSL_TYPE_QIDS: &[(&str, &str)] = &[
    ("article", "Q191067"),
    ("article-journal", "Q13442814"),
    ("article-magazine", "Q30070590"),
    ("article-newspaper", "Q5707594"),
    ("book", "Q3331189"),
    ("book-chapter", "Q1980247"),
    ("chapter", "Q1980247"),
    ("dataset", "Q1172284"),
    ("dissertation", "Q1266946"),
    ("document", "Q386724"),
    ("journal-article", "Q13442814"),
    ("paper-conference", "Q23927052"),
    ("patent", "Q253623"),
    ("posted-content", "Q580922"),
    ("proceedings-article", "Q23927052"),
    ("report", "Q10870555"),
    ("review", "Q265158"),
    ("software", "Q7397"),
    ("thesis", "Q1266946"),
    ("webpage", "Q36774"),
];

const CSL_LANGUAGE_QIDS: &[(&str, &str)] = &[
    ("de", "Q188"),
    ("en", "Q1860"),
    ("es", "Q1321"),
    ("fr", "Q150"),
    ("it", "Q652"),
    ("ja", "Q5287"),
    ("la", "Q397"),
    ("nl", "Q7411"),
    ("pl", "Q809"),
    ("pt", "Q5146"),
    ("ru", "Q7737"),
    ("zh", "Q7850"),
];

const DATE_FIELDS: &[&str] = &["issued", "published-print", "published-online", "published"];
const NAME_PARTS: &[&str] = &[
    "given",
    "dropping-particle",
    "non-dropping-particle",
    "family",
    "suffix",
];
const ORCID_FIELDS: &[&str] = &["ORCID", "orcid", "_orcid", "_ORCID"];

/// Pre-resolved Wikidata items for a reference's journal ISSNs and author ORCIDs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CslWikidataCache {
    /// Map from ISSN string (`P236`) to lowest numeric journal QID.
    pub journals_by_issn: HashMap<String, String>,
    /// Map from normalized ORCID string (`P496`) to lowest numeric author QID.
    pub authors_by_orcid: HashMap<String, String>,
}

/// SPARQL query resolving journal QIDs by ISSN (`P236`).
#[must_use]
pub fn issn_lookup_query(issns: &[String]) -> String {
    let values = issns
        .iter()
        .map(|v| format!("\"{}\"", escape_sparql_string(v)))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{CURATION_SPARQL_PREFIXES}\n\
         SELECT ?key ?item WHERE {{\n  \
           VALUES ?key {{ {values} }}\n  \
           ?item wdt:P236 ?key .\n\
         }}"
    )
}

/// SPARQL query resolving author QIDs by ORCID (`P496`).
#[must_use]
pub fn orcid_lookup_query(orcids: &[String]) -> String {
    let values = orcids
        .iter()
        .map(|v| format!("\"{}\"", escape_sparql_string(v)))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{CURATION_SPARQL_PREFIXES}\n\
         SELECT ?key ?item WHERE {{\n  \
           VALUES ?key {{ {values} }}\n  \
           ?item wdt:P496 ?key .\n\
         }}"
    )
}

/// Strip HTML/XML tags and collapse internal whitespace into single ASCII spaces.
///
/// Only strips `<…>` spans whose opening `<` is immediately followed by an
/// ASCII letter, `/`, or `!`, leaving mathematical inequalities such as `<10 nM`
/// and unclosed `<` intact.
fn clean_text(raw: &str) -> String {
    let mut no_tags = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = rest.find('<') {
        no_tags.push_str(rest.get(..open).unwrap_or(""));
        let after_lt = rest.get(open + 1..).unwrap_or("");
        let starts_tag = after_lt
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!'));
        if starts_tag && let Some(close) = after_lt.find('>') {
            no_tags.push(' ');
            rest = after_lt.get(close + 1..).unwrap_or("");
        } else {
            no_tags.push('<');
            rest = after_lt;
        }
    }
    no_tags.push_str(rest);
    no_tags.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn csl_title(csl: &Value) -> Option<String> {
    let raw = match csl.get("title")? {
        Value::String(s) => s.as_str(),
        Value::Array(arr) => arr.first()?.as_str()?,
        _ => return None,
    };
    let cleaned = clean_text(raw);
    (!cleaned.is_empty()).then_some(cleaned)
}

fn csl_type_qid(csl: &Value) -> &'static str {
    csl.get("type")
        .and_then(Value::as_str)
        .and_then(|kind| {
            CSL_TYPE_QIDS
                .iter()
                .find(|&&(k, _)| k == kind)
                .map(|&(_, qid)| qid)
        })
        .unwrap_or(DEFAULT_SCHOLARLY_TYPE_QID)
}

fn csl_language(csl: &Value) -> (Option<&'static str>, Option<&'static str>) {
    let Some(raw) = csl.get("language").and_then(Value::as_str) else {
        return (Some("en"), None);
    };
    let primary = raw
        .trim()
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if primary.is_empty() {
        return (Some("en"), None);
    }
    CSL_LANGUAGE_QIDS
        .iter()
        .find(|&&(code, _)| code == primary)
        .map_or((None, None), |&(code, qid)| (Some(code), Some(qid)))
}

fn json_u32(value: &Value) -> Option<u32> {
    value
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<u32>().ok()))
}

const fn days_in_month(year: u32, month: u32) -> u32 {
    let is_leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    match month {
        2 if is_leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn format_date_parts(year: u32, month: Option<u32>, day: Option<u32>) -> Option<String> {
    if !(1..=9999).contains(&year) {
        return None;
    }
    let Some(m) = month.filter(|m| (1..=12).contains(m)) else {
        return Some(format!("+{year:04}-01-01T00:00:00Z/9"));
    };
    let max_day = days_in_month(year, m);
    let Some(d) = day.filter(|d| (1..=max_day).contains(d)) else {
        return Some(format!("+{year:04}-{m:02}-01T00:00:00Z/10"));
    };
    Some(format!("+{year:04}-{m:02}-{d:02}T00:00:00Z/11"))
}

fn parse_raw_iso_date(raw: &str) -> Option<String> {
    let prefix: String = raw.trim().chars().take(10).collect();
    let mut parts = prefix.split('-');
    let year = parts.next()?.parse::<u32>().ok()?;
    let month = parts.next().and_then(|s| s.parse::<u32>().ok());
    let day = parts.next().and_then(|s| s.parse::<u32>().ok());
    format_date_parts(year, month, day)
}

fn csl_publication_date(csl: &Value) -> Option<String> {
    for field in DATE_FIELDS {
        let Some(date_obj) = csl.get(*field) else {
            continue;
        };
        if let Some(parts) = date_obj
            .get("date-parts")
            .and_then(Value::as_array)
            .and_then(|outer| outer.first())
            .and_then(Value::as_array)
            && let Some(year) = parts.first().and_then(json_u32)
        {
            let month = parts.get(1).and_then(json_u32);
            let day = parts.get(2).and_then(json_u32);
            if let Some(formatted) = format_date_parts(year, month, day) {
                return Some(formatted);
            }
        }
        if let Some(raw) = date_obj.get("raw").and_then(Value::as_str)
            && let Some(formatted) = parse_raw_iso_date(raw)
        {
            return Some(formatted);
        }
    }
    None
}

fn normalize_orcid(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("https://orcid.org/")
        .or_else(|| trimmed.strip_prefix("http://orcid.org/"))
        .or_else(|| trimmed.strip_prefix("orcid.org/"))
        .unwrap_or(trimmed);
    let candidate = stripped.to_ascii_uppercase();
    let bytes = candidate.as_bytes();
    if bytes.len() != 19 {
        return None;
    }
    for (idx, &byte) in bytes.iter().enumerate() {
        let valid = match idx {
            4 | 9 | 14 => byte == b'-',
            18 => byte.is_ascii_digit() || byte == b'X',
            _ => byte.is_ascii_digit(),
        };
        if !valid {
            return None;
        }
    }
    Some(candidate)
}

fn extract_issns(csl: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let Some(issn_val) = csl.get("ISSN") else {
        return out;
    };
    let mut push_one = |s: &str| {
        let trimmed = s.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
            out.push(trimmed.to_owned());
        }
    };
    match issn_val {
        Value::String(s) => push_one(s),
        Value::Array(arr) => {
            for item in arr {
                if let Some(s) = item.as_str() {
                    push_one(s);
                }
            }
        }
        _ => {}
    }
    out
}

fn author_orcid(author: &Value) -> Option<String> {
    ORCID_FIELDS
        .iter()
        .find_map(|field| author.get(*field).and_then(Value::as_str))
        .and_then(normalize_orcid)
}

fn extract_orcids(csl: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let Some(authors) = csl.get("author").and_then(Value::as_array) else {
        return out;
    };
    for author in authors {
        if let Some(orcid) = author_orcid(author)
            && seen.insert(orcid.clone())
        {
            out.push(orcid);
        }
    }
    out
}

fn format_author_name(author: &Value) -> Option<String> {
    if let Some(literal) = author.get("literal").and_then(Value::as_str) {
        let cleaned = clean_text(literal);
        if !cleaned.is_empty() {
            return Some(cleaned);
        }
    }
    let joined = NAME_PARTS
        .iter()
        .filter_map(|field| author.get(*field).and_then(Value::as_str))
        .map(clean_text)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!joined.is_empty()).then_some(joined)
}

fn format_pmid(csl: &Value) -> Option<String> {
    let raw = csl.get("PMID").and_then(scalar_text)?;
    let trimmed = raw
        .strip_prefix("pmid:")
        .or_else(|| raw.strip_prefix("PMID:"))
        .unwrap_or(&raw)
        .trim();
    (!trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit())).then(|| trimmed.to_owned())
}

fn format_pmcid(csl: &Value) -> Option<String> {
    let raw = csl.get("PMCID").and_then(scalar_text)?;
    let trimmed = raw
        .get(..3)
        .filter(|prefix| prefix.eq_ignore_ascii_case("pmc"))
        .map_or(raw.as_str(), |_| raw.get(3..).unwrap_or(""))
        .trim();
    let valid = trimmed
        .bytes()
        .next()
        .is_some_and(|first| matches!(first, b'1'..=b'9'))
        && trimmed.bytes().all(|b| b.is_ascii_digit());
    valid.then(|| trimmed.to_owned())
}

fn format_pages(csl: &Value) -> Option<String> {
    let raw = csl
        .get("page")
        .or_else(|| csl.get("article-number"))
        .and_then(scalar_text)?;
    let normalized = raw.replace("--", "-").replace('–', "-");
    (!normalized.trim().is_empty()).then(|| normalized.trim().to_owned())
}

fn push_authors(out: &mut String, csl: &Value, cache: &CslWikidataCache) {
    let Some(authors) = csl.get("author").and_then(Value::as_array) else {
        return;
    };
    for (idx, author) in authors.iter().enumerate() {
        let ordinal = idx + 1;
        let name = format_author_name(author).map(|n| escape_quickstatements(&n));
        let orcid = author_orcid(author);
        if let Some(ref oid) = orcid
            && let Some(qid) = cache.authors_by_orcid.get(oid)
        {
            let _ = write!(out, "\n  LAST|P50|{qid}|P1545|\"{ordinal}\"");
            if let Some(ref stated) = name {
                let _ = write!(out, "|P1932|\"{stated}\"");
            }
        } else if let Some(ref stated) = name {
            let _ = write!(out, "\n  LAST|P2093|\"{stated}\"|P1545|\"{ordinal}\"");
            if let Some(ref oid) = orcid {
                let _ = write!(out, "|P496|\"{oid}\"");
            }
        }
    }
}

/// Format a CSL-JSON object returned by `doi.org` into a full Wikidata
/// `QuickStatements` V1 scholarly-article `CREATE` block.
///
/// Always emits the normalized uppercase DOI on `P356` so [`crate::CreationLedger`]
/// tracks creations consistently across minimal and enriched blocks.
#[must_use]
pub fn format_csl_reference_block(
    doi: &str,
    csl: &Value,
    cache: &CslWikidataCache,
) -> Option<String> {
    if !csl.is_object() {
        return None;
    }
    let normalized_doi = lotus_model::normalize_doi(doi)?;
    let escaped_doi = escape_quickstatements(&normalized_doi);
    let title = csl_title(csl);
    let label = title.as_deref().map_or_else(
        || escaped_doi.clone(),
        |t| escape_quickstatements(&truncate_chars(t, MAX_LABEL_CHARS)),
    );
    let type_qid = csl_type_qid(csl);
    let (lang_code, lang_qid) = csl_language(csl);

    let mut out = format!(
        "## {escaped_doi} — reference\nCREATE\n  LAST|Len|\"{label}\"\n  LAST|P31|{type_qid}\n  LAST|{}|\"{escaped_doi}\"",
        property::DOI,
    );
    if let Some(ref t) = title
        && let Some(code) = lang_code
    {
        let escaped_title = escape_quickstatements(&truncate_chars(t, MAX_TITLE_CHARS));
        let _ = write!(out, "\n  LAST|P1476|{code}:\"{escaped_title}\"");
    }
    if let Some(qid) = lang_qid {
        let _ = write!(out, "\n  LAST|P407|{qid}");
    }
    if let Some(date) = csl_publication_date(csl) {
        let _ = write!(out, "\n  LAST|P577|{date}");
    }
    if let Some(journal_qid) = extract_issns(csl)
        .iter()
        .find_map(|issn| cache.journals_by_issn.get(issn))
    {
        let _ = write!(out, "\n  LAST|P1433|{journal_qid}");
    }
    if let Some(volume) = csl.get("volume").and_then(scalar_text) {
        let _ = write!(out, "\n  LAST|P478|\"{}\"", escape_quickstatements(&volume));
    }
    if let Some(issue) = csl.get("issue").and_then(scalar_text) {
        let _ = write!(out, "\n  LAST|P433|\"{}\"", escape_quickstatements(&issue));
    }
    if let Some(pages) = format_pages(csl) {
        let _ = write!(out, "\n  LAST|P304|\"{}\"", escape_quickstatements(&pages));
    }
    if let Some(pmid) = format_pmid(csl) {
        let _ = write!(out, "\n  LAST|P698|\"{pmid}\"");
    }
    if let Some(pmcid) = format_pmcid(csl) {
        let _ = write!(out, "\n  LAST|P932|\"{pmcid}\"");
    }
    push_authors(&mut out, csl, cache);
    Some(out)
}

fn parse_key_qid_map(body: &str) -> HashMap<String, String> {
    let mut resolved: HashMap<String, String> = HashMap::new();
    let Ok(json) = serde_json::from_str::<Value>(body) else {
        return resolved;
    };
    let Some(bindings) = json
        .get("results")
        .and_then(|v| v.get("bindings"))
        .and_then(Value::as_array)
    else {
        return resolved;
    };
    for binding in bindings {
        let Some(key) = binding
            .get("key")
            .and_then(|v| v.get("value"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let Some(qid) = binding
            .get("item")
            .and_then(|v| v.get("value"))
            .and_then(Value::as_str)
            .and_then(qid_from_uri)
        else {
            continue;
        };
        match resolved.get(key) {
            Some(existing) if qid_number(existing) <= qid_number(qid) => {}
            _ => {
                resolved.insert(key.to_owned(), qid.to_owned());
            }
        }
    }
    resolved
}

async fn lookup_key_qids<H: Http>(http: &H, query: &str) -> HashMap<String, String> {
    let Ok(answer) =
        lotus_search::execute_with_fallback(http, query, ResponseFormat::SparqlJson).await
    else {
        return HashMap::new();
    };
    answer
        .text()
        .map_or_else(|_| HashMap::new(), |body| parse_key_qid_map(&body))
}

/// Fetch CSL-JSON for `doi` from `doi.org` and resolve journal ISSNs (`P236`)
/// and author ORCIDs (`P496`) against Wikidata to build a full `CREATE` block.
///
/// # Errors
/// Returns a concise reason when `doi` is invalid, `doi.org` fails or answers
/// with a non-200 status, or the body is not a CSL-JSON object.
pub async fn fetch_doi_reference_block<H: Http>(http: &H, doi: &str) -> Result<String, String> {
    let normalized = lotus_model::normalize_doi(doi).ok_or_else(|| "invalid DOI".to_owned())?;
    let url = lotus_model::doi_url(&normalized).ok_or_else(|| "invalid DOI".to_owned())?;
    let response = http
        .get(&url, DOI_CSL_ACCEPT)
        .await
        .map_err(|e| e.to_string())?;
    let status = response.status();
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    let body = response.text().await.map_err(|e| e.to_string())?;
    let csl: Value = serde_json::from_str(&body).map_err(|e| format!("not JSON: {e}"))?;
    let issns = extract_issns(&csl);
    let orcids = extract_orcids(&csl);
    let mut cache = CslWikidataCache::default();
    if !issns.is_empty() {
        cache.journals_by_issn = lookup_key_qids(http, &issn_lookup_query(&issns)).await;
    }
    if !orcids.is_empty() {
        cache.authors_by_orcid = lookup_key_qids(http, &orcid_lookup_query(&orcids)).await;
    }
    format_csl_reference_block(&normalized, &csl, &cache)
        .ok_or_else(|| "CSL payload was not a JSON object".to_owned())
}

/// Per-batch cache of `doi.org` CSL-JSON enrichment results keyed by
/// normalized uppercase DOI.
#[derive(Debug, Clone, Default)]
pub struct DoiReferenceCache(HashMap<String, Result<String, String>>);

/// Upgrade minimal DOI reference dependency stubs in `rows` using `doi.org`
/// CSL-JSON metadata, caching per normalized DOI inside `cache`.
///
/// On failure the minimal `P31`/`P356` stub is kept and a curator note records
/// why metadata enrichment was unavailable.
pub async fn enrich_reference_dependencies_with_cache<H: Http>(
    http: &H,
    rows: &mut [CurationResultRow],
    cache: &mut DoiReferenceCache,
) {
    for row in rows {
        let Some(doi) = row
            .input
            .doi
            .as_deref()
            .and_then(lotus_model::normalize_doi)
        else {
            continue;
        };
        let stub = crate::knowledge::reference_stub_for_doi(&doi);
        let Some(idx) = row.dependency_blocks.iter().position(|b| b == &stub) else {
            continue;
        };
        let outcome = if let Some(cached) = cache.0.get(&doi) {
            cached.clone()
        } else {
            let fetched = fetch_doi_reference_block(http, &doi).await;
            cache.0.insert(doi.clone(), fetched.clone());
            fetched
        };
        match outcome {
            Ok(full_block) => {
                if let Some(slot) = row.dependency_blocks.get_mut(idx) {
                    *slot = full_block;
                }
            }
            Err(reason) => {
                if !row.note.is_empty() {
                    row.note.push_str("; ");
                }
                let _ = write!(
                    row.note,
                    "doi.org metadata unavailable ({reason}); reference CREATE block has only P31 and P356"
                );
            }
        }
    }
}

/// Upgrade minimal DOI reference dependency stubs in `rows` using a fresh
/// per-call cache.
pub async fn enrich_reference_dependencies<H: Http>(http: &H, rows: &mut [CurationResultRow]) {
    let mut cache = DoiReferenceCache::default();
    enrich_reference_dependencies_with_cache(http, rows, &mut cache).await;
}

#[cfg(test)]
#[path = "csl/tests.rs"]
mod tests;
