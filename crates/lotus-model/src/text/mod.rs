// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Identifier normalization, structure heuristics, and text codecs.

mod chem;
mod codec;
mod formula;
mod monoisotopic;
mod normalize;

use crate::{WIKIDATA_ENTITY_BASE, WIKIDATA_ENTITY_BASE_HTTPS};

pub use chem::{
    REFERENCE_INPUT_EXAMPLES, STRUCTURE_INPUT_EXAMPLES, StructureKind, classify_structure,
    could_be_a_compound_name, looks_like_inchikey, looks_like_inchikey_skeleton, names_a_compound,
    normalize_structure, smiles_charge,
};
pub use codec::{encode_hex_lower, percent_decode, percent_encode, push_hex_lower};
pub use formula::{Formula, FormulaQuery, parse_formula};
pub use normalize::{
    doi_url, escape_double_quoted, is_qid, looks_like_doi, looks_like_reference_qid, non_empty,
    normalize_doi, normalize_formula_subscripts, normalize_qid, qid_number, sanitize_qid,
    standardize_taxon_name, strip_doi_prefix,
};

const fn hex_char(nibble: u8, uppercase: bool) -> char {
    let low = nibble & 0x0f;
    let byte = if low < 10 {
        b'0' + low
    } else if uppercase {
        b'A' + (low - 10)
    } else {
        b'a' + (low - 10)
    };
    byte as char
}

const fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "private module cannot use pub under unreachable_pub"
)]
pub(crate) fn strip_qid_digits(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let base = trimmed
        .split_once("^^")
        .map_or(trimmed, |(lexical, _)| lexical)
        .trim_matches(|ch| matches!(ch, '"' | '<' | '>'));
    let entity_tail = base
        .strip_prefix(WIKIDATA_ENTITY_BASE)
        .or_else(|| base.strip_prefix(WIKIDATA_ENTITY_BASE_HTTPS));
    let digits = match entity_tail {
        Some(tail) => tail.strip_prefix(['Q', 'q'])?,
        None => base.strip_prefix(['Q', 'q']).unwrap_or(base),
    };
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}
