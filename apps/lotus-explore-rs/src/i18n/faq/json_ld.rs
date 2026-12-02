// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `FAQPage` JSON-LD serialization with HTML-script and control-character escaping.

use super::entries::ENTRIES;
use crate::i18n::Locale;
use std::fmt::Write as _;

/// Serialize the `FAQPage` structured data for `locale` as compact JSON-LD.
#[must_use]
pub fn faq_json_ld(locale: Locale) -> String {
    let mut json =
        String::from("{\"@context\":\"https://schema.org\",\"@type\":\"FAQPage\",\"mainEntity\":[");
    for (index, entry) in ENTRIES.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        let _ = write!(
            json,
            "{{\"@type\":\"Question\",\"@id\":\"#{}\",\"name\":{},\"acceptedAnswer\":{{\"@type\":\"Answer\",\"text\":{}}}}}",
            entry.id,
            json_string(entry.question(locale)),
            json_string(entry.answer(locale))
        );
    }
    json.push_str("]}");
    json
}

/// Format a JSON string literal escaped for inline `<script type="application/ld+json">` tags.
pub fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            ch if (ch as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}
