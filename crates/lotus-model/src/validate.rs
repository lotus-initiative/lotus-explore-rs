// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Filter validation.
//!
//! Validation lives here rather than in the UI or the CLI so that a bad filter
//! is rejected the same way on every surface, and so the rules are testable
//! without a browser or a process.

use super::criteria::SearchCriteria;
use super::{
    FORMULA_MAX_LEN, MASS_MAX, REFERENCE_MAX_LEN, STRUCTURE_MAX_LEN, TAXON_MAX_LEN, YEAR_MIN,
};
use thiserror::Error;

/// A filter that cannot be turned into a query.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ValidationError {
    /// Taxon query exceeds the configured byte limit.
    #[error("taxon is longer than {limit} bytes")]
    TaxonTooLong {
        /// Maximum permitted byte length.
        limit: usize,
    },

    /// Structure input exceeds the configured byte limit.
    #[error("structure is longer than {limit} bytes")]
    StructureTooLong {
        /// Maximum permitted byte length.
        limit: usize,
    },

    /// A single lowercase character cannot represent a valid SMILES molecule.
    #[error("a one-character lowercase structure is not a molecule")]
    StructureNotAMolecule,

    /// Mass bound falls outside `[0, max]` or is non-finite.
    #[error("mass is outside 0..={max}")]
    MassOutOfRange {
        /// Upper mass bound in daltons.
        max: f64,
    },

    /// Minimum mass exceeds maximum mass.
    #[error("mass minimum is above the maximum")]
    MassRangeInverted,

    /// Year bound falls outside `[min, max]`.
    #[error("year is outside {min}..={max}")]
    YearOutOfRange {
        /// Earliest accepted publication year.
        min: u16,
        /// Latest accepted publication year.
        max: u16,
    },

    /// Minimum year exceeds maximum year.
    #[error("year minimum is above the maximum")]
    YearRangeInverted,

    /// Element atom count exceeds the element's upper limit.
    #[error("{element} count is above {max}, the widest a molecule can plausibly be")]
    ElementCountTooHigh {
        /// Element symbol.
        element: &'static str,
        /// Maximum permitted atom count.
        max: u16,
    },

    /// Element minimum count exceeds its maximum count.
    #[error("{element} minimum count is above the maximum")]
    ElementRangeInverted {
        /// Element symbol.
        element: &'static str,
    },

    /// Tanimoto similarity threshold is non-finite or outside `(0, 1]`.
    #[error("similarity search needs a finite threshold in (0, 1]")]
    SimilarityThresholdInvalid,

    /// Reference filter is neither a Wikidata QID nor a DOI.
    #[error(
        "reference must be a Wikidata QID such as Q112143478 or a DOI such as \
         10.1000/xyz"
    )]
    ReferenceNotAIdentifier,

    /// Molecular formula filter exceeds the configured byte limit.
    #[error("formula is longer than {limit} bytes")]
    FormulaTooLong {
        /// Maximum permitted byte length.
        limit: usize,
    },

    /// Reference filter exceeds the configured byte limit.
    #[error("reference is longer than {limit} bytes")]
    ReferenceTooLong {
        /// Maximum permitted byte length.
        limit: usize,
    },
}

/// Whether a criteria can be turned into a query, given the year it is bounded
/// against.
///
/// `year_max` is passed rather than read from a clock, so that the same criteria
/// validates identically on every surface and in every test.
///
/// # Errors
/// Returns the first [`ValidationError`] the criteria trips, in a fixed order, so
/// that a user is shown one fault at a time rather than a list.
pub fn validate_criteria(criteria: &SearchCriteria, year_max: u16) -> Result<(), ValidationError> {
    if criteria.taxon.trim().len() > TAXON_MAX_LEN {
        return Err(ValidationError::TaxonTooLong {
            limit: TAXON_MAX_LEN,
        });
    }

    validate_structure(&criteria.structure)?;

    if criteria.formula_exact.trim().len() > FORMULA_MAX_LEN {
        return Err(ValidationError::FormulaTooLong {
            limit: FORMULA_MAX_LEN,
        });
    }

    // A QID or a DOI: the two shapes every surface accepts. The field reaches the
    // query builder verbatim, and the builder splices it into a `wd:` IRI, so
    // this is the surface where "a reference that is neither" stops being a
    // convenience problem and becomes a query the endpoint did not get asked
    // for. Anything else is refused here, and a DOI is resolved to a QID before
    // the query is built on the two paths that do that -- `lotus_search::search`
    // and the browser's pipeline.
    //
    // The `--explain` path resolves nothing by design, so a DOI printed into
    // that query becomes an IRI no endpoint can answer. That path guards itself
    // and refuses, the same way it refuses an unresolvable taxon name.
    let reference = criteria.reference.trim();
    if reference.len() > REFERENCE_MAX_LEN {
        return Err(ValidationError::ReferenceTooLong {
            limit: REFERENCE_MAX_LEN,
        });
    }
    if !reference.is_empty()
        && !super::looks_like_reference_qid(reference)
        && !super::looks_like_doi(reference)
    {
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

    for year in [criteria.year_min, criteria.year_max] {
        if !(YEAR_MIN..=year_max).contains(&year) {
            return Err(ValidationError::YearOutOfRange {
                min: YEAR_MIN,
                max: year_max,
            });
        }
    }
    if criteria.year_min > criteria.year_max {
        return Err(ValidationError::YearRangeInverted);
    }

    // Each element's ceiling is its own default maximum, not one global number:
    // hydrogen's default is 1024 and carbon's is 512, so a shared limit of 1000
    // would reject the hydrogen default outright. A bound above the default is
    // a filter that can only widen the result set, so it is rejected.
    for (symbol, min, max, default_max) in criteria.element_ranges() {
        for count in [min, max] {
            if count > default_max {
                return Err(ValidationError::ElementCountTooHigh {
                    element: symbol,
                    max: default_max,
                });
            }
        }
        if min > max {
            return Err(ValidationError::ElementRangeInverted { element: symbol });
        }
    }

    if criteria.structure_search == super::SmilesSearchType::Similarity
        && !super::is_valid_structure_threshold(criteria.structure_threshold)
    {
        return Err(ValidationError::SimilarityThresholdInvalid);
    }

    Ok(())
}

fn validate_structure(structure: &str) -> Result<(), ValidationError> {
    let trimmed = structure.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.len() > STRUCTURE_MAX_LEN {
        return Err(ValidationError::StructureTooLong {
            limit: STRUCTURE_MAX_LEN,
        });
    }
    // A single lowercase letter is a typo — a dropped `1` in `C1CC1`, a stray `c`
    // — and the endpoint would answer with an unhelpful parse error.
    if trimmed.len() == 1 && trimmed.starts_with(|c: char| c.is_ascii_lowercase()) {
        return Err(ValidationError::StructureNotAMolecule);
    }
    Ok(())
}

#[cfg(test)]
#[path = "validate/tests.rs"]
mod tests;
