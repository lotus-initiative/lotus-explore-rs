// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `utc` calendar conversion internals.

use super::*;

#[test]
fn civil_and_days_round_trip_every_day_from_1900_through_2105() {
    let mut expected_day = days_from_civil(1900, 1, 1);
    for year in 1900_i32..=2105 {
        for month in 1_u8..=12 {
            let dim = month_length(year, month);
            for day in 1_u8..=dim {
                let computed = days_from_civil(i64::from(year), i64::from(month), i64::from(day));
                assert_eq!(computed, expected_day, "{year:04}-{month:02}-{day:02}");
                assert_eq!(
                    civil_from_days(computed),
                    (year, month, day),
                    "round-trip {year:04}-{month:02}-{day:02}"
                );
                expected_day += 1;
            }
        }
    }
    assert!(!is_leap_year(1900));
    assert!(is_leap_year(2000));
    assert!(is_leap_year(2024));
    assert!(!is_leap_year(2100));
}
