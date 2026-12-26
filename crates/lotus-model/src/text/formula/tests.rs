// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

#![allow(clippy::expect_used)]

use super::{Formula, FormulaQuery, parse_formula};

fn hill(input: &str) -> Option<String> {
    parse_formula(input).map(|formula| formula.hill())
}

#[test]
fn wikidata_subscripts_and_ascii_read_the_same() {
    assert_eq!(hill("C₁₅H₁₀O₇"), Some("C15H10O7".to_owned()));
    assert_eq!(parse_formula("C₁₅H₁₀O₇"), parse_formula("C15H10O7"));
}

#[test]
fn elements_are_put_in_hill_order_and_repeated_atoms_add_up() {
    assert_eq!(hill("HOCH2CH3"), Some("C2H6O".to_owned()));
    assert_eq!(hill("H2O"), Some("H2O".to_owned()));
    assert_eq!(hill("NaCl"), Some("ClNa".to_owned()));
}

#[test]
fn groups_multiply_their_contents() {
    assert_eq!(hill("(CH3)2CHOH"), Some("C3H8O".to_owned()));
    assert_eq!(hill("Ca3(PO4)2"), Some("Ca3O8P2".to_owned()));
    assert_eq!(hill("K4[Fe(CN)6]"), Some("C6FeK4N6".to_owned()));
}

#[test]
fn hydrate_parts_count_every_water() {
    let formula = parse_formula("CuSO4·5H2O").expect("hydrate parses");
    assert_eq!(formula.count("H"), 10);
    assert_eq!(formula.count("O"), 9);
    assert_eq!(formula.hill(), "CuH10O9S");
    assert_eq!(parse_formula("CuSO4.5H2O"), Some(formula.clone()));
    assert_eq!(parse_formula("CuSO4*5H2O"), Some(formula));
}

#[test]
fn charges_are_read_in_every_usual_spelling() {
    for spelling in ["C5H6N+", "C5H6N⁺", "C5H6N^+", "C5H6N+1"] {
        let formula = parse_formula(spelling).expect(spelling);
        assert_eq!(formula.charge(), 1, "{spelling}");
        assert_eq!(formula.hill(), "C5H6N+");
    }
    assert_eq!(parse_formula("C4H4O4²⁻").map(|f| f.charge()), Some(-2));
    assert_eq!(parse_formula("C4H4O4−2").map(|f| f.charge()), Some(-2));
    assert_eq!(parse_formula("C4H4O4--").map(|f| f.charge()), Some(-2));
    assert_eq!(hill("C4H4O4²⁻"), Some("C4H4O4 2-".replace(' ', "")));
}

#[test]
fn a_salt_sums_the_charges_of_its_parts() {
    let formula = parse_formula("C2H3O2-.Na+").expect("salt parses");
    assert_eq!(formula.charge(), 0);
    assert_eq!(formula.hill(), "C2H3NaO2");
}

#[test]
fn isotopes_are_dropped_and_deuterium_counts_as_hydrogen() {
    assert_eq!(hill("¹³CH4"), Some("CH4".to_owned()));
    assert_eq!(hill("[13C]H4"), Some("CH4".to_owned()));
    assert_eq!(hill("CD3OD"), Some("CH4O".to_owned()));
}

#[test]
fn two_letter_symbols_win_only_when_they_are_elements() {
    assert_eq!(hill("CoCl2"), Some("Cl2Co".to_owned()));
    assert_eq!(hill("CO2"), Some("CO2".to_owned()));
}

#[test]
fn text_that_is_not_a_formula_is_refused() {
    for input in [
        "", "  ", "aspirin", "h12o6", "C0", "Xx2", "C6H12O6)", "(CH3", "C6 H6", "+",
    ] {
        assert_eq!(parse_formula(input), None, "{input:?}");
    }
}

#[test]
fn formulas_sort_element_by_element_not_as_text() {
    let mut formulas: Vec<_> = ["C10H16", "C9H8O4", "C6H12O6", "C6H12", "H2O"]
        .iter()
        .map(|text| parse_formula(text).expect(text))
        .collect();
    formulas.sort();
    let sorted: Vec<String> = formulas.iter().map(Formula::hill).collect();
    assert_eq!(sorted, ["C6H12", "C6H12O6", "C9H8O4", "C10H16", "H2O"]);
}

#[test]
fn a_query_pins_the_elements_it_names_and_leaves_the_rest_free() {
    let query = FormulaQuery::parse("C15H24").expect("query parses");
    assert!(query.matches(&parse_formula("C15H24O").expect("candidate")));
    assert!(query.matches(&parse_formula("C₁₅H₂₄O₂").expect("candidate")));
    assert!(!query.matches(&parse_formula("C16H24O").expect("candidate")));
    assert!(!query.matches(&parse_formula("C15H26O").expect("candidate")));
}

#[test]
fn a_short_prefix_no_longer_matches_a_longer_count() {
    let query = FormulaQuery::parse("C6H12O6").expect("query parses");
    assert!(query.matches(&parse_formula("C6H12O6").expect("candidate")));
    assert!(!query.matches(&parse_formula("C16H12O6").expect("candidate")));
}

#[test]
fn an_element_written_without_a_count_means_exactly_one() {
    let query = FormulaQuery::parse("CH4O").expect("query parses");
    assert!(query.matches(&parse_formula("CH4O").expect("candidate")));
    assert!(!query.matches(&parse_formula("CH4O2").expect("candidate")));
    assert!(!query.matches(&parse_formula("C2H4O").expect("candidate")));
}

#[test]
fn a_query_charge_must_match_but_a_neutral_query_ignores_charge() {
    let cation = parse_formula("C5H6N+").expect("candidate");
    assert!(
        FormulaQuery::parse("C5H6N")
            .expect("query")
            .matches(&cation)
    );
    assert!(
        FormulaQuery::parse("C5H6N+")
            .expect("query")
            .matches(&cation)
    );
    assert!(
        !FormulaQuery::parse("C5H6N-")
            .expect("query")
            .matches(&cation)
    );
}

#[test]
fn hydrogen_follows_carbon_even_where_the_alphabet_disagrees() {
    // F sorts before H alphabetically; Hill order puts H straight after C.
    let fluoroform = parse_formula("F3CH").expect("fluoroform");
    assert_eq!(fluoroform.atoms(), [("C", 1), ("H", 1), ("F", 3)]);
    assert_eq!(fluoroform.hill(), "CHF3");

    // Sorting compares the second element by the same rule: H before F.
    let mut formulas: Vec<_> = ["CF4", "CHF3"]
        .iter()
        .map(|text| parse_formula(text).expect(text))
        .collect();
    formulas.sort();
    let sorted: Vec<String> = formulas.iter().map(Formula::hill).collect();
    assert_eq!(sorted, ["CHF3", "CF4"]);
}

#[test]
fn every_superscript_digit_reads_as_its_value() {
    for (spelling, charge) in [
        ("C2H4O2⁴⁻", -4),
        ("C2H4O2⁵⁻", -5),
        ("C2H4O2⁶⁻", -6),
        ("C2H4O2⁷⁻", -7),
        ("C2H4O2⁸⁻", -8),
        ("C2H4O2⁹⁻", -9),
        ("C2H4O2¹⁰⁺", 10),
    ] {
        assert_eq!(
            parse_formula(spelling).map(|f| f.charge()),
            Some(charge),
            "{spelling}"
        );
    }
    assert_eq!(hill("¹⁴CO2"), Some("CO2".to_owned()));
    assert_eq!(hill("¹⁸⁰Hg"), Some("Hg".to_owned()));
}

#[test]
fn a_part_must_be_read_to_its_end_and_hold_atoms() {
    for input in ["C+H", "0H2O", "H2O.", ".H2O", "H2O.5+", "H2O.+"] {
        assert_eq!(parse_formula(input), None, "{input:?}");
    }
}

#[test]
fn a_charge_inside_an_open_group_is_refused() {
    for input in ["(CH3+", "[CH3+", "(CH3^+"] {
        assert_eq!(parse_formula(input), None, "{input:?}");
    }
}

#[test]
fn only_a_bracket_takes_a_leading_isotope_number() {
    assert_eq!(hill("[2H]2O"), Some("H2O".to_owned()));
    assert_eq!(parse_formula("(2H)2O"), None);
}

#[test]
fn a_repeated_sign_takes_no_number() {
    for input in ["C4H4O4--2", "C4H4O4²--", "C4H4O4+-"] {
        assert_eq!(parse_formula(input), None, "{input:?}");
    }
}

#[test]
fn overflow_empty_groups_and_invalid_charges_are_refused() {
    for input in [
        "C99999999999999999999",
        "99999999999999999999H2O",
        "C6H12O6^99999999999999999999+",
        "C6H12O6+99999999999999999999",
        "C6H12O6^99999999999999999999",
        "C6H12O6()",
        "C6H12O6[]",
        "C6H12O6[13]",
        "C6H12O6^",
        "C6H12O6+0",
        "C6H12O6^0+",
    ] {
        assert_eq!(parse_formula(input), None, "{input:?}");
    }
    assert_eq!(hill("CuSO4 · 5H2O"), Some("CuH10O9S".to_owned()));
}

#[test]
fn monoisotopic_mass_handles_neutrals_ions_and_synthetic_elements() {
    let assert_close = |formula: &str, expected: f64| {
        let actual = parse_formula(formula)
            .expect("formula parses")
            .monoisotopic_mass()
            .expect("mass computed");
        assert!(
            (actual - expected).abs() < 1e-6,
            "{formula}: got {actual}, expected {expected}"
        );
    };
    assert_close("C9H8O4", 180.042_259);
    assert_close("C3H7NO2", 89.047_678);
    assert_close("C20H18NO4+", 336.123_034);
    assert_close("C9H7O4-", 179.034_982);
    assert_close("Ru", 101.904_344_1);
    assert_close("Ce", 139.905_443_1);
    assert_close("Cd", 113.903_365_09);
    assert_close("Sn", 119.902_201_63);
    assert_close("Gd", 157.924_112_3);
    assert_eq!(
        parse_formula("H^1838+")
            .expect("parses")
            .monoisotopic_mass(),
        None,
        "charge exceeding total mass yields non-positive mass and returns None"
    );
    // Charge adjustment must equal -charge * m_e (cation lighter, anion heavier than neutral parent).
    let neutral_parent = parse_formula("C9H7O4")
        .expect("parses")
        .monoisotopic_mass()
        .expect("mass");
    let anion = parse_formula("C9H7O4-")
        .expect("parses")
        .monoisotopic_mass()
        .expect("mass");
    assert!(
        (anion - neutral_parent - 0.000_548_579_909).abs() < 1e-12,
        "anion must add one electron mass: {anion} vs {neutral_parent}"
    );
    assert_eq!(
        parse_formula("Tc").expect("parses").monoisotopic_mass(),
        None,
        "synthetic element Tc has no natural terrestrial isotopic abundance"
    );
}
