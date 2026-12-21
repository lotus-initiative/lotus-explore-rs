// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for dispatch retry cooldown rounding.

use super::*;

#[test]
fn cooldown_retry_secs_rounds_up_fractional_seconds_only() {
    assert_eq!(cooldown_retry_secs(Duration::ZERO), 1);
    assert_eq!(cooldown_retry_secs(Duration::from_millis(200)), 1);
    assert_eq!(cooldown_retry_secs(Duration::from_secs(2)), 2);
    assert_eq!(cooldown_retry_secs(Duration::from_millis(2_001)), 3);
    assert_eq!(cooldown_retry_secs(Duration::from_secs(5)), 5);
}
