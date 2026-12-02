// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `chemical`, in their own file.

#![allow(clippy::cast_precision_loss)]

use serde_json::Value;

pub fn extract_exact_mass_from_json(value: &Value) -> Option<f64> {
    if let Some(v) = value
        .get("exact_molecular_weight")
        .and_then(parse_exact_mass_scalar)
    {
        return Some(v);
    }
    if let Some(obj) = value.as_object() {
        for nested in obj.values() {
            if let Some(v) = extract_exact_mass_from_json(nested) {
                return Some(v);
            }
        }
    }
    if let Some(arr) = value.as_array() {
        for nested in arr {
            if let Some(v) = extract_exact_mass_from_json(nested) {
                return Some(v);
            }
        }
    }
    None
}

fn parse_exact_mass_scalar(value: &Value) -> Option<f64> {
    if let Some(v) = value.as_f64() {
        return Some(v);
    }
    if let Some(v) = value.as_i64() {
        return Some(v as f64);
    }
    if let Some(v) = value.as_u64() {
        return Some(v as f64);
    }
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.replace(',', "").parse::<f64>().ok())
}

#[test]
fn a_mass_is_found_at_any_depth() {
    let nested = serde_json::json!({
        "results": [{ "compound": { "exact_molecular_weight": "46.04186" } }]
    });
    assert_eq!(
        extract_exact_mass_from_json(&nested),
        Some(46.04186),
        "nested exact mass should be extracted"
    );
}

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
