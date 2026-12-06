// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `http_client` script generation and outcome parsing.

#![allow(clippy::expect_used)]

use super::{build_rdkit_eval_script, parse_rdkit_bridge_outcome};
use lotus_curation::CurationError;

#[test]
fn eval_script_trims_and_safely_encodes_hostile_smiles_literals() {
    for input in [
        "  CCO  ",
        r#"C/C=C/C""#,
        r"C\\C",
        "'); alert(1); ('",
        "C[C@@H](C(=O)O)N",
        "line\nbreak",
    ] {
        let script = build_rdkit_eval_script("convert", input).expect("script encodes");
        let expected_literal = serde_json::to_string(input.trim()).expect("json literal");
        assert!(
            script.contains(&format!("await bridge.convert({expected_literal});")),
            "expected safe call with {expected_literal} in:\n{script}"
        );
    }
}

#[test]
fn parse_rdkit_bridge_outcome_distinguishes_values_null_and_errors() {
    let ok = serde_json::json!({ "lotus_rdkit_value": { "smiles": "CCO" } });
    assert_eq!(
        parse_rdkit_bridge_outcome("convert", &ok).expect("value outcome"),
        serde_json::json!({ "smiles": "CCO" })
    );

    let null_value = serde_json::json!({ "lotus_rdkit_value": null });
    assert_eq!(
        parse_rdkit_bridge_outcome("convert", &null_value).expect("explicit null"),
        serde_json::Value::Null
    );

    let err_payload = serde_json::json!({ "lotus_rdkit_error": "invalid SMILES" });
    let err = parse_rdkit_bridge_outcome("convert", &err_payload).expect_err("error must fail");
    assert!(
        matches!(err, CurationError::Http(ref msg) if msg == "rdkit.js convert failed: invalid SMILES"),
        "unexpected error: {err:?}"
    );

    let empty = serde_json::json!({});
    let missing = parse_rdkit_bridge_outcome("convert", &empty).expect_err("missing value");
    assert!(
        matches!(missing, CurationError::Http(ref msg) if msg == "rdkit.js convert returned no value"),
        "unexpected error: {missing:?}"
    );
}
