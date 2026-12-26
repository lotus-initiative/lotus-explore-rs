// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Wikidata QID, DOI, formula subscript, and taxon name normalization.

use super::strip_qid_digits;

/// Returns `true` if `text` (after trimming) has the shape `Q<digits>` or `q<digits>`.
#[must_use]
pub fn looks_like_reference_qid(text: &str) -> bool {
    text.trim()
        .strip_prefix(['Q', 'q'])
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Removes one leading `doi.org` URL or `doi:` prefix case-insensitively and trims whitespace.
#[must_use]
pub fn strip_doi_prefix(text: &str) -> &str {
    const PREFIXES: [&str; 7] = [
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "http://dx.doi.org/",
        "dx.doi.org/",
        "doi.org/",
        "doi:",
    ];
    let trimmed = text.trim();
    for prefix in PREFIXES {
        if trimmed
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        {
            return trimmed.get(prefix.len()..).unwrap_or(trimmed).trim_start();
        }
    }
    trimmed
}

/// Returns `true` if `text` (with optional DOI resolver prefix) matches
/// `10.<3+ digits>[.<digits>]*/<non-ws>`.
#[must_use]
pub fn looks_like_doi(text: &str) -> bool {
    let body = strip_doi_prefix(text.trim());
    let Some((prefix, suffix)) = body.split_once('/') else {
        return false;
    };
    let Some(registrant) = prefix.strip_prefix("10.") else {
        return false;
    };
    let mut segments = registrant.split('.');
    let valid_registrant = segments
        .next()
        .is_some_and(|first| first.len() >= 3 && first.bytes().all(|b| b.is_ascii_digit()))
        && segments.all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    valid_registrant && !suffix.trim().is_empty() && !suffix.contains(char::is_whitespace)
}

/// Normalizes a Wikidata entity URI, typed integer literal, or bare QID into `"Q<digits>"` or `""`.
#[must_use]
pub fn normalize_qid(value: &str) -> String {
    strip_qid_digits(value).map_or_else(String::new, |digits| format!("Q{digits}"))
}

/// Strips any DOI prefix and uppercases the remainder, returning `None` when empty.
#[must_use]
pub fn normalize_doi(value: &str) -> Option<String> {
    let canonical = strip_doi_prefix(value.trim()).trim();
    (!canonical.is_empty()).then(|| canonical.to_ascii_uppercase())
}

/// Returns the `https://doi.org/` URL for a DOI (stripping any resolver prefix
/// or whitespace), or `None` when nothing remains after stripping.
///
/// Control characters, spaces, `#`, `?`, brackets, and characters disallowed in
/// IRIs by RFC 3987 (such as `<` and `>` in SICI DOIs) are percent-encoded as
/// uppercase `%XX` per RFC 3986 §3.3–§3.5 and the DOI Handbook, while leaving
/// `%` intact so already-encoded `https://doi.org/` inputs stay idempotent.
#[must_use]
pub fn doi_url(doi: &str) -> Option<String> {
    const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";
    let bare = strip_doi_prefix(doi.trim());
    if bare.is_empty() {
        return None;
    }
    let mut out = String::with_capacity("https://doi.org/".len() + bare.len());
    out.push_str("https://doi.org/");
    for ch in bare.chars() {
        if ch <= '\u{20}'
            || matches!(
                ch,
                '#' | '?' | '<' | '>' | '"' | '{' | '}' | '|' | '^' | '`' | '\\' | '[' | ']'
            )
        {
            if let Ok(byte) = u8::try_from(u32::from(ch))
                && let (Some(&hi), Some(&lo)) = (
                    HEX_UPPER.get(usize::from(byte >> 4)),
                    HEX_UPPER.get(usize::from(byte & 0x0f)),
                )
            {
                out.push('%');
                out.push(char::from(hi));
                out.push(char::from(lo));
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

/// Replaces Unicode subscript digits `₀`..=`₉` with ASCII `0`..=`9`.
#[must_use]
pub fn normalize_formula_subscripts(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '₀'..='₉' => {
                char::from_u32(u32::from('0') + (u32::from(ch) - u32::from('₀'))).unwrap_or(ch)
            }
            other => other,
        })
        .collect()
}

/// Returns `Some` trimmed slice when `s` contains non-whitespace characters.
#[must_use]
pub fn non_empty(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Returns `true` for an untrimmed bare QID (`Q<digits>` or `q<digits>`) with no surrounding
/// whitespace.
#[must_use]
pub fn is_qid(value: &str) -> bool {
    !value.is_empty() && value.trim().len() == value.len() && looks_like_reference_qid(value)
}

/// Returns the uppercased `"Q<digits>"` form of a trimmed valid QID, or `None` otherwise.
#[must_use]
pub fn sanitize_qid(value: &str) -> Option<String> {
    let trimmed = value.trim();
    looks_like_reference_qid(trimmed).then(|| trimmed.to_ascii_uppercase())
}

/// Numeric value of a Wikidata QID (`Q20` -> `20`), or `u64::MAX` for anything
/// non-numeric so valid QIDs always sort before malformed placeholders.
#[must_use]
pub fn qid_number(qid: &str) -> u64 {
    qid.strip_prefix('Q')
        .and_then(|n| n.parse().ok())
        .unwrap_or(u64::MAX)
}

/// Splits a taxon name on whitespace and underscores, title-casing only the first token (genus).
#[must_use]
pub fn standardize_taxon_name(input: &str) -> String {
    let mut parts = input
        .split(|ch: char| ch.is_whitespace() || ch == '_')
        .filter(|part| !part.is_empty());
    let Some(genus) = parts.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(input.len());
    let mut chars = genus.chars();
    if let Some(first) = chars.next() {
        out.extend(first.to_uppercase());
        for ch in chars {
            out.extend(ch.to_lowercase());
        }
    }
    for epithet in parts {
        out.push(' ');
        out.push_str(epithet);
    }
    out
}

/// Escapes `\`, `"`, `\n`, `\r`, and `\t` for double-quoted SPARQL and YAML string literals.
#[must_use]
pub fn escape_double_quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}
