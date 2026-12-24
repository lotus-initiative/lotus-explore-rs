// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

#![allow(clippy::expect_used, clippy::panic)]

use super::{ADDUCTS, Adduct, ChargedMass};

/// Monoisotopic mass of aspirin, C9H8O4, as Wikidata stores it in `P2067`.
const ASPIRIN: f64 = 180.042_258_7;

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-4
}

#[test]
fn the_common_ions_of_aspirin_have_their_textbook_m_over_z() {
    let expect = [
        ("[M+H]+", 181.049_535),
        ("[M+Na]+", 203.031_479),
        ("[M-H]-", 179.034_982),
        ("[M+2H]2+", 91.028_406),
        ("[2M+H]+", 361.091_794),
    ];
    for (name, mz) in expect {
        let adduct = Adduct::named(name).expect(name);
        assert!(
            close(adduct.mz(ASPIRIN), mz),
            "{name}: {}",
            adduct.mz(ASPIRIN)
        );
    }
}

#[test]
fn every_ion_maps_back_to_the_mass_it_came_from() {
    for adduct in ADDUCTS {
        let mz = adduct.mz(ASPIRIN);
        assert!(close(adduct.neutral_mass(mz), ASPIRIN), "{}", adduct.name);
    }
}

#[test]
fn a_ppm_tolerance_widens_the_neutral_range_around_the_molecule() {
    let adduct = Adduct::named("[M+H]+").expect("known");
    let (low, high) = adduct
        .neutral_mass_range(181.049_535, 5.0)
        .expect("a real m/z has a range");
    assert!(low < ASPIRIN && ASPIRIN < high);
    // 5 ppm of 181 is about 0.0009 Da either side.
    assert!(close(high - low, 2.0 * 181.049_535 * 5e-6));
}

#[test]
fn notation_is_matched_loosely() {
    assert_eq!(Adduct::named("[m+na]+"), Adduct::named("[M+Na]+"));
    assert_eq!(Adduct::named(" M+Na "), Adduct::named("[M+Na]+"));
    assert_eq!(Adduct::named("[M+Xe]+"), None);
    for invalid in ["[M+H]-", "[M-H]+", "[M+2H]+", "[M+H]2+", "[M+H]garbage"] {
        assert_eq!(Adduct::named(invalid), None, "{invalid}");
    }
}

#[test]
fn overflow_mz_has_no_range() {
    let doubly = Adduct::named("[M+2H]2+").expect("known");
    assert_eq!(doubly.neutral_mass_range(1e308, 0.0), None);
}

#[test]
fn nonsense_input_has_no_range() {
    let adduct = Adduct::named("[M+H]+").expect("known");
    for (mz, ppm) in [
        (0.0, 5.0),
        (-1.0, 5.0),
        (f64::NAN, 5.0),
        (181.0, -1.0),
        (0.5, 5.0),
    ] {
        assert_eq!(
            adduct.neutral_mass_range(mz, ppm),
            None,
            "{mz} at {ppm} ppm"
        );
    }
}

/// Within a millionth of a dalton: tight enough to see an electron (0.00055).
fn exact(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-6
}

#[test]
fn every_ion_has_its_exact_m_over_z() {
    // Aspirin, M = 180.042_258_7, from textbook masses: e = 0.000_548_58,
    // H+ = 1.007_276_47, Na = 22.989_769_28, K = 38.963_706_49,
    // NH4 = 18.034_374_13, H2O = 18.010_564_68, 35Cl = 34.968_852_68,
    // HCOO = 44.997_654_0. Exact to a millionth of a dalton, so an electron
    // added on the wrong side, or a mass difference turned into a sum, shows.
    let expect = [
        ("[M+H]+", 181.049_535_2),
        ("[M+Na]+", 203.031_479_4),
        ("[M+K]+", 219.005_416_6),
        ("[M+NH4]+", 198.076_084_3),
        ("[M+H-H2O]+", 163.038_970_5),
        ("[M+2H]2+", 91.028_405_8),
        ("[2M+H]+", 361.091_793_9),
        ("[M]+", 180.041_710_1),
        ("[M-H]-", 179.034_982_2),
        ("[M+Cl]-", 215.011_660_0),
        ("[M+HCOO]-", 225.040_461_3),
        ("[2M-H]-", 359.077_240_9),
    ];
    assert_eq!(expect.len(), ADDUCTS.len(), "every ion is pinned");
    for (name, mz) in expect {
        let adduct = Adduct::named(name).expect(name);
        assert!(
            exact(adduct.mz(ASPIRIN), mz),
            "{name}: {}",
            adduct.mz(ASPIRIN)
        );
    }
}

#[test]
fn the_charge_sign_is_the_one_the_notation_ends_with() {
    for adduct in ADDUCTS {
        assert_eq!(
            adduct.charge < 0,
            adduct.name.ends_with('-'),
            "{}",
            adduct.name
        );
    }
}

#[test]
fn a_range_needs_a_positive_m_over_z_and_a_positive_mass() {
    // An anion of m/z 0 would come from a molecule of one proton's mass.
    let anion = Adduct::named("[M-H]-").expect("known");
    assert_eq!(anion.neutral_mass_range(0.0, 0.0), None);
    // An ion carrying nothing but its adduct: the molecule weighs exactly 0.
    let proton = Adduct::named("[M+H]+").expect("known");
    assert_eq!(proton.neutral_mass_range(proton.mz(0.0), 0.0), None);
}

#[test]
fn a_charged_molecule_is_only_its_own_ion() {
    let own = Adduct::named("[M]+").expect("known");
    let proton = Adduct::named("[M+H]+").expect("known");
    assert_eq!(own.mz_of_charged(336.123, 1), Some(336.123), "[M]+");
    assert_eq!(proton.mz_of_charged(336.123, 1), None, "[M+H]+");
    assert_eq!(own.mz_of_charged(622.303, 2), None, "a dication");
    assert_eq!(
        proton.mz_of_charged(ASPIRIN, 0),
        Some(proton.mz(ASPIRIN)),
        "neutral"
    );
}

#[test]
fn an_mz_matches_a_cation_only_as_itself() {
    let own = Adduct::named("[M]+").expect("known");
    let ChargedMass::Cation { min, max } = own.charged_mass(500.0, 10.0) else {
        panic!("[M]+ finds cations");
    };
    assert!(
        (min - 499.995).abs() < 1e-9 && (max - 500.005).abs() < 1e-9,
        "{min}..{max}"
    );
    let proton = Adduct::named("[M+H]+").expect("known");
    assert_eq!(proton.charged_mass(500.0, 10.0), ChargedMass::Excluded);
}
