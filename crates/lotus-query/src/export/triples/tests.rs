// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use super::wikidata_formula;

#[test]
fn a_formula_is_written_back_with_wikidata_subscripts() {
    assert_eq!(wikidata_formula("C15H10O7"), "C₁₅H₁₀O₇");
    assert_eq!(wikidata_formula("Ca3(PO4)2"), "Ca₃(PO₄)₂");
    assert_eq!(wikidata_formula("CuSO4·5H2O"), "CuSO₄·5H₂O");
    assert_eq!(wikidata_formula("C5H6N⁺"), "C₅H₆N⁺");
    assert_eq!(wikidata_formula("O4S²⁻"), "O₄S²⁻");
    assert_eq!(wikidata_formula("SO4²⁻"), "SO₄²⁻");
    assert_eq!(wikidata_formula("Fe²⁺"), "Fe²⁺");
    assert_eq!(wikidata_formula("Cr2O7²⁻"), "Cr₂O₇²⁻");
    assert_eq!(wikidata_formula("CuSO4·Fe²⁺"), "CuSO₄·Fe²⁺");
    assert_eq!(wikidata_formula("Fe^2+"), "Fe^2+");
    assert_eq!(wikidata_formula("SO4^2-"), "SO₄^2-");
    assert_eq!(wikidata_formula("SO4-2"), "SO₄-2");
    assert_eq!(wikidata_formula("¹³C6H12O6"), "¹³C₆H₁₂O₆");
    assert_eq!(wikidata_formula("C27H31O15+"), "C₂₇H₃₁O₁₅+");
    assert_eq!(wikidata_formula("C21H21O12+"), "C₂₁H₂₁O₁₂+");
    assert_eq!(wikidata_formula("C27H21O18-"), "C₂₇H₂₁O₁₈-");
    assert_eq!(wikidata_formula("C20H18NO4+"), "C₂₀H₁₈NO₄+");
    assert_eq!(wikidata_formula("NH4+"), "NH₄+");
    assert_eq!(wikidata_formula("C2H3O2-"), "C₂H₃O₂-");
    assert_eq!(wikidata_formula("HCO3-"), "HCO₃-");
    assert_eq!(wikidata_formula("C5H6N+"), "C₅H₆N+");
}
