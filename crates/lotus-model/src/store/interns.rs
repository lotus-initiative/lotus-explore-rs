// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! First-seen numeric Wikidata QID interning table and formatters.

use rustc_hash::FxHashMap;

use super::bits::Bitmask;
use super::query::contains_folded;
use super::{NO_VALUE, QID_BUF_LEN};

/// First-seen interning table for numeric Wikidata QIDs.
#[derive(Debug, Default, Clone)]
pub struct QidDictionary {
    by_number: FxHashMap<u32, u32>,
    values: Vec<u32>,
}

impl QidDictionary {
    /// Creates an empty QID dictionary.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Interns `numeric` and returns its dictionary ID, or `NO_VALUE` if invalid or full.
    pub fn intern(&mut self, numeric: u32) -> u32 {
        if numeric == NO_VALUE {
            return NO_VALUE;
        }
        if let Some(&existing) = self.by_number.get(&numeric) {
            return existing;
        }
        let Ok(id) = u32::try_from(self.values.len()) else {
            return NO_VALUE;
        };
        if id == NO_VALUE {
            return NO_VALUE;
        }
        self.by_number.insert(numeric, id);
        self.values.push(numeric);
        id
    }

    /// Returns the numeric QID for dictionary `id`, or `None` for `NO_VALUE` / out-of-range.
    #[must_use]
    pub fn get(&self, id: u32) -> Option<u32> {
        if id == NO_VALUE {
            return None;
        }
        self.values.get(id as usize).copied()
    }

    /// Looks up the dictionary ID for `numeric` without inserting it.
    #[must_use]
    pub fn lookup(&self, numeric: u32) -> Option<u32> {
        self.by_number.get(&numeric).copied()
    }

    /// Number of interned QIDs.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.values.len()
    }

    /// True if no QIDs are interned.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Iterates over all interned numeric QIDs in first-seen order.
    pub fn numeric_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.values.iter().copied()
    }

    /// Builds a bitmask of dictionary IDs referenced by `ids`, ignoring `NO_VALUE`.
    #[must_use]
    pub fn used<'a>(&self, ids: impl Iterator<Item = &'a u32>) -> Bitmask {
        let mut mask = Bitmask::with_len(self.values.len());
        for &id in ids {
            mask.insert(id);
        }
        mask
    }
}

/// Formats `numeric` as `"Q<digits>"` into `out`, returning the byte length written.
#[must_use]
pub fn write_qid(numeric: u32, out: &mut [u8; 16]) -> usize {
    let Some((head, tail)) = out.split_first_mut() else {
        return 0;
    };
    *head = b'Q';
    let mut rev = [0u8; 10];
    let mut count = 0usize;
    let mut value = numeric;
    for slot in &mut rev {
        *slot = b'0' + u8::try_from(value % 10).unwrap_or(0);
        value /= 10;
        count += 1;
        if value == 0 {
            break;
        }
    }
    if value != 0 || count > tail.len() {
        return 0;
    }
    for (dst, &digit) in tail.iter_mut().zip(rev.iter().take(count).rev()) {
        *dst = digit;
    }
    count + 1
}

/// Formats `numeric` as an owned `"Q<digits>"` string.
#[must_use]
pub fn qid_text(numeric: u32) -> String {
    let mut buf = [0u8; QID_BUF_LEN];
    let written = write_qid(numeric, &mut buf);
    String::from_utf8_lossy(buf.get(..written).unwrap_or_default()).into_owned()
}

pub(super) fn qid_matches_folded(
    numeric: u32,
    needle: &[char],
    buf: &mut [u8; QID_BUF_LEN],
) -> bool {
    let written = write_qid(numeric, buf);
    std::str::from_utf8(buf.get(..written).unwrap_or_default())
        .is_ok_and(|text| contains_folded(text, needle))
}

pub(super) fn parse_numeric_qid(digits: &str) -> Option<u32> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok().filter(|&v| v != NO_VALUE)
}

fn parse_qid_number(raw: &str) -> Option<u32> {
    crate::text::strip_qid_digits(raw).and_then(parse_numeric_qid)
}

pub(super) fn intern_raw_qid(dict: &mut QidDictionary, raw: &str) -> Option<u32> {
    let numeric = parse_qid_number(raw)?;
    let id = dict.intern(numeric);
    dict.get(id).map(|_| id)
}

pub(super) fn lookup_raw_slot(dict: &QidDictionary, raw: &str) -> Option<usize> {
    parse_qid_number(raw)
        .and_then(|numeric| dict.lookup(numeric))
        .map(|id| id as usize)
}
