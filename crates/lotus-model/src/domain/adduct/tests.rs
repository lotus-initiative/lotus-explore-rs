// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

#![allow(clippy::expect_used)]

use super::{ADDUCTS, Adduct};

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
