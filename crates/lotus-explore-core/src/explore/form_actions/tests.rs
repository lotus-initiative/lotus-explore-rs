// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `form_actions`, in their own file.

use super::*;

#[test]
fn form_action_mutates_taxon_field() {
    let crit = SearchCriteria {
        taxon: "original".to_string(),
        ..SearchCriteria::up_to_year(2026)
    };
    let result = apply_form_action(crit, FormAction::Taxon("updated".to_string()));
    assert_eq!(result.taxon, "updated");
}

#[test]
// The action writes the exact literal `100.5` through; equality must hold
// bit-for-bit to prove the write-through, so exact float comparison is the
// meaningful assertion here.
#[allow(clippy::float_cmp)]
fn form_action_mutates_mass_range() {
    let crit = SearchCriteria::up_to_year(2026);
    let result = apply_form_action(crit, FormAction::MassMin(100.5));
    assert_eq!(result.mass_min, 100.5);
}

#[test]
fn form_action_mutates_element_bounds() {
    let crit = SearchCriteria::up_to_year(2026);
    let result = apply_form_action(crit, FormAction::CMin(50));
    assert_eq!(result.c_min, 50);
}

#[test]
fn form_action_mutates_halogen_states() {
    let crit = SearchCriteria::up_to_year(2026);
    let result = apply_form_action(crit, FormAction::FState(ElementState::Excluded));
    assert_eq!(result.f_state, ElementState::Excluded);
}

#[test]
fn form_action_immutable_applies_to_copy() {
    let original = SearchCriteria::up_to_year(2026);
    let _result = apply_form_action(original.clone(), FormAction::Taxon("test".into()));
    // Original unchanged
    assert_eq!(original.taxon, SearchCriteria::up_to_year(2026).taxon);
}

#[test]
fn form_action_mut_updates_existing_reference() {
    let mut criteria = SearchCriteria::up_to_year(2026);
    apply_form_action_mut(&mut criteria, FormAction::FormulaEnabled(true));
    apply_form_action_mut(&mut criteria, FormAction::FormulaExact("C15H10O5".into()));
    assert!(criteria.formula_enabled);
    assert_eq!(criteria.formula_exact, "C15H10O5");
}

#[test]
fn taxon_nomenclature_and_scalar_form_actions_update_criteria() {
    use lotus_model::taxon_nomenclature::ALL as NOMENCLATURE_RELATIONS;

    let mut criteria = SearchCriteria::up_to_year(2026);

    for rel in &NOMENCLATURE_RELATIONS {
        apply_form_action_mut(
            &mut criteria,
            FormAction::TaxonNomenclature {
                relation: rel,
                on: false,
            },
        );
        assert!(
            !criteria.taxon_names.for_relation(rel),
            "nomenclature relation {} must toggle off",
            rel.id
        );
        criteria = apply_form_action(
            criteria,
            FormAction::TaxonNomenclature {
                relation: rel,
                on: true,
            },
        );
        assert!(
            criteria.taxon_names.for_relation(rel),
            "nomenclature relation {} must toggle on",
            rel.id
        );
    }

    for action in [
        FormAction::Taxon("Q158572".into()),
        FormAction::Smiles("CCO".into()),
        FormAction::Reference("Q23118".into()),
        FormAction::SmilesSearchType(SmilesSearchType::Similarity),
        FormAction::SimilarityThreshold(0.82),
        FormAction::MassMin(100.25),
        FormAction::MassMax(900.75),
        FormAction::YearMin(1990),
        FormAction::YearMax(2025),
    ] {
        apply_form_action_mut(&mut criteria, action);
    }

    assert_eq!(criteria.taxon, "Q158572", "Taxon must update");
    assert_eq!(criteria.structure, "CCO", "Smiles must update");
    assert_eq!(criteria.reference, "Q23118", "Reference must update");
    assert_eq!(
        criteria.structure_search,
        SmilesSearchType::Similarity,
        "SmilesSearchType must update"
    );
    assert!(
        (criteria.structure_threshold - 0.82).abs() < f64::EPSILON,
        "SimilarityThreshold must update"
    );
    assert!(
        (criteria.mass_min - 100.25).abs() < f64::EPSILON,
        "MassMin must update"
    );
    assert!(
        (criteria.mass_max - 900.75).abs() < f64::EPSILON,
        "MassMax must update"
    );
    assert_eq!(criteria.year_min, 1990, "YearMin must update");
    assert_eq!(criteria.year_max, 2025, "YearMax must update");
}

#[test]
fn formula_and_halogen_form_actions_update_criteria() {
    let mut criteria = SearchCriteria::up_to_year(2026);
    for action in [
        FormAction::FormulaEnabled(true),
        FormAction::FormulaExact("C6H12O6".into()),
        FormAction::CMin(1),
        FormAction::CMax(30),
        FormAction::HMin(2),
        FormAction::HMax(60),
        FormAction::NMin(1),
        FormAction::NMax(10),
        FormAction::OMin(1),
        FormAction::OMax(12),
        FormAction::PMin(1),
        FormAction::PMax(4),
        FormAction::SMin(1),
        FormAction::SMax(5),
        FormAction::FState(ElementState::Required),
        FormAction::ClState(ElementState::Excluded),
        FormAction::BrState(ElementState::Required),
        FormAction::IState(ElementState::Excluded),
    ] {
        apply_form_action_mut(&mut criteria, action);
    }

    assert!(criteria.formula_enabled, "FormulaEnabled must update");
    assert_eq!(
        criteria.formula_exact, "C6H12O6",
        "FormulaExact must update"
    );
    assert_eq!(criteria.c_min, 1, "CMin must update");
    assert_eq!(criteria.c_max, 30, "CMax must update");
    assert_eq!(criteria.h_min, 2, "HMin must update");
    assert_eq!(criteria.h_max, 60, "HMax must update");
    assert_eq!(criteria.n_min, 1, "NMin must update");
    assert_eq!(criteria.n_max, 10, "NMax must update");
    assert_eq!(criteria.o_min, 1, "OMin must update");
    assert_eq!(criteria.o_max, 12, "OMax must update");
    assert_eq!(criteria.p_min, 1, "PMin must update");
    assert_eq!(criteria.p_max, 4, "PMax must update");
    assert_eq!(criteria.s_min, 1, "SMin must update");
    assert_eq!(criteria.s_max, 5, "SMax must update");
    assert_eq!(
        criteria.f_state,
        ElementState::Required,
        "FState must update"
    );
    assert_eq!(
        criteria.cl_state,
        ElementState::Excluded,
        "ClState must update"
    );
    assert_eq!(
        criteria.br_state,
        ElementState::Required,
        "BrState must update"
    );
    assert_eq!(
        criteria.i_state,
        ElementState::Excluded,
        "IState must update"
    );
}
