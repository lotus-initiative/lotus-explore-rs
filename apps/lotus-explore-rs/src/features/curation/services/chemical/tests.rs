// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `chemical`, in their own file.

#[test]
fn bridge_parsers_accept_valid_scalars_and_reject_malformed_payloads() {
    assert_eq!(
        super::parse_exact_mass_value(&serde_json::json!(302.236)).ok(),
        Some(302.236),
        "finite float mass must parse"
    );
    for bad in [
        serde_json::json!("302.236"),
        serde_json::json!(null),
        serde_json::json!({}),
    ] {
        assert!(
            super::parse_exact_mass_value(&bad).is_err(),
            "non-numeric exactMass payload {bad} must fail loudly"
        );
    }

    assert_eq!(
        super::parse_undefined_stereo_value(&serde_json::json!(true)).ok(),
        Some(true),
        "boolean stereo payload must parse"
    );
    for bad in [
        serde_json::json!("true"),
        serde_json::json!(1),
        serde_json::json!(null),
    ] {
        assert!(
            super::parse_undefined_stereo_value(&bad).is_err(),
            "non-boolean hasUndefinedStereo payload {bad} must fail loudly"
        );
    }
}
