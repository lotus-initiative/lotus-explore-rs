// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `export::tabular` helper formatting.

use super::*;

#[test]
fn format_mass_omits_non_finite_and_formats_integers_with_decimal() {
    assert_eq!(format_mass(None), "");
    assert_eq!(format_mass(Some(f64::NAN)), "");
    assert_eq!(format_mass(Some(f64::INFINITY)), "");
    assert_eq!(format_mass(Some(f64::NEG_INFINITY)), "");
    assert_eq!(format_mass(Some(180.0)), "180.0");
    assert_eq!(format_mass(Some(194.19)), "194.19");
}
