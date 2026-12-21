// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use super::{is_isomeric_smiles, wikidata_formula};

#[test]
fn a_formula_is_written_back_with_wikidata_subscripts() {
    assert_eq!(wikidata_formula("C15H10O7"), "C₁₅H₁₀O₇");
    assert_eq!(wikidata_formula("Ca3(PO4)2"), "Ca₃(PO₄)₂");
    assert_eq!(wikidata_formula("CuSO4·5H2O"), "CuSO₄·5H₂O");
    assert_eq!(wikidata_formula("C5H6N⁺"), "C₅H₆N⁺");
    assert_eq!(wikidata_formula("Fe2+"), "Fe2+");
    assert_eq!(wikidata_formula("SO42-"), "SO₄2-");
}

#[test]
fn stereo_and_isotopes_mark_an_isomeric_smiles() {
    assert!(is_isomeric_smiles("C[C@H](N)C(=O)O"));
    assert!(is_isomeric_smiles("F/C=C/F"));
    assert!(is_isomeric_smiles("[2H]C([2H])([2H])O"));
    assert!(is_isomeric_smiles("C[13C](=O)O"));
    assert!(!is_isomeric_smiles("CC(=O)[O-]"));
    assert!(!is_isomeric_smiles("CCO"));
}
