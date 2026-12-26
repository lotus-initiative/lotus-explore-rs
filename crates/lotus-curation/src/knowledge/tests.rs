// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for a live curation lookup, kept in their own file so the module
//! itself stays about the module.
//!
//! Fixtures are SPARQL JSON as `QLever` and the WDQS both return it: `results` is
//! an object holding a `bindings` array. Recorded bytes rather than constructed
//! values, so a change in the wire shape has to be made here deliberately.
//!
//! Nothing here touches the network. Every fixture is a recorded answer and the
//! transport is scripted, so there is nothing to refresh:
//! `cargo nextest run -p lotus-curation`.

mod fixtures {
    pub(super) const COMPOUND_FOUND: &str = r#"{
        "head": { "vars": [ "compound", "canonical", "iso", "inchi", "formula", "mass" ] },
        "results": { "bindings": [ {
            "compound": { "type": "uri", "value": "http://www.wikidata.org/entity/Q16521" },
            "canonical": { "type": "literal", "value": "CCO" },
            "formula": { "type": "literal", "value": "C2H6O" },
            "mass": { "type": "literal", "value": "46.07" }
        } ] }
    }"#;

    pub(super) const COMPOUND_LABEL_INSTEAD_OF_QID: &str = r#"{
        "results": { "bindings": [ {
            "compound": { "type": "literal", "value": "Quercetin" }
        } ] }
    }"#;

    pub(super) const TAXON_FOUND: &str = r#"{
        "results": { "bindings": [ {
            "taxon": { "type": "uri", "value": "http://www.wikidata.org/entity/Q16521" }
        } ] }
    }"#;

    pub(super) const REFERENCE_FOUND: &str = r#"{
        "results": { "bindings": [ {
            "ref": { "type": "uri", "value": "http://www.wikidata.org/entity/Q100" }
        } ] }
    }"#;

    pub(super) const NOTHING_FOUND: &str = r#"{
        "head": { "vars": [ "compound" ] },
        "results": { "bindings": [] }
    }"#;

    // `QLever` and the WDQS both answer an `ASK` in the results format, wrapped.
    // The bare literal is what a mirror answers with, and both must be readable.
    pub(super) const ASK_TRUE: &str = r#"{"head":{},"boolean":true}"#;
    pub(super) const ASK_FALSE: &str = r#"{"head":{},"boolean":false}"#;
    pub(super) const ASK_TRUE_BARE: &str = "true";
    pub(super) const ASK_FALSE_BARE: &str = "false";
}

mod unit {
    #![allow(clippy::expect_used, clippy::indexing_slicing)]

    use super::super::*;
    use crate::{create_compound_statements, parse_tabular};
    fn row(name: &str, smiles: &str, taxon: Option<&str>, doi: Option<&str>) -> CurationInputRow {
        CurationInputRow {
            name: name.into(),
            smiles: smiles.into(),
            taxon: taxon.map(std::borrow::ToOwned::to_owned),
            doi: doi.map(std::borrow::ToOwned::to_owned),
            status: None,
        }
    }

    fn known() -> crate::ConvertedStructure {
        crate::ConvertedStructure {
            inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
            canonical_smiles: Some("CCO".into()),
            ..crate::ConvertedStructure::default()
        }
    }

    fn compound_qid(qid: &str) -> WikidataLookup {
        WikidataLookup {
            compound: Some(WikidataCompound {
                qid: qid.into(),
                canonical_smiles: Some("CCO".into()),
                ..WikidataCompound::default()
            }),
            taxon_qid: Some("Q16521".into()),
            reference_qid: None,
            has_occurrence: Some(false),
        }
    }

    #[test]
    fn a_row_with_no_key_is_not_reported_as_new() {
        // The distinction that matters: "could not look it up" and "it is not
        // there" both produce no compound, and only one of them means a
        // statement should be written.
        let unknown = crate::ConvertedStructure::default();
        assert!(!unknown.is_known());
        let result = to_result_row(
            &row("X", "CCO", None, None),
            &unknown,
            &WikidataLookup::default(),
        );
        assert_eq!(result.status, CurationStatus::Error);
        assert!(
            result.note.contains("no InChIKey"),
            "the row must say why: {}",
            result.note
        );
    }

    #[test]
    fn a_compound_that_is_already_there_needs_nothing() {
        let mut lookup = compound_qid("Q1");
        lookup.has_occurrence = Some(true);
        lookup.taxon_qid = Some("Q16521".into());
        let result = to_result_row(
            &row("X", "CCO", Some("Gentiana lutea"), None),
            &known(),
            &lookup,
        );
        assert_eq!(result.status, CurationStatus::ExistingComplete);
        assert!(
            result.quickstatements.is_empty(),
            "nothing to submit: {:?}",
            result.quickstatements
        );
    }

    #[test]
    fn a_compound_with_no_taxon_in_the_row_needs_nothing() {
        // The compound is there and the row asks for nothing more, so there is
        // no gap to report.
        let lookup = WikidataLookup {
            compound: Some(WikidataCompound {
                qid: "Q1".into(),
                canonical_smiles: Some("CCO".into()),
                ..WikidataCompound::default()
            }),
            taxon_qid: None,
            reference_qid: None,
            has_occurrence: None,
        };
        let result = to_result_row(&row("X", "CCO", None, None), &known(), &lookup);
        assert_eq!(result.status, CurationStatus::ExistingComplete);
        assert!(
            result.quickstatements.is_empty(),
            "{:?}",
            result.quickstatements
        );
    }

    #[test]
    fn a_compound_that_is_there_but_lacks_the_occurrence_gets_one_statement() {
        let result = to_result_row(
            &row("X", "CCO", Some("Gentiana lutea"), None),
            &known(),
            &compound_qid("Q1"),
        );
        assert_eq!(result.status, CurationStatus::ExistingNeedsUpdates);
        assert_eq!(result.quickstatements.len(), 1);
        assert!(
            result.quickstatements[0].contains("Q1|P703|Q16521"),
            "{:?}",
            result.quickstatements
        );
        assert!(
            !result.quickstatements[0].contains("wd:"),
            "QuickStatements uses bare QIDs, not wd: prefixes: {:?}",
            result.quickstatements
        );
        assert!(
            !result.quickstatements[0].contains("CREATE"),
            "an existing compound must not emit CREATE: {:?}",
            result.quickstatements
        );
    }

    #[test]
    fn a_taxon_wikidata_does_not_have_leaves_the_row_pending_not_complete() {
        // The row asked for an occurrence in a taxon that could not be resolved.
        // Calling that "complete" tells the curator to submit nothing, and the
        // finding is then lost without anybody noticing.
        let lookup = WikidataLookup {
            compound: Some(WikidataCompound {
                qid: "Q1".into(),
                ..WikidataCompound::default()
            }),
            taxon_qid: None,
            reference_qid: None,
            has_occurrence: None,
        };
        let result = to_result_row(
            &row("X", "CCO", Some("Gentiana lutea"), None),
            &known(),
            &lookup,
        );

        assert_eq!(result.status, CurationStatus::PendingDependencies);
        assert!(
            result.note.contains("no taxon"),
            "the row must say what is missing: {}",
            result.note
        );
        // And the taxon itself is offered as a dependency, because an occurrence
        // cannot be asserted against an item that does not exist.
        let dependencies = result.dependency_blocks.join("\n");
        assert!(dependencies.contains("P225"), "{dependencies}");
        assert!(dependencies.contains("Gentiana lutea"), "{dependencies}");
        // The occurrence is not offered: it would fail.
        assert!(
            !result.quickstatements.iter().any(|s| s.contains("P703")),
            "an occurrence against a missing taxon would fail: {:?}",
            result.quickstatements
        );
    }

    #[test]
    fn a_genus_is_reported_rather_than_resolved() {
        let lookup = WikidataLookup {
            compound: Some(WikidataCompound {
                qid: "Q1".into(),
                ..WikidataCompound::default()
            }),
            taxon_qid: None,
            reference_qid: None,
            has_occurrence: None,
        };
        let result = to_result_row(&row("X", "CCO", Some("Gentiana"), None), &known(), &lookup);
        assert!(
            result.note.contains("genus"),
            "an ambiguous taxon must be called out: {}",
            result.note
        );
        // Creating an item called "Gentiana" from an ambiguous name would be
        // creating a real thing out of a guess.
        assert!(
            result.dependency_blocks.is_empty(),
            "{:?}",
            result.dependency_blocks
        );
    }

    #[test]
    fn a_compound_that_is_not_there_is_new_and_gets_a_create() {
        // The one case where a `CREATE` is right: no item, and a structure that
        // identifies what the item would be.
        let result = to_result_row(
            &row("Ethanol", "CCO", None, None),
            &known(),
            &WikidataLookup::default(),
        );
        assert_eq!(result.status, CurationStatus::NewCompound);

        let statements = result.quickstatements.join("\n");
        assert!(statements.contains("CREATE"), "{statements}");
        assert!(
            statements.contains("P31"),
            "an item with no class is unfindable: {statements}"
        );
        assert!(
            statements.contains("LFQSCWFLJHTTHZ-UHFFFAOYSA-N"),
            "{statements}"
        );
        assert!(statements.contains(r#""Ethanol""#), "{statements}");
        assert!(
            statements.contains("LAST|P233|\"CCO\""),
            "canonical SMILES goes to P233: {statements}"
        );
        assert!(
            !statements.contains("P2017"),
            "achiral structure must not emit P2017: {statements}"
        );
    }

    #[test]
    fn a_new_chiral_compound_emits_both_p233_and_p2017() {
        let chiral = crate::ConvertedStructure {
            inchikey: Some("QNAYBMKLOCPYGJ-REOHCLBHSA-N".into()),
            canonical_smiles: Some("CC(C(=O)O)N".into()),
            isomeric_smiles: Some("C[C@@H](C(=O)O)N".into()),
            inchi: Some("InChI=1S/C3H7NO2/c1-2(4)3(5)6/h2H,4H2,1H3,(H,5,6)/t2-/m0/s1".into()),
        };
        let result = to_result_row(
            &row("L-alanine", "C[C@@H](C(=O)O)N", None, None),
            &chiral,
            &WikidataLookup::default(),
        );
        assert_eq!(result.canonical_smiles.as_deref(), Some("CC(C(=O)O)N"));
        assert_eq!(result.isomeric_smiles.as_deref(), Some("C[C@@H](C(=O)O)N"));
        assert_eq!(
            result.inchi.as_deref(),
            Some("InChI=1S/C3H7NO2/c1-2(4)3(5)6/h2H,4H2,1H3,(H,5,6)/t2-/m0/s1")
        );
        assert_eq!(result.formula.as_deref(), Some("C₃H₇NO₂"));
        let statements = result.quickstatements.join("\n");
        assert!(
            statements.contains("LAST|Len|\"L-alanine\""),
            "English label goes to Len: {statements}"
        );
        assert!(
            statements.contains("LAST|P31|Q113145171") && statements.contains("LAST|P279|Q11173"),
            "bare QIDs in P31 and P279: {statements}"
        );
        assert!(
            statements.contains("LAST|P233|\"CC(C(=O)O)N\""),
            "stereo-stripped canonical SMILES goes to P233: {statements}"
        );
        assert!(
            statements.contains("LAST|P2017|\"C[C@@H](C(=O)O)N\""),
            "isomeric SMILES goes to P2017: {statements}"
        );
        assert!(
            statements.contains("LAST|P235|\"QNAYBMKLOCPYGJ-REOHCLBHSA-N\""),
            "InChIKey goes to P235: {statements}"
        );
        assert!(
            statements.contains(
                "LAST|P234|\"InChI=1S/C3H7NO2/c1-2(4)3(5)6/h2H,4H2,1H3,(H,5,6)/t2-/m0/s1\""
            ),
            "InChI goes to P234: {statements}"
        );
        assert!(
            statements.contains("LAST|P274|\"C₃H₇NO₂\""),
            "formula goes to P274: {statements}"
        );
        assert!(
            statements.contains("LAST|P2067|+89.047678U483261|S887|Q113907573"),
            "monoisotopic mass goes to P2067: {statements}"
        );
        assert!(
            result
                .exact_mass
                .is_some_and(|m| (m - 89.047_678).abs() < 1e-6),
            "result exact_mass populated from InChI: {:?}",
            result.exact_mass
        );
    }

    #[test]
    fn an_existing_compound_missing_structure_properties_gets_update_statements() {
        let converted = crate::ConvertedStructure {
            inchikey: Some("QNAYBMKLOCPYGJ-REOHCLBHSA-N".into()),
            canonical_smiles: Some("CC(C(=O)O)N".into()),
            isomeric_smiles: Some("C[C@@H](C(=O)O)N".into()),
            inchi: Some("InChI=1S/C3H7NO2".into()),
        };
        let lookup = WikidataLookup {
            compound: Some(WikidataCompound {
                qid: "Q218642".into(),
                ..WikidataCompound::default()
            }),
            taxon_qid: None,
            reference_qid: None,
            has_occurrence: None,
        };
        let result = to_result_row(
            &row("L-alanine", "C[C@@H](C(=O)O)N", None, None),
            &converted,
            &lookup,
        );
        assert_eq!(result.status, CurationStatus::ExistingNeedsUpdates);
        assert_eq!(result.formula.as_deref(), Some("C₃H₇NO₂"));
        assert_eq!(
            result.quickstatements,
            vec![
                "Q218642|P233|\"CC(C(=O)O)N\"|S887|Q123282952".to_string(),
                "Q218642|P2017|\"C[C@@H](C(=O)O)N\"".to_string(),
                "Q218642|P234|\"InChI=1S/C3H7NO2\"|S887|Q113907573".to_string(),
                "Q218642|P274|\"C₃H₇NO₂\"|S887|Q113907573".to_string(),
                "Q218642|P2067|+89.047678U483261|S887|Q113907573".to_string(),
            ]
        );

        let with_mass = WikidataLookup {
            compound: Some(WikidataCompound {
                qid: "Q218642".into(),
                mass: Some(89.05),
                ..WikidataCompound::default()
            }),
            ..WikidataLookup::default()
        };
        let existing_mass_row = to_result_row(
            &row("L-alanine", "C[C@@H](C(=O)O)N", None, None),
            &converted,
            &with_mass,
        );
        assert!(
            !existing_mass_row
                .quickstatements
                .iter()
                .any(|s| s.contains("|P2067|")),
            "existing P2067 mass must not emit duplicate P2067: {:?}",
            existing_mass_row.quickstatements
        );
        assert_eq!(existing_mass_row.exact_mass, Some(89.05));
    }

    #[test]
    fn a_new_compound_whose_structure_is_unknown_gets_no_create() {
        // Without a key, a `CREATE` would make a second item for a molecule that
        // may already have one. The row says so instead of guessing.
        let result = to_result_row(
            &row("Unknown", "CCO", None, None),
            &crate::ConvertedStructure::default(),
            &WikidataLookup::default(),
        );
        assert_eq!(result.status, CurationStatus::Error);
        assert!(
            !result.quickstatements.join("\n").contains("CREATE"),
            "nothing identifiable, so nothing to create: {:?}",
            result.quickstatements
        );
    }

    #[test]
    fn a_row_without_a_doi_is_not_told_it_is_missing_one() {
        // The note is conditional on a DOI being present. Mutation testing
        // found the guard could be dropped, which made every row that
        // has no DOI claim that Wikidata is missing a reference for it.
        let lookup = compound_qid("Q153");

        for doi in [None, Some(""), Some("   ")] {
            let result = to_result_row(&row("ethanol", "CCO", None, doi), &known(), &lookup);
            assert!(
                !result.note.contains("no reference with that DOI"),
                "doi={doi:?} should not produce a missing-reference note: {}",
                result.note
            );
        }

        // With a DOI present and unresolved, the note is correct and the row
        // is marked PendingDependencies with a reference CREATE block.
        let result = to_result_row(
            &row("ethanol", "CCO", None, Some("10.1/x")),
            &known(),
            &lookup,
        );
        assert_eq!(result.status, CurationStatus::PendingDependencies);
        assert!(
            result.note.contains("no reference with that DOI"),
            "a real, unresolved DOI should be reported: {}",
            result.note
        );
        let deps = result.dependency_blocks.join("\n");
        assert!(
            deps.contains("LAST|P31|Q13442814") && deps.contains("LAST|P356|\"10.1/X\""),
            "unresolved DOI must produce a scholarly article dependency block: {deps}"
        );

        let new_with_taxon = WikidataLookup {
            compound: None,
            taxon_qid: Some("Q16521".into()),
            reference_qid: Some("Q100".into()),
            has_occurrence: None,
        };
        let resolved_new = to_result_row(
            &row("ethanol", "CCO", Some("Gentiana lutea"), Some("10.1/x")),
            &known(),
            &new_with_taxon,
        );
        assert!(
            resolved_new
                .quickstatements
                .join("\n")
                .contains("LAST|P703|Q16521|S248|Q100"),
            "new compound with resolved taxon and reference emits LAST|P703: {:?}",
            resolved_new.quickstatements
        );

        let new_with_unresolved_ref = WikidataLookup {
            compound: None,
            taxon_qid: Some("Q16521".into()),
            reference_qid: None,
            has_occurrence: None,
        };
        let pending_new = to_result_row(
            &row("ethanol", "CCO", Some("Gentiana lutea"), Some("10.1/x")),
            &known(),
            &new_with_unresolved_ref,
        );
        assert_eq!(pending_new.status, CurationStatus::PendingDependencies);
        assert!(
            !pending_new.quickstatements.join("\n").contains("P703"),
            "new compound with unresolved DOI must not emit unreferenced P703: {:?}",
            pending_new.quickstatements
        );
    }

    #[test]
    fn creation_statements_carry_both_smiles_and_the_name() {
        // Canonical and isomeric are both written, and for different reasons:
        // canonical drops stereochemistry, isomeric keeps it, and Wikidata
        // holds both. Emitting an empty string here would silently produce a
        // compound with no structure at all.
        let stmts = create_compound_statements("Quercetin", "C1=CC=CC=C1", "C1=CC=CC=C1");
        assert!(
            !stmts.is_empty(),
            "creation statements must not be empty for a row that needs creating"
        );
        assert!(stmts.contains("Quercetin"), "the label is missing: {stmts}");
        assert!(
            stmts.contains("C1=CC=CC=C1"),
            "the structure is missing: {stmts}"
        );
        assert!(
            stmts.contains("P233") && stmts.contains("P2017"),
            "both the canonical (P233) and isomeric (P2017) structure properties \
             are required: {stmts}"
        );
        assert!(
            stmts.contains("P31"),
            "the instance-of property is missing: {stmts}"
        );
    }

    #[test]
    fn creation_statements_keep_both_stereochemistry_variants_distinct() {
        // The same compound, specified and unspecified. They must not collapse
        // to one statement, or the stereochemistry is lost on submission.
        let racemic = create_compound_statements("lactic", "CC(O)C", "CC(O)C");
        let one_isomer = create_compound_statements("lactic", "CC(O)C", "C[C@@H](O)C");
        assert_ne!(
            racemic, one_isomer,
            "a specified and an unspecified structure must produce different statements"
        );
        assert!(
            one_isomer.contains("C[C@@H](O)C"),
            "the isomeric structure is missing: {one_isomer}"
        );
    }

    #[test]
    fn the_shipped_example_still_parses() {
        // The two front-ends read the same file; this is the one in the docs.
        let tsv = "name\tsmiles\ttaxon\tdoi\nQuercetin\tCCO\tGentiana lutea\t10.1/a\n";
        let rows = parse_tabular(tsv).expect("the example parses");
        assert_eq!(rows.len(), 1);
    }
}

mod networked {
    #![allow(clippy::expect_used, clippy::indexing_slicing)]

    use super::super::*;
    use super::fixtures::*;
    use lotus_search::testing::Scripted;

    fn key() -> crate::ConvertedStructure {
        crate::ConvertedStructure {
            inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
            canonical_smiles: Some("CCO".into()),
            ..crate::ConvertedStructure::default()
        }
    }

    fn row() -> CurationInputRow {
        CurationInputRow {
            name: "Quercetin".into(),
            smiles: "CCO".into(),
            taxon: Some("Gentiana lutea".into()),
            doi: Some("10.1/a".into()),
            status: None,
        }
    }

    #[tokio::test]
    async fn a_compound_that_is_already_there_is_reported_as_complete() {
        // Four requests, in the order the row's dependencies are resolved:
        // compound, taxon, reference, then whether the occurrence is there.
        let http = Scripted::new(vec![
            (200, COMPOUND_FOUND),
            (200, TAXON_FOUND),
            (200, REFERENCE_FOUND),
            (200, ASK_TRUE),
        ]);

        let lookup = look_up(&http, &row(), &key())
            .await
            .expect("the lookups succeed");

        assert_eq!(
            lookup.compound.as_ref().map(|c| c.qid.as_str()),
            Some("Q16521")
        );
        assert_eq!(lookup.taxon_qid.as_deref(), Some("Q16521"));
        assert_eq!(lookup.reference_qid.as_deref(), Some("Q100"));
        assert_eq!(lookup.has_occurrence, Some(true));

        let result = to_result_row(&row(), &key(), &lookup);
        assert_eq!(result.status, CurationStatus::ExistingComplete);
        assert!(
            result.quickstatements.is_empty(),
            "{:?}",
            result.quickstatements
        );
    }

    #[tokio::test]
    async fn a_missing_occurrence_is_the_only_thing_written() {
        let http = Scripted::new(vec![
            (200, COMPOUND_FOUND),
            (200, TAXON_FOUND),
            (200, REFERENCE_FOUND),
            (200, ASK_FALSE),
        ]);

        let lookup = look_up(&http, &row(), &key())
            .await
            .expect("the lookups succeed");
        let result = to_result_row(&row(), &key(), &lookup);

        assert_eq!(result.status, CurationStatus::ExistingNeedsUpdates);
        assert_eq!(result.quickstatements.len(), 1, "one statement, not four");
        assert!(
            result.quickstatements[0].contains("Q16521|P703|Q16521|S248|Q100"),
            "{:?}",
            result.quickstatements
        );
        assert!(
            !result.quickstatements[0].contains("CREATE"),
            "an existing compound must not emit CREATE: {:?}",
            result.quickstatements
        );
    }

    #[tokio::test]
    async fn a_compound_that_is_not_there_is_never_looked_up_for_an_occurrence() {
        // Nothing is there to hang an occurrence on, so the fourth request
        // never happens. Asserting the call count is what catches a query that
        // would run `ASK` against an unbound QID and get an error instead.
        let http = Scripted::new(vec![
            (200, NOTHING_FOUND),
            (200, TAXON_FOUND),
            (200, REFERENCE_FOUND),
        ]);

        let lookup = look_up(&http, &row(), &key())
            .await
            .expect("the lookups succeed");

        assert!(lookup.compound.is_none());
        assert_eq!(lookup.has_occurrence, None, "not asked, not answered");
        assert_eq!(
            http.call_count(),
            3,
            "no occurrence query for a missing compound"
        );
        assert_eq!(
            to_result_row(&row(), &key(), &lookup).status,
            CurationStatus::NewCompound
        );
    }

    #[tokio::test]
    async fn the_compound_is_matched_on_the_inchikey_and_nothing_else() {
        let http = Scripted::new(vec![(200, NOTHING_FOUND)]);
        let _ = look_up(&http, &row(), &key()).await;

        let asked = http.queries();
        let compound_query = &asked[0];
        assert!(compound_query.contains("wdt:P235"), "{compound_query}");
        assert!(
            compound_query.contains("LFQSCWFLJHTTHZ-UHFFFAOYSA-N"),
            "{compound_query}"
        );
        // The SMILES is a distractor: matching on it would call a compound new
        // whenever the row happened to write it in a different valid order.
        assert!(
            !compound_query.contains(r#""CCO""#),
            "must not match on SMILES: {compound_query}"
        );
    }

    #[tokio::test]
    async fn a_genus_is_not_looked_up_at_all() {
        // "Gentiana" matches hundreds of species, so no request is made and the
        // row is reported instead of guessed.
        let mut ambiguous = row();
        ambiguous.taxon = Some("Gentiana".into());
        let http = Scripted::new(vec![(200, COMPOUND_FOUND), (200, REFERENCE_FOUND)]);

        let lookup = look_up(&http, &ambiguous, &key())
            .await
            .expect("the lookups succeed");

        assert_eq!(lookup.taxon_qid, None);
        assert_eq!(http.call_count(), 2, "no taxon query for a genus");
        assert!(
            to_result_row(&ambiguous, &key(), &lookup)
                .note
                .contains("genus"),
        );
    }

    #[tokio::test]
    async fn a_row_with_no_inchikey_is_never_looked_up_as_a_compound() {
        // The honest answer is "cannot tell", and no request can improve on it:
        // nothing about a structure can be identified without a key for it. The
        // taxon and the DOI are independent of the structure, so they are still
        // resolved -- that is information a curator can act on either way.
        let http = Scripted::new(vec![(200, TAXON_FOUND), (200, REFERENCE_FOUND)]);

        let lookup = look_up(&http, &row(), &crate::ConvertedStructure::default())
            .await
            .expect("a row with no key is not a transport error");

        assert!(lookup.compound.is_none());
        let asked = http.queries();
        assert_eq!(asked.len(), 2, "the taxon and the reference only");
        assert!(
            asked.iter().all(|call| !call.contains("P235")),
            "no compound can be asked about without a key: {asked:?}"
        );
        assert_eq!(http.call_count(), 2);

        let result = to_result_row(&row(), &crate::ConvertedStructure::default(), &lookup);
        assert_eq!(result.status, CurationStatus::Error);
        assert!(result.note.contains("no InChIKey"), "{}", result.note);
    }

    #[tokio::test]
    async fn a_transport_failure_is_an_error_rather_than_a_new_compound() {
        // The dangerous failure mode: a network blip reads as "not in Wikidata",
        // and the run writes a duplicate for a compound that has been there for
        // years. Status 0 is a connection that never arrived.
        let http = Scripted::new(vec![(0, "")]);

        let err = look_up(&http, &row(), &key())
            .await
            .expect_err("a dead endpoint is not a lookup result");

        assert!(matches!(err, CurationError::Http(_)), "{err:?}");
        assert!(
            err.is_recoverable(),
            "a retry is exactly the right answer: {err:?}"
        );
    }

    #[tokio::test]
    async fn a_malformed_answer_is_a_parse_error_and_is_not_retried() {
        // The bytes arrived, so another request would be refused the same way.
        let http = Scripted::new(vec![(200, "not json at all")]);

        let err = look_up(&http, &row(), &key())
            .await
            .expect_err("a body that is not SPARQL JSON is not a result");

        assert!(matches!(err, CurationError::Parse(_)), "{err:?}");
        assert!(!err.is_recoverable(), "{err:?}");
    }

    #[tokio::test]
    async fn an_ask_that_is_not_a_boolean_is_a_parse_error() {
        // An `ASK` that answers with a result set is a different query, and
        // reading it as "false" would silently skip a real occurrence.
        let http = Scripted::new(vec![
            (200, COMPOUND_FOUND),
            (200, TAXON_FOUND),
            (200, REFERENCE_FOUND),
            (200, COMPOUND_FOUND),
        ]);

        let err = look_up(&http, &row(), &key())
            .await
            .expect_err("a SELECT is not an answer to an ASK");

        assert!(matches!(err, CurationError::Parse(_)), "{err:?}");
    }

    #[test]
    fn a_binding_that_is_not_a_uri_is_not_read_as_a_qid() {
        // A label where a QID was expected. Reading the label as an item name
        // would write a statement about a nonexistent item.
        let json: serde_json::Value =
            serde_json::from_str(COMPOUND_LABEL_INSTEAD_OF_QID).expect("the fixture parses");
        let bindings = first_bindings(&json).expect("there is a result");
        assert_eq!(binding_qid(bindings, "compound"), None);
    }

    #[tokio::test]
    async fn an_ask_is_read_in_both_shapes_an_endpoint_answers_it_in() {
        // The wrapped form is the SPARQL JSON results format and is what QLever
        // sends; the bare literal is what a mirror sends. Reading only one makes
        // every occurrence check against the other fail to parse, and an
        // unreadable answer is not a "no".
        for (reply, expected) in [
            (ASK_TRUE, true),
            (ASK_TRUE_BARE, true),
            (ASK_FALSE, false),
            (ASK_FALSE_BARE, false),
        ] {
            let http = Scripted::new(vec![(200, reply)]);
            assert_eq!(
                ask(&http, "ASK {}").await.expect("a boolean is a boolean"),
                expected,
                "reply: {reply}"
            );
        }
    }

    #[test]
    fn a_result_with_no_bindings_is_absent_rather_than_empty() {
        // `{"results": {"bindings": []}}` is how an endpoint says "no match",
        // and it must not be read as a match with blank fields.
        let json: serde_json::Value =
            serde_json::from_str(NOTHING_FOUND).expect("the fixture parses");
        assert!(first_bindings(&json).is_none());
    }

    #[test]
    fn the_result_shape_is_read_from_results_bindings() {
        // `results` is an object holding a `bindings` array. Reading it as an
        // array finds nothing, and "nothing found" is the one answer that must
        // never come from a parsing slip.
        let json: serde_json::Value =
            serde_json::from_str(COMPOUND_FOUND).expect("the fixture parses");
        assert!(
            json.get("results")
                .is_some_and(serde_json::Value::is_object)
        );
        assert!(json.get("results").and_then(|r| r.as_array()).is_none());
        assert!(first_bindings(&json).is_some());
    }

    /// A row whose taxon is a genus on its own is not resolved, and the request
    /// is never sent.
    ///
    /// A genus resolves to hundreds of species and picking one would put a wrong
    /// taxon into a `QuickStatement` that a curator is about to submit. The code
    /// says "reported, not guessed"; there was no test saying so, so an arm that
    /// guessed would have looked deliberate.
    #[tokio::test]
    async fn a_genus_on_its_own_is_not_resolved_to_an_arbitrary_species() {
        let genus = CurationInputRow {
            taxon: Some("Gentiana".into()),
            ..row()
        };
        // Only the compound and the reference are expected: no taxon request.
        let http = Scripted::new(vec![(200, COMPOUND_FOUND), (200, REFERENCE_FOUND)]);

        let lookup = look_up(&http, &genus, &key())
            .await
            .expect("the lookups that are made succeed");

        assert_eq!(
            lookup.taxon_qid, None,
            "a genus must not be resolved to a species: that is a data error, not a near miss"
        );
        assert_eq!(
            http.call_count(),
            2,
            "so no taxon request may have been made: {:?}",
            http.raw_bodies()
        );
    }

    /// Open nomenclature (`Gentiana sp.`), bare genera, lower-case names, and
    /// arbitrary trailing words are not looked up or created as taxa.
    #[tokio::test]
    async fn a_taxon_that_is_not_binomial_shaped_is_not_looked_up() {
        for name in [
            "gentiana lutea",     // lower-case genus: not the shape Wikidata stores
            "Gentiana sp.",       // open nomenclature: ambiguous species
            "Gentiana cf. lutea", // provisional identification
            "Homo sapiens extra", // non-author trailing lowercase word
            "Gentiana",           // a genus, covered above
            "  ",
            "",
        ] {
            let taxon = CurationInputRow {
                taxon: Some(name.into()),
                ..row()
            };
            let http = Scripted::new(vec![(200, COMPOUND_FOUND), (200, REFERENCE_FOUND)]);
            let lookup = look_up(&http, &taxon, &key())
                .await
                .expect("the lookups that are made succeed");
            assert_eq!(
                lookup.taxon_qid, None,
                "{name:?} must not resolve to a taxon QID"
            );
            assert_eq!(http.call_count(), 2, "{name:?} must not be looked up");
        }
    }

    #[tokio::test]
    async fn taxon_with_author_citation_or_infraspecific_rank_is_looked_up_and_stripped() {
        for name in [
            "Cortinarius subtortus (Pers.) Fr.",
            "Gentiana lutea subsp. alba",
        ] {
            let mut input = row();
            input.taxon = Some(name.into());
            let http = Scripted::new(vec![
                (200, COMPOUND_FOUND),
                (200, TAXON_FOUND),
                (200, REFERENCE_FOUND),
                (200, ASK_TRUE),
            ]);
            let lookup = look_up(&http, &input, &key())
                .await
                .expect("author-cited and infraspecific taxa look up");
            assert_eq!(lookup.taxon_qid.as_deref(), Some("Q16521"));
            assert_eq!(http.call_count(), 4, "{name:?} triggers a taxon lookup");
        }

        // When an author-cited taxon is absent, its CREATE statement uses the
        // canonical binomial rather than embedding the authority string in P225.
        let mut absent = row();
        absent.taxon = Some("Cortinarius subtortus (Pers.) Fr.".into());
        let deps = taxon_dependency_statements(&absent).join("\n");
        assert!(deps.contains("\"Cortinarius subtortus\""), "{deps}");
        assert!(!deps.contains("(Pers.)"), "{deps}");
    }

    #[test]
    fn to_result_row_notes_missing_doi_only_when_taxon_is_non_empty() {
        let lookup = WikidataLookup {
            compound: None,
            taxon_qid: Some("Q16521".into()),
            reference_qid: Some("Q100".into()),
            has_occurrence: None,
        };

        let ws_row = CurationInputRow {
            taxon: Some("   ".into()),
            doi: None,
            ..row()
        };
        let ws_taxon_no_doi = to_result_row(&ws_row, &key(), &lookup);
        assert!(
            ws_taxon_no_doi.note.is_empty(),
            "whitespace-only taxon without DOI emits no taxon or DOI note: {}",
            ws_taxon_no_doi.note
        );

        let no_doi_row = CurationInputRow { doi: None, ..row() };
        let taxon_no_doi = to_result_row(&no_doi_row, &key(), &lookup);
        assert!(
            taxon_no_doi.note.contains("no DOI provided"),
            "binomial taxon without DOI notes missing reference: {}",
            taxon_no_doi.note
        );

        let taxon_with_doi = to_result_row(&row(), &key(), &lookup);
        assert!(
            !taxon_with_doi.note.contains("no DOI provided"),
            "binomial taxon with DOI must not warn about missing DOI: {}",
            taxon_with_doi.note
        );
    }

    /// A compound that comes back without a QID is a parse failure, not an
    /// absent compound.
    ///
    /// The distinction decides what the row says to a curator. "Wikidata does not
    /// know this compound" invites creating it, and creating a compound that
    /// already exists is the one mistake this command exists to prevent.
    #[tokio::test]
    async fn a_compound_row_without_a_qid_is_a_parse_error_not_an_absent_compound() {
        let no_qid = r#"{"head":{},"results":{"bindings":[{"compound":{"type":"uri","value":""},"canonical":{"type":"literal","value":"CCO"}}]}}"#;
        let http = Scripted::new(vec![(200, no_qid)]);

        let error = look_up(&http, &row(), &key())
            .await
            .expect_err("a binding with no QID cannot be a compound");
        assert!(
            matches!(&error, crate::CurationError::Parse(message) if message.contains("QID")),
            "expected a parse error naming the missing field, got {error:?}"
        );
    }

    /// An empty `SELECT` binding list resolves to `lookup.compound == None`,
    /// whereas a transport failure or malformed/empty HTTP body returns
    /// `Err(CurationError::Http(_))` rather than `NewCompound`.
    #[tokio::test]
    async fn empty_bindings_means_absent_compound_while_transport_failure_errors() {
        let absent_http = Scripted::new(vec![
            (200, NOTHING_FOUND),
            (200, TAXON_FOUND),
            (200, REFERENCE_FOUND),
        ]);
        let lookup = look_up(&absent_http, &row(), &key())
            .await
            .expect("valid empty SPARQL JSON succeeds with absent compound");
        assert!(lookup.compound.is_none());

        let failed_http = Scripted::new(vec![(502, "bad gateway")]);
        let error = look_up(&failed_http, &row(), &key())
            .await
            .expect_err("a 502 transport failure must error rather than report an absent compound");
        assert!(
            matches!(&error, crate::CurationError::Http(_)),
            "expected Http error, got {error:?}"
        );
    }

    /// An unknown converted structure (`!converted.is_known()`) never produces
    /// `CREATE` statements and maps to `CurationStatus::Error`.
    #[test]
    fn an_unknown_structure_never_produces_creation_statements() {
        let unknown = crate::ConvertedStructure::default();
        let result = to_result_row(&row(), &unknown, &crate::WikidataLookup::default());
        assert_eq!(result.status, CurationStatus::Error);
        assert!(
            !result.quickstatements.join("\n").contains("CREATE"),
            "an unknown structure must never emit CREATE statements: {:?}",
            result.quickstatements
        );
    }

    #[test]
    fn status_revised_suppresses_create_and_marks_manual_review() {
        let mut revised = row();
        revised.status = Some("Revised".into());

        // Missing compound in Wikidata: must NOT emit CREATE or report NewCompound.
        let missing_lookup = crate::WikidataLookup::default();
        let result = to_result_row(&revised, &key(), &missing_lookup);
        assert_eq!(result.status, CurationStatus::ExistingNeedsUpdates);
        assert!(result.note.contains("status=revised"), "{}", result.note);
        assert!(
            result.dependency_blocks.is_empty(),
            "status=revised must suppress dependency CREATE blocks: {:?}",
            result.dependency_blocks
        );
        assert_eq!(result.quickstatements.len(), 1);
        assert!(
            !result.quickstatements[0].contains("CREATE"),
            "{:?}",
            result.quickstatements
        );
        assert!(
            result.quickstatements[0].contains("status=revised"),
            "{:?}",
            result.quickstatements
        );

        // Existing compound in Wikidata: still suppresses automatic statements.
        let existing_lookup = crate::WikidataLookup {
            compound: Some(crate::WikidataCompound {
                qid: "Q1".into(),
                canonical_smiles: Some("CCO".into()),
                ..crate::WikidataCompound::default()
            }),
            taxon_qid: Some("Q16521".into()),
            reference_qid: Some("Q100".into()),
            has_occurrence: Some(false),
        };
        let existing_res = to_result_row(&revised, &key(), &existing_lookup);
        assert_eq!(existing_res.status, CurationStatus::ExistingNeedsUpdates);
        assert_eq!(
            existing_res.quickstatements.len(),
            1,
            "expected single revised line"
        );
        assert!(
            existing_res.quickstatements[0].starts_with("## "),
            "revised note must be a comment"
        );
    }

    #[test]
    fn inchikey_statement_collapses_pipes_and_newlines() {
        let line = crate::qs_inchikey_statement("LAST", "ABC|DEF\nGHI");
        assert!(
            line.contains(r#""ABC DEF GHI""#),
            "InChIKey QuickStatement must collapse pipes/newlines: {line}"
        );
    }

    #[tokio::test]
    async fn lookup_rejects_malformed_taxon_and_reference_qids() {
        let bad_taxon = r#"{"results":{"bindings":[{"taxon":{"value":"not-a-uri"}}]}}"#;
        let http = Scripted::new(vec![(200, NOTHING_FOUND), (200, bad_taxon)]);
        let err = look_up(&http, &row(), &key())
            .await
            .expect_err("malformed taxon URI must return Parse error");
        assert!(matches!(err, CurationError::Parse(_)), "{err:?}");

        let bad_ref = r#"{"results":{"bindings":[{"ref":{"value":"not-a-uri"}}]}}"#;
        let http_ref = Scripted::new(vec![
            (200, NOTHING_FOUND),
            (200, TAXON_FOUND),
            (200, bad_ref),
        ]);
        let err_ref = look_up(&http_ref, &row(), &key())
            .await
            .expect_err("malformed reference URI must return Parse error");
        assert!(matches!(err_ref, CurationError::Parse(_)), "{err_ref:?}");
    }

    #[tokio::test]
    async fn check_live_canonicalizes_taxon_with_author_citation() {
        let input = CurationInputRow {
            name: "Gentiopicroside".into(),
            smiles: "CCO".into(),
            taxon: Some("Gentiana lutea L.".into()),
            doi: None,
            status: None,
        };
        let converted = crate::ConvertedStructure::default();
        let mut lookup = WikidataLookup::default();
        let http = Scripted::new(vec![(200, r#"{"query":{"search":[{"title":"Q131841"}]}}"#)]);
        let _ = check_live(&http, &input, &converted, &mut lookup).await;
        let seen = http.endpoints();
        assert_eq!(seen.len(), 1, "expected one live taxon lookup");
        let url = &seen[0];
        assert!(
            url.contains("Gentiana%20lutea") && !url.contains("%20L."),
            "author citation must be stripped before live P225 lookup: {url}"
        );
        assert_eq!(lookup.taxon_qid.as_deref(), Some("Q131841"));
    }

    #[tokio::test]
    async fn look_up_filters_non_finite_and_non_positive_compound_masses() {
        let input = CurationInputRow {
            name: "Quercetin".into(),
            smiles: "CCO".into(),
            taxon: None,
            doi: None,
            status: None,
        };
        let converted = crate::ConvertedStructure {
            inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
            canonical_smiles: Some("CCO".into()),
            ..crate::ConvertedStructure::default()
        };
        for bad_mass in ["NaN", "INF", "0", "-5.0"] {
            let body = format!(
                r#"{{"results":{{"bindings":[{{"compound":{{"value":"http://www.wikidata.org/entity/Q1"}},"mass":{{"value":"{bad_mass}"}}}}]}}}}"#
            );
            let http = Scripted::new(vec![(200, body.as_str())]);
            let found = look_up(&http, &input, &converted)
                .await
                .expect("lookup succeeds");
            assert_eq!(
                found.compound.expect("compound").mass,
                None,
                "bad mass {bad_mass:?} must be dropped"
            );
        }
        let good_body = r#"{"results":{"bindings":[{"compound":{"value":"http://www.wikidata.org/entity/Q1"},"mass":{"value":"302.04"}}]}}"#;
        let http = Scripted::new(vec![(200, good_body)]);
        let found = look_up(&http, &input, &converted)
            .await
            .expect("lookup succeeds");
        assert_eq!(found.compound.expect("compound").mass, Some(302.04));
    }
}
