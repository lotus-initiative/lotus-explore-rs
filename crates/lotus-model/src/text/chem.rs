// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Chemical structure classification, `InChIKey` detection, and heuristics.

use std::borrow::Cow;

use super::normalize::looks_like_reference_qid;

fn contains_ascii_ci(haystack: &str, needle: &[u8]) -> bool {
    !needle.is_empty()
        && needle.is_ascii()
        && haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
}

/// Chemical structure wire format classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructureKind {
    /// Blank input.
    Empty,
    /// `SMILES` string (or fallback non-molfile text).
    Smiles,
    /// MDL V2000 molfile.
    MolfileV2000,
    /// MDL V3000 molfile.
    MolfileV3000,
}

impl StructureKind {
    /// True for V2000 or V3000 molfile variants.
    #[must_use]
    pub const fn is_molfile(self) -> bool {
        matches!(self, Self::MolfileV2000 | Self::MolfileV3000)
    }
}

/// Classifies structure input into empty, V2000/V3000 molfile, or `SMILES`.
#[must_use]
pub fn classify_structure(text: &str) -> StructureKind {
    if text.trim().is_empty() {
        return StructureKind::Empty;
    }
    if !contains_ascii_ci(text, b"M  END") {
        return StructureKind::Smiles;
    }
    if contains_ascii_ci(text, b"V3000") || contains_ascii_ci(text, b"BEGIN CTAB") {
        StructureKind::MolfileV3000
    } else if contains_ascii_ci(text, b"V2000") {
        StructureKind::MolfileV2000
    } else {
        StructureKind::Smiles
    }
}

/// Checks whether `text` (after trimming) matches the 14-10-1 uppercase ASCII `InChIKey` format.
#[must_use]
pub fn looks_like_inchikey(text: &str) -> bool {
    let trimmed = text.trim();
    let Some((first, tail)) = trimmed.split_once('-') else {
        return false;
    };
    let Some((second, third)) = tail.split_once('-') else {
        return false;
    };
    first.len() == 14
        && second.len() == 10
        && third.len() == 1
        && [first, second, third]
            .into_iter()
            .all(|block| block.bytes().all(|b| b.is_ascii_uppercase()))
}

/// Example DOI values offered by the reference search UI.
pub const REFERENCE_INPUT_EXAMPLES: [&str; 1] = ["10.1021/acs.jnatprod.1c00812"];

/// Example compound inputs (name, `InChIKey`, `SMILES`, non-English name) offered by the
/// structure UI.
pub const STRUCTURE_INPUT_EXAMPLES: [&str; 4] = [
    "carnosol",
    "XUSYGBPHQBWGAD-PJSUUKDQSA-N",
    "CC(C)C1=C(C(=C2C(=C1)[C@@H]3C[C@@H]4[C@@]2(CCCC4(C)C)C(=O)O3)O)O",
    "amarogentina",
];

/// Returns `true` if `text` (after trimming) looks like a compound Wikidata QID.
#[must_use]
pub fn looks_like_a_compound_qid(text: &str) -> bool {
    looks_like_reference_qid(text)
}

/// Heuristic distinguishing compound prose names from `SMILES`, QIDs, and `InChIKey`s.
#[must_use]
pub fn could_be_a_compound_name(text: &str) -> bool {
    let trimmed = text.trim();
    if matches!(trimmed, "Cl" | "Br") {
        return false;
    }

    let mut char_count = 0usize;
    let mut all_lower_c = true;
    let mut has_lower = false;
    let mut has_non_smiles_lower = false;
    let mut has_inner_upper = false;
    let mut has_paren = false;
    let mut has_digit = false;
    let mut has_sep = false;

    for (idx, ch) in trimmed.chars().enumerate() {
        let allowed = ch.is_alphabetic()
            || ch.is_ascii_digit()
            || matches!(
                ch,
                ' ' | '-' | ',' | '(' | ')' | '+' | '±' | '−' | '′' | '\''
            );
        if !allowed {
            return false;
        }
        char_count += 1;
        all_lower_c &= ch == 'c';
        if ch.is_lowercase() {
            has_lower = true;
            if !matches!(ch, 'b' | 'c' | 'n' | 'o' | 'p' | 's' | 'l' | 'r') {
                has_non_smiles_lower = true;
            }
        }
        if idx > 0 && ch.is_uppercase() {
            has_inner_upper = true;
        }
        if matches!(ch, '(' | ')') {
            has_paren = true;
        }
        if ch.is_ascii_digit() {
            has_digit = true;
        }
        if matches!(ch, ' ' | '-' | ',' | '−' | '′' | '\'') {
            has_sep = true;
        }
    }

    if char_count < 2 || all_lower_c || !has_lower {
        return false;
    }
    if !has_non_smiles_lower && (has_inner_upper || has_paren) {
        return false;
    }
    if has_digit {
        return has_non_smiles_lower && has_sep;
    }
    true
}

/// Checks whether `text` (after trimming) is the first block of an `InChIKey` alone.
///
/// That is 14 uppercase ASCII letters, the hash of the 2D skeleton that every
/// stereoisomer, isotopologue and protonation state of a molecule shares.
#[must_use]
pub fn looks_like_inchikey_skeleton(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.len() == 14 && trimmed.bytes().all(|b| b.is_ascii_uppercase())
}

/// Returns `true` when structure-field input names a Wikidata compound (QID, `InChIKey`, the
/// first block of one, or a name).
#[must_use]
pub fn names_a_compound(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && (looks_like_a_compound_qid(trimmed)
            || looks_like_inchikey(trimmed)
            || looks_like_inchikey_skeleton(trimmed)
            || could_be_a_compound_name(trimmed))
}

/// Normalizes line endings to `\n`, trimming surrounding whitespace unless the input is a molfile.
#[must_use]
pub fn normalize_structure(value: &str) -> String {
    let unified: Cow<'_, str> = if value.contains('\r') {
        Cow::Owned(value.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(value)
    };
    if classify_structure(&unified).is_molfile() {
        unified.into_owned()
    } else {
        unified.trim().to_owned()
    }
}
