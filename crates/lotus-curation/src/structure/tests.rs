// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for the structure conversion, in their own file.

#![allow(clippy::expect_used, clippy::indexing_slicing)]

use super::*;
use lotus_search::testing::Scripted;

/// Build a transport from replies made at runtime.
///
/// They leak: a test process is short-lived, and a fixture that must be
/// spelled as one long literal is a fixture nobody can read.
fn script(rows: Vec<(u16, String)>) -> Scripted {
    Scripted::new(
        rows.into_iter()
            .map(|(status, body)| (status, &*Box::leak(body.into_boxed_str())))
            .collect(),
    )
}

/// A successful conversion row, as the service writes it.
fn ok(output: &str) -> String {
    format!(r#"{{"success":true,"output":"{output}","error":""}}"#)
}

/// A whole batch reply, one successful row per output.
fn batch(outputs: &[&str]) -> String {
    let rows: Vec<String> = outputs.iter().map(|output| ok(output)).collect();
    format!(r#"{{"results":[{}]}}"#, rows.join(","))
}

/// The three replies a full conversion takes, for one structure.
fn one_structure() -> Vec<(u16, String)> {
    vec![
        (200, batch(&["LFQSCWFLJHTTHZ-UHFFFAOYSA-N"])),
        (200, batch(&["CCO"])),
        (200, batch(&["InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3"])),
    ]
}

/// A batch in which the first structure is unreadable and the second is not.
fn batch_with_one_bad() -> Vec<(u16, String)> {
    vec![
            (
                200,
                r#"{"results":[{"success":false,"output":"","error":"unparsable"},{"success":true,"output":"KEY2","error":""}]}"#
                    .to_string(),
            ),
            (200, batch(&["CCO", "CCC"])),
        ]
}

#[tokio::test]
async fn a_structure_becomes_the_key_wikidata_is_matched_on() {
    let http = script(one_structure());
    let mut converted = convert_structures(&http, &["CCO"])
        .await
        .expect("the conversion succeeds");
    let structure = converted.remove(0);

    assert_eq!(
        structure.inchikey.as_deref(),
        Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N")
    );
    assert_eq!(structure.canonical_smiles.as_deref(), Some("CCO"));
    assert_eq!(
        structure.isomeric_smiles, None,
        "achiral structure must not set isomeric_smiles"
    );
    assert!(structure.is_known());
    assert_eq!(
        structure.structure_key().inchikey.as_deref(),
        Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N")
    );
}

#[test]
fn has_stereo_marks_detects_each_marker_individually_and_rejects_achiral() {
    assert!(
        !has_stereo_marks("CCO"),
        "achiral SMILES has no stereo marks"
    );
    assert!(has_stereo_marks("C[C@@H](C(=O)O)N"), "tetrahedral @");
    assert!(has_stereo_marks("C/C=C/C"), "alkene /");
    assert!(has_stereo_marks(r"C\C=C\C"), r"alkene \");
}

#[test]
fn extract_and_normalize_formula_from_inchi() {
    assert_eq!(extract_formula_from_inchi(""), None);
    assert_eq!(extract_formula_from_inchi("CCO"), None);
    assert_eq!(extract_formula_from_inchi("InChI=1S/"), None);
    assert_eq!(
        extract_formula_from_inchi("  InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3  ").as_deref(),
        Some("C2H6O")
    );
    assert_eq!(
        normalize_formula_for_wikidata("C10H23N45O67P89"),
        "C₁₀H₂₃N₄₅O₆₇P₈₉"
    );
    let converted = ConvertedStructure {
        inchi: Some("InChI=1S/C3H7NO2/c1-2(4)3(5)6".into()),
        ..ConvertedStructure::default()
    };
    assert_eq!(converted.formula().as_deref(), Some("C₃H₇NO₂"));
}

#[tokio::test]
async fn a_whole_file_costs_three_requests_and_not_three_per_row() {
    // Why this is batched: the per-row version was rate-limited on the third
    // row of a five-row file. This is the assertion that keeps it that way.
    let http = script(vec![
        (200, batch(&["A", "B", "C", "D", "E"])),
        (200, batch(&["CCO", "CCC", "CCN", "CCC", "CCO"])),
        (200, batch(&["i1", "i2", "i3", "i4", "i5"])),
    ]);

    let rows = ["CCO", "CCC", "CCN", "CCC", "CCO"];
    let converted = convert_structures(&http, &rows)
        .await
        .expect("the file converts");

    assert_eq!(converted.len(), 5);
    assert_eq!(http.call_count(), 3, "three requests for the whole file");
}

#[tokio::test]
async fn every_structure_is_sent_in_one_request() {
    let http = script(vec![
        (200, batch(&["A", "B"])),
        (200, batch(&["CCO", "CCC"])),
        (200, batch(&["x", "y"])),
    ]);

    let _ = convert_structures(&http, &["CCO", "CCC"]).await;

    let asked = http.queries();
    assert!(asked[0].contains(r#""CCO""#), "{asked:?}");
    assert!(
        asked[0].contains(r#""CCC""#),
        "both structures in one request: {asked:?}"
    );
}

#[tokio::test]
async fn the_key_is_asked_for_first_and_there_is_no_isomeric_output() {
    let http = script(one_structure());
    let _ = convert_structures(&http, &["CCO"]).await;

    let asked = http.queries();
    assert!(asked[0].contains("output_format=inchikey"), "{asked:?}");
    assert!(
        asked[1].contains("output_format=canonicalsmiles"),
        "{asked:?}"
    );
    // The service has no isomeric-SMILES output; asking would fail.
    assert!(
        !asked.iter().any(|call| call.contains("isomeric")),
        "the service has no isomeric output: {asked:?}"
    );
}

#[tokio::test]
async fn the_structures_are_sent_as_smiles_and_trimmed() {
    let http = script(one_structure());
    let _ = convert_structures(&http, &[" CCO "]).await;

    // A spreadsheet cell with a stray space still converts.
    assert!(
        http.queries()[0].contains(r#""CCO""#),
        "{:?}",
        http.queries()
    );
}

#[tokio::test]
async fn a_structure_the_service_cannot_read_fails_its_row_not_the_file() {
    // One unreadable structure is a fact about that row. It comes back with no
    // key -- which the caller reports for that row -- and every other row is
    // still converted. Failing the batch left a curator with no report for
    // any row of a file because of one typo.
    let http = script(batch_with_one_bad());

    let converted = convert_structures(&http, &["bad", "CCO"])
        .await
        .expect("the file converts");

    assert_eq!(converted.len(), 2);
    assert!(
        converted.first().is_some_and(|row| !row.is_known()),
        "{converted:?}"
    );
    assert!(
        converted.get(1).is_some_and(ConvertedStructure::is_known),
        "{converted:?}"
    );
}

#[tokio::test]
async fn a_reply_that_is_short_is_a_parse_error_not_a_missing_row() {
    // If the service answers for fewer structures than it was sent, the
    // missing ones must not read as "this structure is absent" -- that is how
    // a compound nobody looked up gets reported as new.
    let http = script(vec![(200, batch(&["A"]))]);

    let err = convert_structures(&http, &["CCO", "CCC"])
        .await
        .expect_err("a short reply is not an answer for the file");

    assert!(matches!(err, CurationError::Parse(_)), "{err:?}");
    assert!(err.to_string().contains("1 of 2"), "{err}");
}

#[tokio::test]
async fn a_key_that_comes_back_empty_is_not_a_key() {
    // An empty output is how the service says "I have no answer", and
    // treating it as a key would query Wikidata for the empty string.
    let http = script(vec![(200, batch(&[""]))]);

    let err = convert_structures(&http, &["CCO"])
        .await
        .expect_err("an empty output is not a key");

    assert!(matches!(err, CurationError::Parse(_)), "{err:?}");
}

#[tokio::test]
async fn a_rejected_conversion_is_a_transport_error_naming_the_rate_limit() {
    let http = script(vec![(429, "slow down".into())]);
    let err = convert_structures(&http, &["CCO"])
        .await
        .expect_err("a 429 is not a conversion");
    assert!(matches!(err, CurationError::Http(_)), "{err:?}");
    assert!(
        err.is_recoverable(),
        "a 429 is what a retry is for: {err:?}"
    );
    // The one status a user can act on by asking for less.
    assert!(err.to_string().contains("rate-limiting"), "{err}");
}

#[tokio::test]
async fn a_missing_inchi_does_not_fail_the_conversion() {
    // The `InChI` is a bonus; the key is what the run turns on.
    let http = script(vec![
        (200, batch(&["LFQSCWFLJHTTHZ-UHFFFAOYSA-N"])),
        (200, batch(&["CCO"])),
        (500, "no".into()),
    ]);

    let mut converted = convert_structures(&http, &["CCO"])
        .await
        .expect("the run continues");
    let structure = converted.remove(0);

    assert!(structure.is_known(), "structure must still be known");
    assert_eq!(
        structure.inchi, None,
        "the InChI is optional, the key is not"
    );
}

#[tokio::test]
async fn per_row_or_blank_inchi_failures_degrade_to_none_for_single_and_batch() {
    let single_err_http = script(vec![
        (200, batch(&["LFQSCWFLJHTTHZ-UHFFFAOYSA-N"])),
        (200, batch(&["CCO"])),
        (
            200,
            serde_json::json!([{ "error": "inchi unavailable" }]).to_string(),
        ),
    ]);
    let mut converted = convert_structures(&single_err_http, &["CCO"])
        .await
        .expect("single conversion must ignore per-row inchi error");
    let single = converted.remove(0);
    assert_eq!(
        single.inchikey.as_deref(),
        Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N"),
        "inchikey must remain intact"
    );
    assert_eq!(
        single.inchi, None,
        "per-row inchi error must degrade to None"
    );

    let batch_blank_http = script(vec![
        (200, batch(&["LFQSCWFLJHTTHZ-UHFFFAOYSA-N", "KEY2"])),
        (200, batch(&["CCO", "CC"])),
        (
            200,
            serde_json::json!([
                { "output": "" },
                { "error": "timeout" }
            ])
            .to_string(),
        ),
    ]);
    let rows = convert_structures(&batch_blank_http, &["CCO", "CC"])
        .await
        .expect("batch conversion must ignore blank and failed inchi rows");
    assert_eq!(rows.len(), 2, "both rows must be returned");
    assert_eq!(rows[0].inchi, None, "blank inchi output degrades to None");
    assert_eq!(rows[1].inchi, None, "failed inchi row degrades to None");
}

#[tokio::test]
async fn no_structures_is_refused_rather_than_answered_with_nothing() {
    let http = script(vec![]);
    let err = convert_structures(&http, &[])
        .await
        .expect_err("an empty file is not a conversion");
    assert!(matches!(err, CurationError::InvalidInput(_)), "{err:?}");
    assert_eq!(http.call_count(), 0);
}

#[test]
fn a_success_with_no_output_is_a_parse_failure() {
    // The service answered, and what it answered was not a structure. That is
    // a shape this does not read, so it is reported as a parse failure rather
    // than quietly curating an empty value.
    for blank in ["", "   ", "\n\t "] {
        let converted = Converted {
            output: Some(blank.to_owned()),
            error: None,
        };
        let result = converted.into_result("SMILES");
        assert!(
            matches!(result, Err(CurationError::Parse(ref message)) if message.contains("no SMILES")),
            "{blank:?} is not an output, got {result:?}"
        );
    }
}

#[test]
fn a_real_output_is_trimmed_and_kept() {
    let result = Converted {
        output: Some("  CCO  ".to_owned()),
        error: None,
    }
    .into_result("SMILES");
    assert_eq!(result.unwrap_or_default().as_deref(), Some("CCO"));
}

/// Two branches in `convert_structures` with nothing on them, both of which
/// decide whether a bad reply becomes a retryable fault or a silent omission.
#[tokio::test]
async fn a_refused_request_names_the_conversion_rather_than_the_service() {
    // The conversion is a POST that never reached anything, so the message has
    // to say which request failed. `is_recoverable` is what a retry loop reads,
    // and a transport fault is the one worth retrying.
    let http = script(vec![(0, "connection refused".to_string())]);

    let err = convert_structures(&http, &["CCO"])
        .await
        .expect_err("a refused request is an error");

    assert!(
        matches!(err, CurationError::Http(ref m) if m.contains("structure conversion")),
        "the error must name the request that failed: {err:?}"
    );
    assert!(
        err.is_recoverable(),
        "a transport fault is worth retrying: {err:?}"
    );
}

#[tokio::test]
async fn a_reply_with_no_results_array_is_a_parse_failure() {
    // The service answered 200 with JSON that has no `results`. Reading that as
    // "no structures converted" would drop every row in the file; reading it as
    // a parse failure stops the run instead.
    let http = script(vec![(200, r#"{"status":"ok"}"#.to_string())]);

    let err = convert_structures(&http, &["CCO"])
        .await
        .expect_err("a reply with no results is not an answer");

    assert!(
        matches!(err, CurationError::Parse(ref m) if m.contains("result rows")),
        "{err:?}"
    );
    assert!(
        !err.is_recoverable(),
        "a shape this does not read will not read on a retry either: {err:?}"
    );
}

#[tokio::test]
async fn chiral_conversion_splits_canonical_and_isomeric_smiles() {
    let http = script(vec![
        (200, batch(&["QNAYBMKLOCPYGJ-REOHCLBHSA-N"])),
        (200, batch(&["C[C@@H](C(=O)O)N"])),
        (
            200,
            batch(&["InChI=1S/C3H7NO2/c1-2(4)3(5)6/h2H,4H2,1H3/t2-/m0/s1"]),
        ),
    ]);
    let mut converted = convert_structures(&http, &["C[C@@H](C(=O)O)N"])
        .await
        .expect("chiral structure converts");
    let structure = converted.remove(0);
    assert_eq!(structure.canonical_smiles.as_deref(), Some("CC(C(=O)O)N"));
    assert_eq!(
        structure.isomeric_smiles.as_deref(),
        Some("C[C@@H](C(=O)O)N")
    );
}

#[test]
fn strip_stereo_marks_removes_tetrahedral_and_alkene_stereo_cleanly() {
    assert_eq!(strip_stereo_marks("C[C@@H](C(=O)O)N"), "CC(C(=O)O)N");
    assert_eq!(strip_stereo_marks("C[C@](O)(F)Cl"), "CC(O)(F)Cl");
    assert_eq!(strip_stereo_marks("C[c@H](O)N"), "Cc(O)N");
    assert_eq!(strip_stereo_marks("C/C=C/C"), "CC=CC");
    assert_eq!(strip_stereo_marks("C/C=C\\C"), "CC=CC");
    assert_eq!(strip_stereo_marks("[13C@H](O)(F)Cl"), "[13CH](O)(F)Cl");
}

#[test]
fn strip_stereo_marks_removes_a_chirality_class_whole() {
    // The OpenSMILES examples for each class beyond `@` and `@@`.
    assert_eq!(strip_stereo_marks("N[C@TH1H](C)O"), "NC(C)O");
    assert_eq!(strip_stereo_marks("NC(Br)=[C@AL1]=C(F)I"), "NC(Br)=C=C(F)I");
    assert_eq!(strip_stereo_marks("F[Po@SP1](Cl)(Br)I"), "F[Po](Cl)(Br)I");
    assert_eq!(
        strip_stereo_marks("S[As@TB15](F)(Cl)(Br)N"),
        "S[As](F)(Cl)(Br)N"
    );
    assert_eq!(
        strip_stereo_marks("C[Co@OH22](F)(Cl)(Br)(I)S"),
        "C[Co](F)(Cl)(Br)(I)S"
    );
    // A carbon written without hydrogens keeps its brackets: it has none.
    assert_eq!(strip_stereo_marks("C[C]C"), "C[C]C");
}

#[test]
fn strip_stereo_marks_removes_cxsmiles_extension_and_stereo() {
    assert_eq!(
        strip_stereo_marks("C[C@H](O)[C@@H](C)Cl |&1:1,3|"),
        "CC(O)C(C)Cl"
    );
    assert_eq!(strip_stereo_marks("C/C=C/C |r|"), "CC=CC");
    assert_eq!(
        strip_stereo_marks("C[C@H](O)C |&1:1|   "),
        "CC(O)C",
        "trailing whitespace after CXSMILES extension must not disable stripping"
    );
    assert_eq!(strip_stereo_marks("C[C@H](O)C"), "CC(O)C");
    assert_eq!(strip_stereo_marks("|raw|"), "|raw|");
}

#[test]
fn a_charged_or_deprotonated_species_gets_its_own_formula() {
    // Choline: a permanent cation.
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/C5H14NO/c1-6(2,3)4-5-7/h7H,4-5H2,1-3H3/q+1")
            .as_deref(),
        Some("C5H14NO⁺")
    );
    // Acetylsalicylate: the neutral layer minus one proton.
    assert_eq!(
        extract_formula_from_inchi(
            "InChI=1S/C9H8O4/c1-6(10)13-8-5-3-2-4-7(8)9(11)12/h2-5H,1H3,(H,11,12)/p-1"
        )
        .as_deref(),
        Some("C9H7O4⁻")
    );
    // Ammonium: protonated, no carbon, so hydrogen sorts alphabetically.
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/H3N/h1H3/p+1").as_deref(),
        Some("H4N⁺")
    );
    // A dication keeps its digit in superscript through the P274 rewrite.
    let formula = extract_formula_from_inchi("InChI=1S/C10H16N2/c1/q+2").expect("parses");
    assert_eq!(normalize_formula_for_wikidata(&formula), "C₁₀H₁₆N₂²⁺");
}

#[test]
fn a_salt_is_summed_over_its_components() {
    // Sodium acetate: the layer counts the proton the acid gave up.
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/C2H4O2.Na/c1-2(3)4;/h1H3,(H,3,4);/q;+1/p-1")
            .as_deref(),
        Some("C2H3NaO2")
    );
    // Calcium acetate: a component count and a repeated charge.
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/2C2H4O2.Ca/c2*1-2(3)4;/h2*1H3,(H,3,4);/q;;+2/p-2")
            .as_deref(),
        Some("C4H6CaO4")
    );
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/2ClH.Zn/h2*1H;/q;;+2/p-2").as_deref(),
        Some("Cl2Zn")
    );
    // Sodium sulfate: one charge written for both sodium ions.
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/2Na.H2O4S/c;;1-5(2,3)4/h;;(H2,1,2,3,4)/q2*+1;/p-2")
            .as_deref(),
        Some("Na2O4S")
    );
    // Ethanol hydrate: neutral components carry no charge layer to prompt the sum.
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/C2H6O.H2O/c1-2-3;/h3H,2H2,1H3;1H2").as_deref(),
        Some("C2H8O2")
    );
}

#[test]
fn a_species_that_loses_its_last_hydrogen_writes_none() {
    // Chloride: hydrogen chloride with its one proton removed.
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/ClH/h1H/p-1").as_deref(),
        Some("Cl⁻")
    );
    // Hydronium: water with one more proton.
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/H2O/h1H2/p+1").as_deref(),
        Some("H3O⁺")
    );
    // Without carbon, hydrogen takes its alphabetical place among the rest.
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/BrH/h1H/p+1").as_deref(),
        Some("BrH2⁺")
    );
}

#[test]
fn charge_and_proton_overflow_falls_back_to_neutral_layer() {
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/CH4/q2147483647/p1").as_deref(),
        Some("CH4")
    );
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/CH4/q-2147483648/p-1").as_deref(),
        Some("CH4")
    );
}

#[test]
fn inchi_layer_scan_stops_before_fixed_h_and_reconnected_sublayers() {
    assert_eq!(
        extract_formula_from_inchi("InChI=1/C2H6O/c1-2-3/h3H/f/q+2").as_deref(),
        Some("C2H6O"),
        "charge inside /f sublayer must not override main layer"
    );
    assert_eq!(
        extract_formula_from_inchi("InChI=1/C2H6O/q+1/rC2H6O/q-2").as_deref(),
        Some("C2H6O⁺"),
        "charge inside /r sublayer must not overwrite main-layer /q+1"
    );
}

#[test]
fn single_component_stoichiometric_inchi_sums_atoms_instead_of_leading_subscript() {
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/2C2H6O/c2*1-2-3/h2*3H,2H2,1H3").as_deref(),
        Some("C4H12O2")
    );
    assert_eq!(
        extract_formula_from_inchi("InChI=1S/2H2O/h2*1H2").as_deref(),
        Some("H4O2")
    );
    assert_eq!(
        normalize_formula_for_wikidata(
            &extract_formula_from_inchi("InChI=1S/2H2O/h2*1H2").expect("formula")
        ),
        "H₄O₂"
    );
}

#[test]
fn converted_structure_exact_mass_derives_from_inchi_with_charge_adjustment() {
    let berberine = crate::ConvertedStructure {
        inchi: Some("InChI=1S/C20H18NO4/c1-22-17-4-3-12-7-16-14-9-19-18(24-11-25-19)8-13(14)5-6-21(16)10-15(12)20(17)23-2/h3-4,7-10H,5-6,11H2,1-2H3/q+1".into()),
        ..crate::ConvertedStructure::default()
    };
    let mass = berberine.exact_mass().expect("berberine mass");
    assert!(
        (mass - 336.123_034).abs() < 1e-6,
        "berberine cation exact mass: {mass}"
    );
    assert_eq!(
        crate::ConvertedStructure::default().exact_mass(),
        None,
        "missing InChI yields None"
    );
}
