// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Client-side bitmask filter compilation and case-folded matching.

use super::bits::{Bitmask, build_bitmask};
use super::columns::SparseStrings;
use super::interns::qid_matches_folded;
use super::table::ColumnarResultSet;
use super::{NO_VALUE, QID_BUF_LEN, slot_to_id};

fn sparse_contains(col: &SparseStrings, slot: usize, needle: &[char]) -> bool {
    col.get(slot)
        .is_some_and(|text| contains_folded(text, needle))
}

impl ColumnarResultSet {
    /// Compounds whose formula answers `input`: by element counts when the
    /// input is a formula (`C6H` never matches `C16H…`), else by case-folded
    /// substring, so free text such as `h12o6` still narrows the table.
    fn formula_mask(&self, input: &str) -> Bitmask {
        if let Some(query) = crate::FormulaQuery::parse(input) {
            return build_bitmask(self.compounds.len(), |slot, _| {
                self.compound_formulas
                    .get(slot)
                    .and_then(crate::parse_formula)
                    .is_some_and(|formula| query.matches(&formula))
            });
        }
        let normalized = crate::normalize_formula_subscripts(input);
        let needle = folded(&normalized);
        build_bitmask(self.compounds.len(), |slot, _| {
            sparse_contains(&self.compound_formulas, slot, &needle)
        })
    }

    /// Compiles `spec` into per-dictionary bitmasks over this set.
    #[must_use]
    pub fn plan_filter(&self, spec: &FilterSpec) -> FilterPlan {
        let mut plan = FilterPlan::default();

        if !spec.compound.trim().is_empty() {
            let needle = folded(&spec.compound);
            let mut buf = [0u8; QID_BUF_LEN];
            plan.compound = Some(build_bitmask(self.compounds.len(), |slot, id| {
                sparse_contains(&self.compound_names, slot, &needle)
                    || sparse_contains(&self.compound_inchikeys, slot, &needle)
                    || self
                        .compounds
                        .get(id)
                        .is_some_and(|num| qid_matches_folded(num, &needle, &mut buf))
            }));
        }

        if !spec.formula.trim().is_empty() {
            plan.formula = Some(self.formula_mask(&spec.formula));
        }

        if let Some(range) = spec.mass {
            plan.mass = Some(build_bitmask(self.compounds.len(), |_, id| {
                range.accepts(self.compound_mass(id))
            }));
        }

        if !spec.taxon.trim().is_empty() {
            let needle = folded(&spec.taxon);
            let mut buf = [0u8; QID_BUF_LEN];
            plan.taxon = Some(build_bitmask(self.taxa.len(), |slot, id| {
                self.taxa
                    .get(id)
                    .is_some_and(|num| qid_matches_folded(num, &needle, &mut buf))
                    || sparse_contains(&self.taxon_names, slot, &needle)
            }));
        }

        if !spec.reference.trim().is_empty() {
            let needle = folded(&spec.reference);
            let mut buf = [0u8; QID_BUF_LEN];
            plan.reference = Some(build_bitmask(self.references.len(), |slot, id| {
                self.references
                    .get(id)
                    .is_some_and(|num| qid_matches_folded(num, &needle, &mut buf))
                    || sparse_contains(&self.reference_titles, slot, &needle)
                    || sparse_contains(&self.reference_dois, slot, &needle)
            }));
        }

        if let Some(range) = spec.year {
            plan.year = Some(build_bitmask(self.references.len(), |_, id| {
                range.accepts(self.reference_year(id).map(f64::from))
            }));
        }

        plan
    }
}

/// Trims and Unicode-lowercases `text` into characters for reuse with `contains_folded`.
#[must_use]
pub fn folded(text: &str) -> Vec<char> {
    text.trim().chars().flat_map(char::to_lowercase).collect()
}

/// Case-insensitive substring check against an already-`folded` `needle` without heap allocation.
#[must_use]
pub fn contains_folded(haystack: &str, needle: &[char]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() {
        if !needle.iter().all(char::is_ascii) {
            return false;
        }
        return haystack.as_bytes().windows(needle.len()).any(|win| {
            win.iter()
                .zip(needle)
                .all(|(&byte, &expected)| char::from(byte.to_ascii_lowercase()) == expected)
        });
    }
    haystack.char_indices().any(|(offset, _)| {
        haystack.get(offset..).is_some_and(|slice| {
            let mut chars = slice.chars().flat_map(char::to_lowercase);
            needle
                .iter()
                .all(|&expected| chars.next() == Some(expected))
        })
    })
}

/// Inclusive numeric range with optional lower and upper bounds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Range {
    /// Inclusive lower bound.
    pub min: Option<f64>,
    /// Inclusive upper bound.
    pub max: Option<f64>,
}

impl Range {
    /// True if `value` is `Some` finite number satisfying both bounds; `None` and non-finite
    /// never match.
    #[must_use]
    pub fn accepts(self, value: Option<f64>) -> bool {
        let Some(val) = value.filter(|v| v.is_finite()) else {
            return false;
        };
        self.min.is_none_or(|lo| lo.is_finite() && val >= lo)
            && self.max.is_none_or(|hi| hi.is_finite() && val <= hi)
    }
}

/// Client-side table filter criteria across result columns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FilterSpec {
    /// Substring matched against compound name, `InChIKey`, or QID.
    pub compound: String,
    /// Substring matched against compound formula.
    pub formula: String,
    /// Substring matched against taxon QID or scientific name.
    pub taxon: String,
    /// Substring matched against reference QID, title, or DOI.
    pub reference: String,
    /// Optional molecular mass range.
    pub mass: Option<Range>,
    /// Optional publication year range.
    pub year: Option<Range>,
}

impl FilterSpec {
    /// True if any text or numeric filter field is set.
    #[must_use]
    pub fn is_active(&self) -> bool {
        !self.compound.trim().is_empty()
            || !self.formula.trim().is_empty()
            || !self.taxon.trim().is_empty()
            || !self.reference.trim().is_empty()
            || self.mass.is_some()
            || self.year.is_some()
    }
}

/// Precompiled per-dictionary bitmasks produced by `ColumnarResultSet::plan_filter`.
#[derive(Debug, Clone, Default)]
pub struct FilterPlan {
    compound: Option<Bitmask>,
    formula: Option<Bitmask>,
    mass: Option<Bitmask>,
    taxon: Option<Bitmask>,
    reference: Option<Bitmask>,
    year: Option<Bitmask>,
}

impl FilterPlan {
    /// True if at least one column bitmask is active.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.compound.is_some()
            || self.formula.is_some()
            || self.mass.is_some()
            || self.taxon.is_some()
            || self.reference.is_some()
            || self.year.is_some()
    }

    /// True if `row` in `set` matches all active bitmasks.
    #[must_use]
    pub fn accepts(&self, set: &ColumnarResultSet, row: usize) -> bool {
        let Some(&compound_id) = set.compound_ids.get(row) else {
            return false;
        };
        let taxon_id = set.taxon_ids.get(row).copied().unwrap_or(NO_VALUE);
        let reference_id = set.reference_ids.get(row).copied().unwrap_or(NO_VALUE);

        mask_passes(self.compound.as_ref(), compound_id)
            && mask_passes(self.formula.as_ref(), compound_id)
            && mask_passes(self.mass.as_ref(), compound_id)
            && mask_passes(self.taxon.as_ref(), taxon_id)
            && mask_passes(self.reference.as_ref(), reference_id)
            && mask_passes(self.year.as_ref(), reference_id)
    }

    /// Row indices passing this plan in ascending row order.
    #[must_use]
    pub fn surviving_rows(&self, set: &ColumnarResultSet) -> Vec<u32> {
        (0..set.row_count())
            .filter(|&row| self.accepts(set, row))
            .map(slot_to_id)
            .collect()
    }

    /// Count of rows passing this plan.
    #[must_use]
    pub fn surviving_count(&self, set: &ColumnarResultSet) -> usize {
        (0..set.row_count())
            .filter(|&row| self.accepts(set, row))
            .count()
    }
}

fn mask_passes(mask: Option<&Bitmask>, id: u32) -> bool {
    mask.is_none_or(|bits| bits.contains(id))
}
