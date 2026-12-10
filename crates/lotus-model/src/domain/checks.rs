// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Criteria validation rules and validation error types.

use thiserror::Error;

use crate::{MASS_MAX, YEAR_MIN, looks_like_doi, looks_like_reference_qid};

use super::request::SearchCriteria;
use super::vocab::{SmilesSearchType, is_valid_structure_threshold};

const TAXON_MAX_LEN: usize = 500;
const STRUCTURE_MAX_LEN: usize = 10_000;
const FORMULA_MAX_LEN: usize = 200;
const REFERENCE_MAX_LEN: usize = 500;

/// Validation failure returned by `validate_criteria`.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ValidationError {
    /// Taxon string exceeds byte limit.
    #[error("taxon is longer than {limit} bytes")]
    TaxonTooLong {
        /// Byte limit.
        limit: usize,
    },
    /// Structure string exceeds byte limit.
    #[error("structure is longer than {limit} bytes")]
    StructureTooLong {
        /// Byte limit.
        limit: usize,
    },
    /// Single ASCII lowercase letter cannot denote a valid molecule.
    #[error("a one-character lowercase structure is not a molecule")]
    StructureNotAMolecule,
    /// Mass bound is non-finite or outside `0..=max`.
    #[error("mass is outside 0..={max}")]
    MassOutOfRange {
        /// Upper mass bound in daltons.
        max: f64,
    },
    /// `mass_min > mass_max`.
    #[error("mass minimum is above the maximum")]
    MassRangeInverted,
    /// Year bound is outside `min..=max`.
    #[error("year is outside {min}..={max}")]
    YearOutOfRange {
        /// Minimum allowed year.
        min: u16,
        /// Maximum allowed year.
        max: u16,
    },
    /// `year_min > year_max`.
    #[error("year minimum is above the maximum")]
    YearRangeInverted,
    /// Element bound exceeds its plausible upper cap.
    #[error("{element} count is above {max}, the widest a molecule can plausibly be")]
    ElementCountTooHigh {
        /// Element chemical symbol.
        element: &'static str,
        /// Element ceiling.
        max: u16,
    },
    /// Element minimum exceeds maximum.
    #[error("{element} minimum count is above the maximum")]
    ElementRangeInverted {
        /// Element chemical symbol.
        element: &'static str,
    },
    /// Similarity threshold is non-finite or outside `(0, 1]`.
    #[error("similarity search needs a finite threshold in (0, 1]")]
    SimilarityThresholdInvalid,
    /// Non-empty reference string is neither a QID nor a DOI.
    #[error("reference must be a Wikidata QID such as Q112143478 or a DOI such as 10.1000/xyz")]
    ReferenceNotAIdentifier,
    /// Formula string exceeds byte limit.
    #[error("formula is longer than {limit} bytes")]
    FormulaTooLong {
        /// Byte limit.
        limit: usize,
    },
    /// Reference string exceeds byte limit.
    #[error("reference is longer than {limit} bytes")]
    ReferenceTooLong {
        /// Byte limit.
        limit: usize,
    },
}

/// Validates `criteria` against `year_max` in fixed field order.
///
/// # Errors
/// Returns the first `ValidationError` encountered.
pub fn validate_criteria(criteria: &SearchCriteria, year_max: u16) -> Result<(), ValidationError> {
    if criteria.taxon.trim().len() > TAXON_MAX_LEN {
        return Err(ValidationError::TaxonTooLong {
            limit: TAXON_MAX_LEN,
        });
    }

    let structure = criteria.structure.trim();
    if structure.len() > STRUCTURE_MAX_LEN {
        return Err(ValidationError::StructureTooLong {
            limit: STRUCTURE_MAX_LEN,
        });
    }
    if structure.len() == 1 && structure.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err(ValidationError::StructureNotAMolecule);
    }

    if criteria.formula_exact.trim().len() > FORMULA_MAX_LEN {
        return Err(ValidationError::FormulaTooLong {
            limit: FORMULA_MAX_LEN,
        });
    }

    let reference = criteria.reference.trim();
    if reference.len() > REFERENCE_MAX_LEN {
        return Err(ValidationError::ReferenceTooLong {
            limit: REFERENCE_MAX_LEN,
        });
    }
    if !reference.is_empty() && !looks_like_reference_qid(reference) && !looks_like_doi(reference) {
        return Err(ValidationError::ReferenceNotAIdentifier);
    }

    if !(0.0..=MASS_MAX).contains(&criteria.mass_min)
        || !(0.0..=MASS_MAX).contains(&criteria.mass_max)
    {
        return Err(ValidationError::MassOutOfRange { max: MASS_MAX });
    }
    if criteria.mass_min > criteria.mass_max {
        return Err(ValidationError::MassRangeInverted);
    }

    if !(YEAR_MIN..=year_max).contains(&criteria.year_min)
        || !(YEAR_MIN..=year_max).contains(&criteria.year_max)
    {
        return Err(ValidationError::YearOutOfRange {
            min: YEAR_MIN,
            max: year_max,
        });
    }
    if criteria.year_min > criteria.year_max {
        return Err(ValidationError::YearRangeInverted);
    }

    for (element, min, max, cap) in criteria.element_ranges() {
        if min > cap || max > cap {
            return Err(ValidationError::ElementCountTooHigh { element, max: cap });
        }
        if min > max {
            return Err(ValidationError::ElementRangeInverted { element });
        }
    }

    if criteria.structure_search == SmilesSearchType::Similarity
        && !is_valid_structure_threshold(criteria.structure_threshold)
    {
        return Err(ValidationError::SimilarityThresholdInvalid);
    }

    Ok(())
}
