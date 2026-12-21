// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! `FAQPage` JSON-LD serialization.

use super::entries::ENTRIES;
use crate::i18n::Locale;
use serde_json::{Value, json};

/// Serialize the `FAQPage` structured data for `locale` as compact JSON-LD.
#[must_use]
pub fn faq_json_ld(locale: Locale) -> String {
    let main_entity: Vec<Value> = ENTRIES
        .iter()
        .map(|entry| {
            json!({
                "@type": "Question",
                "@id": format!("#{}", entry.id),
                "name": entry.question(locale),
                "acceptedAnswer": {
                    "@type": "Answer",
                    "text": entry.answer(locale),
                }
            })
        })
        .collect();
    let doc = json!({
        "@context": "https://schema.org",
        "@type": "FAQPage",
        "mainEntity": main_entity,
    });
    serde_json::to_string(&doc).unwrap_or_default()
}
