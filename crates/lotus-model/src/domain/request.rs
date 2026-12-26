// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Search filter criteria and taxon nomenclature toggles.

use crate::taxon_nomenclature::Relation;
use crate::{MASS_MAX, YEAR_MIN, element_max};

use super::vocab::{DEFAULT_STRUCTURE_THRESHOLD, ElementState, SmilesSearchType};

/// Independent toggles for the four nomenclatural relation pairs; all default to `true`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "models four independent nomenclatural toggle flags over a 16-state space"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaxonNomenclature {
    /// Follow `P1420` / `P12763` accepted-synonym links.
    pub accepted_synonyms: bool,
    /// Follow `P566` / `P12766` basionym links.
    pub basionyms: bool,
    /// Follow `P1403` / `P12765` original-combination / protonym links.
    pub protonyms: bool,
    /// Follow `P694` / `P12764` replacement-name links.
    pub replacements: bool,
}

impl TaxonNomenclature {
    /// All four nomenclatural relations enabled.
    pub const ALL_ON: Self = Self {
        accepted_synonyms: true,
        basionyms: true,
        protonyms: true,
        replacements: true,
    };

    /// All four nomenclatural relations disabled.
    pub const ALL_OFF: Self = Self {
        accepted_synonyms: false,
        basionyms: false,
        protonyms: false,
        replacements: false,
    };

    /// True if at least one relation toggle is enabled.
    #[must_use]
    pub const fn any(&self) -> bool {
        self.accepted_synonyms || self.basionyms || self.protonyms || self.replacements
    }

    /// Updates the toggle matching `relation.slot`; unknown slots are ignored.
    pub const fn set_for_relation(&mut self, relation: &Relation, on: bool) {
        match relation.slot {
            0 => self.accepted_synonyms = on,
            1 => self.basionyms = on,
            2 => self.protonyms = on,
            3 => self.replacements = on,
            _ => {}
        }
    }

    /// Reads the toggle matching `relation.slot`, returning `false` for unknown slots.
    #[must_use]
    pub const fn for_relation(&self, relation: &Relation) -> bool {
        match relation.slot {
            0 => self.accepted_synonyms,
            1 => self.basionyms,
            2 => self.protonyms,
            3 => self.replacements,
            _ => false,
        }
    }
}

impl Default for TaxonNomenclature {
    fn default() -> Self {
        Self::ALL_ON
    }
}

/// How the mass bounds apply to a compound whose formula carries a charge.
///
/// `P2067` of such a compound is the mass of the ion itself, so a range worked
/// out for neutral molecules does not describe it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ChargedMass {
    /// The bounds apply to every compound alike.
    #[default]
    SameBounds,
    /// Charged compounds are left out.
    Excluded,
    /// Singly charged cations are held to these bounds instead, and other
    /// charged compounds are left out.
    Cation {
        /// Inclusive lower bound in daltons.
        min: f64,
        /// Inclusive upper bound in daltons.
        max: f64,
    },
}

/// Complete set of user-supplied query filters.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchCriteria {
    /// Taxon name, QID, or `*`.
    pub taxon: String,
    /// Reference Wikidata QID or DOI.
    pub reference: String,
    /// Nomenclatural expansion toggles applied to taxon searches.
    pub taxon_names: TaxonNomenclature,
    /// Structure literal (`SMILES`, molfile) or compound identifier/name.
    pub structure: String,
    /// Structure matching mode.
    pub structure_search: SmilesSearchType,
    /// Tanimoto cutoff in `(0.0, 1.0]` used in similarity mode.
    pub structure_threshold: f64,
    /// Inclusive lower molecular mass bound in daltons.
    pub mass_min: f64,
    /// Inclusive upper molecular mass bound in daltons.
    pub mass_max: f64,
    /// How the mass bounds apply to charged compounds.
    pub charged_mass: ChargedMass,
    /// Inclusive lower publication year bound.
    pub year_min: u16,
    /// Inclusive upper publication year bound.
    pub year_max: u16,
    /// Master switch gating formula and element constraints.
    pub formula_enabled: bool,
    /// Exact molecular formula string.
    pub formula_exact: String,
    /// Minimum carbon count.
    pub c_min: u16,
    /// Maximum carbon count.
    pub c_max: u16,
    /// Minimum hydrogen count.
    pub h_min: u16,
    /// Maximum hydrogen count.
    pub h_max: u16,
    /// Minimum nitrogen count.
    pub n_min: u16,
    /// Maximum nitrogen count.
    pub n_max: u16,
    /// Minimum oxygen count.
    pub o_min: u16,
    /// Maximum oxygen count.
    pub o_max: u16,
    /// Minimum phosphorus count.
    pub p_min: u16,
    /// Maximum phosphorus count.
    pub p_max: u16,
    /// Minimum sulfur count.
    pub s_min: u16,
    /// Maximum sulfur count.
    pub s_max: u16,
    /// Fluorine presence state.
    pub f_state: ElementState,
    /// Chlorine presence state.
    pub cl_state: ElementState,
    /// Bromine presence state.
    pub br_state: ElementState,
    /// Iodine presence state.
    pub i_state: ElementState,
}

impl SearchCriteria {
    /// Constructs default unconstrained criteria bounded above by `year_max`.
    #[must_use]
    pub const fn up_to_year(year_max: u16) -> Self {
        Self {
            taxon: String::new(),
            reference: String::new(),
            taxon_names: TaxonNomenclature::ALL_ON,
            structure: String::new(),
            structure_search: SmilesSearchType::Exact,
            structure_threshold: DEFAULT_STRUCTURE_THRESHOLD,
            mass_min: 0.0,
            mass_max: MASS_MAX,
            charged_mass: ChargedMass::SameBounds,
            year_min: YEAR_MIN,
            year_max,
            formula_enabled: false,
            formula_exact: String::new(),
            c_min: 0,
            c_max: element_max::C,
            h_min: 0,
            h_max: element_max::H,
            n_min: 0,
            n_max: element_max::N,
            o_min: 0,
            o_max: element_max::O,
            p_min: 0,
            p_max: element_max::P,
            s_min: 0,
            s_max: element_max::S,
            f_state: ElementState::Allowed,
            cl_state: ElementState::Allowed,
            br_state: ElementState::Allowed,
            i_state: ElementState::Allowed,
        }
    }

    /// Returns `(symbol, min, max, default_max)` for the six counted elements.
    ///
    /// Server-side SPARQL range filters read the first token per symbol,
    /// assuming Wikidata's flat Hill-order `P274` formula format.
    #[must_use]
    pub const fn element_ranges(&self) -> [(&'static str, u16, u16, u16); 6] {
        [
            ("C", self.c_min, self.c_max, element_max::C),
            ("H", self.h_min, self.h_max, element_max::H),
            ("N", self.n_min, self.n_max, element_max::N),
            ("O", self.o_min, self.o_max, element_max::O),
            ("P", self.p_min, self.p_max, element_max::P),
            ("S", self.s_min, self.s_max, element_max::S),
        ]
    }

    /// Returns `(symbol, state)` for the four optional halogens.
    #[must_use]
    pub const fn halogen_states(&self) -> [(&'static str, ElementState); 4] {
        [
            ("F", self.f_state),
            ("Cl", self.cl_state),
            ("Br", self.br_state),
            ("I", self.i_state),
        ]
    }

    /// True if mass bounds are narrower than `0.0..=MASS_MAX` or non-finite.
    #[must_use]
    pub fn has_mass_filter(&self) -> bool {
        !self.mass_min.is_finite()
            || !self.mass_max.is_finite()
            || self.mass_min > 0.0
            || self.mass_max < MASS_MAX
    }

    /// True if year bounds are narrower than `YEAR_MIN..=year_max`.
    #[must_use]
    pub const fn has_year_filter(&self, year_max: u16) -> bool {
        self.year_min > YEAR_MIN || self.year_max < year_max
    }

    /// True if any formula text, element count range, or halogen state is non-default.
    #[must_use]
    pub fn has_formula_criteria(&self) -> bool {
        !self.formula_exact.trim().is_empty()
            || self
                .element_ranges()
                .into_iter()
                .any(|(_, lo, hi, cap)| lo > 0 || hi < cap)
            || self
                .halogen_states()
                .into_iter()
                .any(|(_, state)| state != ElementState::Allowed)
    }

    /// True if formula filtering is enabled and has at least one active formula constraint.
    #[must_use]
    pub fn has_formula_filter(&self) -> bool {
        self.formula_enabled && self.has_formula_criteria()
    }

    /// True if any filter other than taxon constrains the query.
    #[must_use]
    pub fn has_effective_filters(&self, year_max: u16) -> bool {
        !self.structure.trim().is_empty()
            || !self.reference.trim().is_empty()
            || self.has_mass_filter()
            || self.has_year_filter(year_max)
            || self.has_formula_filter()
    }

    /// True if at least one of taxon, reference, or structure is non-blank.
    #[must_use]
    pub fn is_searchable(&self) -> bool {
        !self.taxon.trim().is_empty()
            || !self.reference.trim().is_empty()
            || !self.structure.trim().is_empty()
    }
}
