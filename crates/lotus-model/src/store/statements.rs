// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Compact UUID and fallback encoding for Wikidata statement identifiers.

use std::fmt::Write as _;

use crate::WIKIDATA_STATEMENT_BASE;

use super::columns::SparseStrings;
use super::interns::parse_numeric_qid;

const WIKIDATA_STATEMENT_BASE_HTTPS: &str = "https://www.wikidata.org/entity/statement/";

/// Compact representation of a Wikidata occurrence statement ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatementId {
    /// No statement recorded.
    #[default]
    Absent,
    /// `<compound QID>-<UUID>` with uppercase (or digit-only) hex UUID bytes.
    Uuid([u8; 16]),
    /// `<compound QID>-<UUID>` with lowercase hex UUID bytes.
    UuidLower([u8; 16]),
    /// Non-standard or mismatched-prefix statement stored in fallback strings by value ID.
    Other(u32),
}

impl StatementId {
    /// Reconstructs the displayable statement identifier text.
    #[must_use]
    pub fn text(&self, compound_qid: &str, fallbacks: &SparseStrings) -> Option<String> {
        match *self {
            Self::Absent => None,
            Self::Uuid(bytes) => Some(format!("{compound_qid}-{}", format_uuid(&bytes, true))),
            Self::UuidLower(bytes) => {
                Some(format!("{compound_qid}-{}", format_uuid(&bytes, false)))
            }
            Self::Other(id) => fallbacks.value(id as usize).map(str::to_owned),
        }
    }
}

fn strip_statement_prefix(cell: &str) -> &str {
    let trimmed = cell.trim();
    trimmed
        .strip_prefix(WIKIDATA_STATEMENT_BASE)
        .or_else(|| trimmed.strip_prefix(WIKIDATA_STATEMENT_BASE_HTTPS))
        .unwrap_or(trimmed)
}

fn parse_uuid(text: &str) -> Option<[u8; 16]> {
    let raw = text.as_bytes();
    if raw.len() != 36 {
        return None;
    }
    for pos in [8_usize, 13, 18, 23] {
        if raw.get(pos) != Some(&b'-') {
            return None;
        }
    }
    let mut digits = raw
        .iter()
        .enumerate()
        .filter_map(|(idx, &byte)| (!matches!(idx, 8 | 13 | 18 | 23)).then_some(byte));
    let mut bytes = [0u8; 16];
    for slot in &mut bytes {
        let hi = char::from(digits.next()?).to_digit(16)?;
        let lo = char::from(digits.next()?).to_digit(16)?;
        *slot = u8::try_from((hi << 4) | lo).ok()?;
    }
    Some(bytes)
}

fn format_uuid(bytes: &[u8; 16], uppercase: bool) -> String {
    let mut out = String::with_capacity(36);
    for (idx, &byte) in bytes.iter().enumerate() {
        if matches!(idx, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        if uppercase {
            let _ = write!(out, "{byte:02X}");
        } else {
            let _ = write!(out, "{byte:02x}");
        }
    }
    out
}

pub(super) fn parse_statement_cell(
    raw: &str,
    compound_numeric: u32,
    fallbacks: &mut SparseStrings,
) -> StatementId {
    let stripped = strip_statement_prefix(raw);
    let bare = stripped.trim();
    if bare.is_empty() {
        return StatementId::Absent;
    }
    if let Some((prefix, uuid)) = bare.split_once('-')
        && prefix.strip_prefix('Q').and_then(parse_numeric_qid) == Some(compound_numeric)
        && let Some(bytes) = parse_uuid(uuid)
    {
        let has_upper = uuid.bytes().any(|b| b.is_ascii_uppercase());
        let has_lower = uuid.bytes().any(|b| b.is_ascii_lowercase());
        return match (has_upper, has_lower) {
            (_, false) => StatementId::Uuid(bytes),
            (false, true) => StatementId::UuidLower(bytes),
            (true, true) => StatementId::Other(fallbacks.intern_text(stripped)),
        };
    }
    StatementId::Other(fallbacks.intern_text(stripped))
}
