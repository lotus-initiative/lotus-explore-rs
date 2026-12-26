// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for the curation pipeline, kept in their own file.
//!
//! Asserts the exact `QuickStatements` lines a row produces: a wrong property or
//! missing reference QID is a wrong edit to Wikidata and nothing downstream
//! would notice. The two mock repositories differ only in whether Wikidata
//! already records the occurrence.

// Test code: a failing assertion is how it reports.
#![allow(clippy::panic)]

use super::*;
use crate::features::curation::repositories::{BoxedFuture, ResolveTaxonResult};
use futures::executor::block_on;
use lotus_curation::{
    CurationError, CurationInputRow, CurationStatus, DependencyResolution, WikidataCompound,
};
use std::collections::HashMap as Map;
use std::collections::HashSet;

/// The backing values a `Row` borrows, so a test can keep them alive.
struct Fixture {
    input: CurationInputRow,
    structure: Converted,
}

impl Fixture {
    /// A structure as `RDKit` would have returned it, so the statement
    /// builders can be exercised without the toolkit.
    fn new() -> Self {
        Self {
            input: CurationInputRow {
                name: "ethanol".to_owned(),
                smiles: "CCO".to_owned(),
                taxon: None,
                doi: None,
                status: None,
            },
            structure: Converted {
                canonical_smiles: "CCO".to_owned(),
                isomeric_smiles: "C[C@H](O)C".to_owned(),
                inchikey: "LFQSCWFLJHTTHZ-UHFFFAOYSA-N".to_owned(),
                inchi: "InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3".to_owned(),
                formula: Some("C2H6O".to_owned()),
            },
        }
    }

    fn row(&self, dependencies: Option<DependencyResolution>) -> Row<'_> {
        Row {
            locale: Locale::En,
            input: &self.input,
            structure: &self.structure,
            doi: None,
            dependencies,
        }
    }

    fn row_with_doi<'a>(
        &'a self,
        taxon: Option<&'a str>,
        reference: Option<&'a str>,
        doi: Option<&'a str>,
    ) -> Row<'a> {
        Row {
            locale: Locale::En,
            input: &self.input,
            structure: &self.structure,
            doi,
            dependencies: Some(DependencyResolution {
                taxon_qid: taxon.map(str::to_owned),
                reference_qid: reference.map(str::to_owned),
                dependency_blocks: Vec::new(),
                pending_messages: Vec::new(),
                notes: Vec::new(),
            }),
        }
    }

    /// An item Wikidata has, missing every field the row could fill.
    fn bare_item() -> WikidataCompound {
        WikidataCompound {
            qid: "Q1503".to_owned(),
            canonical_smiles: None,
            isomeric_smiles: None,
            inchi: None,
            formula: None,
            mass: None,
        }
    }
}

#[test]
fn every_missing_field_gets_a_statement_and_nothing_else_does() {
    let fixture = Fixture::new();
    let (lines, changes) =
        missing_statements(&fixture.row(None), &Fixture::bare_item(), Some(180.16));

    let inferred = &QS_REF_INFERRED_FROM_SMILES;
    assert_eq!(changes, 5, "five fields were missing");
    assert_eq!(
        lines,
        vec![
            // P233 cites Q123282952, not the plain inferred-from-SMILES
            // reference, because it was inferred from the isomeric form.
            "Q1503|P233|\"CCO\"|S887|Q123282952".to_owned(),
            format!("Q1503|P234|\"{}\"|S887|{inferred}", fixture.structure.inchi),
            format!("Q1503|P274|\"C2H6O\"|S887|{inferred}"),
            format!("Q1503|P2067|+180.160000U483261|S887|{inferred}"),
            "Q1503|P2017|\"C[C@H](O)C\"".to_owned(),
        ],
        "identity first, then mass, then stereochemistry"
    );
}

#[test]
fn a_field_wikidata_already_has_is_not_re_offered() {
    let fixture = Fixture::new();
    let mut complete = Fixture::bare_item();
    complete.canonical_smiles = Some("CCO".to_owned());
    complete.isomeric_smiles = Some("C[C@H](O)C".to_owned());
    complete.inchi = Some(fixture.structure.inchi.clone());
    complete.formula = Some("C2H6O".to_owned());
    complete.mass = Some(180.16);

    let (lines, changes) = missing_statements(&fixture.row(None), &complete, Some(180.16));

    assert_eq!(changes, 0, "nothing is missing, so nothing is written");
    assert!(lines.is_empty(), "got {lines:?}");
}

#[test]
fn a_mass_wikidata_already_records_is_not_overwritten() {
    // The toolkit still reports a mass, and it must not replace Wikidata's.
    let fixture = Fixture::new();
    let mut item = Fixture::bare_item();
    item.mass = Some(180.16);
    item.formula = Some("C2H6O".to_owned());

    let (lines, _) = missing_statements(&fixture.row(None), &item, Some(1.0));

    assert!(
        !lines.iter().any(|line| line.starts_with("Q1503|P2067")),
        "got {lines:?}"
    );
}

#[test]
fn a_row_naming_no_taxon_has_no_dependencies() {
    let fixture = Fixture::new();
    let row = fixture.row(None);
    assert_eq!(pending_messages(&row).len(), 0, "expected no entries");
    assert_eq!(row.dependency_blocks().len(), 0, "expected no entries");
}

#[test]
fn an_unresolved_taxon_puts_the_row_in_pending() {
    let fixture = Fixture::new();
    let row = fixture.row(Some(DependencyResolution {
        taxon_qid: None,
        reference_qid: None,
        dependency_blocks: vec!["CREATE".to_owned()],
        pending_messages: vec!["taxon not found".to_owned()],
        notes: Vec::new(),
    }));

    let (status, note) = row.pending_outcome();

    assert_eq!(status, CurationStatus::PendingDependencies);
    assert!(
        note.contains("taxon not found"),
        "the curator has to be told which taxon: {note}"
    );
}

/// A repository that has no occurrence recorded, so the statement is offered.
struct NotRecorded;

/// A repository that has the occurrence already, so it is not offered again.
struct AlreadyRecorded;

macro_rules! repository_answering {
    ($name:ident, $occurrence:literal) => {
        impl CurationKnowledgeRepository for $name {
            fn resolve_or_create_taxon(
                &self,
                _name: &str,
                _pre_resolved_qid: Option<&str>,
            ) -> BoxedFuture<'_, ResolveTaxonResult> {
                Box::pin(async { Ok((None, Vec::new())) })
            }
            fn compound_has_taxon_with_ref(
                &self,
                _compound: &str,
                _taxon: &str,
                _reference: &str,
            ) -> BoxedFuture<'_, Result<bool, CurationError>> {
                Box::pin(async { Ok($occurrence) })
            }
            fn compound_has_taxon(
                &self,
                _compound: &str,
                _taxon: &str,
            ) -> BoxedFuture<'_, Result<bool, CurationError>> {
                Box::pin(async { Ok($occurrence) })
            }
            fn resolve_taxon_qids_batch(
                &self,
                _names: &[String],
            ) -> BoxedFuture<'_, Result<Map<String, String>, CurationError>> {
                Box::pin(async { Ok(Map::new()) })
            }
            fn resolve_reference_qids_batch(
                &self,
                _dois: &[String],
            ) -> BoxedFuture<'_, Result<Map<String, String>, CurationError>> {
                Box::pin(async { Ok(Map::new()) })
            }

            // The three batch items. A test that curates one row never asks them,
            // so they answer empty rather than pretending to have queried.
            fn fetch_compounds_by_inchikeys(
                &self,
                _keys: &[String],
            ) -> BoxedFuture<'_, Result<HashMap<String, WikidataCompound>, CurationError>> {
                Box::pin(async { Ok(HashMap::new()) })
            }
            fn existing_occurrences(
                &self,
                _pairs: &[(String, String)],
            ) -> BoxedFuture<'_, Result<HashSet<(String, String)>, CurationError>> {
                Box::pin(async { Ok(HashSet::new()) })
            }
            fn existing_occurrences_with_ref(
                &self,
                _triples: &[(String, String, String)],
            ) -> BoxedFuture<'_, Result<HashSet<(String, String, String)>, CurationError>> {
                Box::pin(async { Ok(HashSet::new()) })
            }

            fn live_items(
                &self,
                _property: &str,
                _value: &str,
            ) -> BoxedFuture<'_, lotus_curation::LiveAnswer> {
                Box::pin(async { lotus_curation::LiveAnswer::Absent })
            }
        }
    };
}
repository_answering!(NotRecorded, false);
repository_answering!(AlreadyRecorded, true);

/// The `P703` statement `row` would produce, with repository `repo` deciding
/// whether the occurrence is already there.
fn occurrence_for<R: CurationKnowledgeRepository>(row: &Row<'_>, repo: &R) -> Option<String> {
    let mut item = Fixture::bare_item();
    item.mass = Some(180.16);
    item.formula = Some("C2H6O".to_owned());
    block_on(occurrence_statement(
        row,
        &item,
        repo,
        &Mutex::new(OccurrenceAskCache::default()),
    ))
    .unwrap_or_else(|e| panic!("the repository answered: {e}"))
}

#[test]
fn an_occurrence_wikidata_does_not_have_is_offered() {
    let fixture = Fixture::new();
    let row = fixture.row_with_doi(Some("Q16521"), None, None);

    assert_eq!(
        occurrence_for(&row, &NotRecorded).as_deref(),
        Some("Q1503|P703|Q16521")
    );
}

#[test]
fn an_occurrence_wikidata_already_has_is_not_offered_again() {
    let fixture = Fixture::new();
    let row = fixture.row_with_doi(Some("Q16521"), None, None);

    assert_eq!(
        occurrence_for(&row, &AlreadyRecorded),
        None,
        "re-adding it would be a no-op edit"
    );
}

#[test]
fn an_occurrence_is_qualified_when_a_reference_resolved() {
    let fixture = Fixture::new();
    let row = fixture.row_with_doi(Some("Q16521"), Some("Q1234"), Some("10.1/x"));

    assert_eq!(
        occurrence_for(&row, &NotRecorded).as_deref(),
        Some("Q1503|P703|Q16521|S248|Q1234")
    );
}

#[test]
fn an_occurrence_waits_for_its_reference_item() {
    // A DOI with no item yet: the reference's own statements go in the
    // dependency block, and P703 is submitted on the next pass.
    let fixture = Fixture::new();
    let row = fixture.row_with_doi(Some("Q16521"), None, Some("10.1/x"));

    assert_eq!(occurrence_for(&row, &NotRecorded), None);
}

#[test]
fn an_unresolved_taxon_defers_occurrence_statement() {
    let fixture = Fixture::new();
    let row = fixture.row_with_doi(None, None, None);

    assert_eq!(
        occurrence_for(&row, &NotRecorded),
        None,
        "unresolved taxon defers P703 cleanly instead of emitting [NEW_TAXON_QID]"
    );
}

#[test]
fn pre_resolved_reference_is_used_without_fallback_creation() {
    let (qid, lines) = block_on(resolve_or_create_reference("10.1000/XYZ", Some("Q999")));
    assert_eq!(qid.as_deref(), Some("Q999"));
    assert!(lines.is_empty(), "got {lines:?}");
}

#[test]
fn missing_doi_appends_warning_only_when_taxon_is_present_and_doi_is_absent() {
    let fixture = Fixture::new();
    let expected_warn = curation_note_missing_doi(Locale::En);
    assert_ne!(expected_warn, "");
    assert_ne!(expected_warn, curation_note_missing_doi(Locale::Fr));
    assert_ne!(expected_warn, curation_note_missing_doi(Locale::De));
    assert_ne!(expected_warn, curation_note_missing_doi(Locale::It));

    let no_taxon = fixture.row(None);
    let (_st, no_taxon_note) = no_taxon.pending_outcome();
    assert!(
        !no_taxon_note.contains(expected_warn),
        "compound-only row needs no DOI warning: {no_taxon_note}"
    );

    let with_doi = fixture.row_with_doi(Some("Q16521"), Some("Q1234"), Some("10.1/x"));
    let (_st, with_doi_note) = with_doi.pending_outcome();
    assert!(
        !with_doi_note.contains(expected_warn),
        "row with DOI needs no missing-DOI warning: {with_doi_note}"
    );

    let without_doi = fixture.row_with_doi(Some("Q16521"), None, None);
    let (st_new, without_doi_note) = without_doi.pending_outcome();
    assert_eq!(st_new, CurationStatus::NewCompound);
    assert!(
        without_doi_note.contains(expected_warn),
        "new compound with taxon and no DOI must warn: {without_doi_note}"
    );

    let complete_existing = WikidataCompound {
        qid: "Q1503".to_owned(),
        canonical_smiles: Some(fixture.structure.canonical_smiles.clone()),
        isomeric_smiles: Some(fixture.structure.isomeric_smiles.clone()),
        inchi: Some(fixture.structure.inchi.clone()),
        formula: fixture.structure.formula.clone(),
        mass: Some(180.16),
    };
    let Ok(updated_no_doi) = block_on(update_existing(
        &without_doi,
        &complete_existing,
        &NotRecorded,
        &Mutex::new(OccurrenceAskCache::default()),
    )) else {
        panic!("update_existing unexpectedly failed");
    };
    assert_eq!(updated_no_doi.status, CurationStatus::ExistingNeedsUpdates);
    assert!(
        updated_no_doi.note.contains(expected_warn),
        "existing item update with taxon and no DOI must warn: {}",
        updated_no_doi.note
    );

    let Ok(updated_with_doi) = block_on(update_existing(
        &with_doi,
        &complete_existing,
        &AlreadyRecorded,
        &Mutex::new(OccurrenceAskCache::default()),
    )) else {
        panic!("update_existing unexpectedly failed");
    };
    assert_eq!(updated_with_doi.status, CurationStatus::ExistingComplete);
    assert!(
        !updated_with_doi.note.contains(expected_warn),
        "row with DOI must not warn in update_existing: {}",
        updated_with_doi.note
    );
}

#[test]
fn revised_row_suppresses_create_and_occurrence_statements_in_web_enrichment() {
    let mut fixture = Fixture::new();
    fixture.input.taxon = Some("Salvia rosmarinus".to_owned());
    fixture.input.doi = Some("10.1000/revised".to_owned());
    fixture.input.status = Some("revised".to_owned());
    assert!(is_revised_row(&fixture.input));

    let novel = revised_result_row(Locale::En, &fixture.input, &fixture.structure, None);
    assert_eq!(novel.status, CurationStatus::ExistingNeedsUpdates);
    assert_eq!(novel.wikidata_qid, None);
    assert_eq!(novel.dependency_blocks, Vec::<String>::new());
    assert_eq!(novel.quickstatements.len(), 1);
    let qs = novel.quickstatements.join("\n");
    assert!(!qs.contains("CREATE"), "must not CREATE on revised: {qs}");
    assert!(!qs.contains("P703"), "must not emit P703 on revised: {qs}");
    assert!(qs.contains("status=revised"), "{qs}");
    assert!(novel.note.contains("status=revised"), "{}", novel.note);

    let existing = revised_result_row(
        Locale::Fr,
        &fixture.input,
        &fixture.structure,
        Some(Fixture::bare_item()),
    );
    assert_eq!(existing.wikidata_qid.as_deref(), Some("Q1503"));
    assert_ne!(existing.note, novel.note);
}

#[test]
fn compound_only_row_without_taxon_emits_no_p703_placeholder() {
    let fixture = Fixture::new();
    let compound_only = fixture.row(None);
    assert_eq!(
        occurrence_for(&compound_only, &NotRecorded),
        None,
        "compound-only existing row must not emit P703|[NEW_TAXON_QID]"
    );

    let created = build_new_compound_row(
        &compound_only,
        lotus_curation::MassResolution {
            exact_mass: Some(180.16),
            warning: None,
        },
        false,
    );
    let joined = created.quickstatements.join("\n");
    assert!(
        !joined.contains("P703") && !joined.contains("NEW_TAXON_QID"),
        "compound-only new row must not emit P703|[NEW_TAXON_QID]: {joined}"
    );
}

struct FailingRepo;

impl CurationKnowledgeRepository for FailingRepo {
    fn resolve_or_create_taxon(
        &self,
        _name: &str,
        _pre_resolved_qid: Option<&str>,
    ) -> BoxedFuture<'_, ResolveTaxonResult> {
        Box::pin(async { Err(CurationError::Http("wdqs timeout".to_owned())) })
    }

    fn compound_has_taxon_with_ref(
        &self,
        _compound: &str,
        _taxon: &str,
        _reference: &str,
    ) -> BoxedFuture<'_, Result<bool, CurationError>> {
        Box::pin(async { Err(CurationError::Http("wdqs timeout".to_owned())) })
    }

    fn compound_has_taxon(
        &self,
        _compound: &str,
        _taxon: &str,
    ) -> BoxedFuture<'_, Result<bool, CurationError>> {
        Box::pin(async { Err(CurationError::Http("wdqs timeout".to_owned())) })
    }

    fn resolve_taxon_qids_batch(
        &self,
        _names: &[String],
    ) -> BoxedFuture<'_, Result<Map<String, String>, CurationError>> {
        Box::pin(async { Ok(Map::new()) })
    }

    fn resolve_reference_qids_batch(
        &self,
        _dois: &[String],
    ) -> BoxedFuture<'_, Result<Map<String, String>, CurationError>> {
        Box::pin(async { Ok(Map::new()) })
    }

    fn fetch_compounds_by_inchikeys(
        &self,
        _keys: &[String],
    ) -> BoxedFuture<'_, Result<HashMap<String, WikidataCompound>, CurationError>> {
        Box::pin(async { Ok(HashMap::new()) })
    }

    fn existing_occurrences(
        &self,
        _pairs: &[(String, String)],
    ) -> BoxedFuture<'_, Result<HashSet<(String, String)>, CurationError>> {
        Box::pin(async { Ok(HashSet::new()) })
    }

    fn existing_occurrences_with_ref(
        &self,
        _triples: &[(String, String, String)],
    ) -> BoxedFuture<'_, Result<HashSet<(String, String, String)>, CurationError>> {
        Box::pin(async { Ok(HashSet::new()) })
    }

    fn live_items(
        &self,
        _property: &str,
        _value: &str,
    ) -> BoxedFuture<'_, lotus_curation::LiveAnswer> {
        Box::pin(async { lotus_curation::LiveAnswer::Absent })
    }
}

#[test]
fn dependency_and_occurrence_errors_propagate_and_mass_warning_is_preserved() {
    let mut fixture = Fixture::new();
    fixture.input.taxon = Some("Gentiana lutea".to_owned());
    let empty_map = Map::new();

    let dep_err = block_on(resolve_row_dependencies(
        Locale::En,
        &fixture.input,
        None,
        &FailingRepo,
        &empty_map,
        &empty_map,
    ));
    assert!(
        matches!(dep_err, Err(CurationError::Http(_))),
        "taxon lookup network failure must propagate: {dep_err:?}"
    );

    let row = fixture.row_with_doi(Some("Q16521"), None, None);
    let cache = Mutex::new(OccurrenceAskCache::default());
    let occ_err = block_on(occurrence_statement(
        &row,
        &Fixture::bare_item(),
        &FailingRepo,
        &cache,
    ));
    assert!(
        matches!(occ_err, Err(CurationError::Http(_))),
        "occurrence ASK failure must propagate: {occ_err:?}"
    );

    let created = build_new_compound_row(
        &fixture.row(None),
        lotus_curation::MassResolution {
            exact_mass: None,
            warning: Some("Mass unavailable - kekulize error".to_owned()),
        },
        true,
    );
    assert_eq!(
        created.mass_warning.as_deref(),
        Some("Mass unavailable - kekulize error"),
        "mass resolution warning must survive new-compound row construction"
    );
}

/// A repository whose index knows the taxon but not the reference, while live
/// Wikidata already has the reference.
struct ReferenceOnlyLive;

impl CurationKnowledgeRepository for ReferenceOnlyLive {
    fn resolve_or_create_taxon(
        &self,
        _name: &str,
        _pre_resolved_qid: Option<&str>,
    ) -> BoxedFuture<'_, ResolveTaxonResult> {
        Box::pin(async { Ok((Some("Q16521".to_owned()), Vec::new())) })
    }
    fn compound_has_taxon_with_ref(
        &self,
        _compound: &str,
        _taxon: &str,
        _reference: &str,
    ) -> BoxedFuture<'_, Result<bool, CurationError>> {
        Box::pin(async { Ok(false) })
    }
    fn compound_has_taxon(
        &self,
        _compound: &str,
        _taxon: &str,
    ) -> BoxedFuture<'_, Result<bool, CurationError>> {
        Box::pin(async { Ok(false) })
    }
    fn resolve_taxon_qids_batch(
        &self,
        _names: &[String],
    ) -> BoxedFuture<'_, Result<HashMap<String, String>, CurationError>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
    fn resolve_reference_qids_batch(
        &self,
        _dois: &[String],
    ) -> BoxedFuture<'_, Result<HashMap<String, String>, CurationError>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
    fn fetch_compounds_by_inchikeys(
        &self,
        _keys: &[String],
    ) -> BoxedFuture<'_, Result<HashMap<String, WikidataCompound>, CurationError>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
    fn existing_occurrences(
        &self,
        _pairs: &[(String, String)],
    ) -> BoxedFuture<'_, Result<HashSet<(String, String)>, CurationError>> {
        Box::pin(async { Ok(HashSet::new()) })
    }
    fn existing_occurrences_with_ref(
        &self,
        _triples: &[(String, String, String)],
    ) -> BoxedFuture<'_, Result<HashSet<(String, String, String)>, CurationError>> {
        Box::pin(async { Ok(HashSet::new()) })
    }
    fn live_items(
        &self,
        property: &str,
        _value: &str,
    ) -> BoxedFuture<'_, lotus_curation::LiveAnswer> {
        let answer = if property == lotus_curation::property::DOI {
            lotus_curation::LiveAnswer::Present(vec!["Q77".to_owned()])
        } else {
            lotus_curation::LiveAnswer::Absent
        };
        Box::pin(async move { answer })
    }
}

#[test]
fn a_reference_live_wikidata_already_has_is_linked_not_created() {
    let mut fixture = Fixture::new();
    fixture.input.taxon = Some("Gentiana lutea".to_owned());
    let empty_map = Map::new();

    let resolution = block_on(resolve_row_dependencies(
        Locale::En,
        &fixture.input,
        Some("10.1000/XYZ"),
        &ReferenceOnlyLive,
        &empty_map,
        &empty_map,
    ));
    let Ok(Some(resolution)) = resolution else {
        unreachable!("the dependencies resolve and the row names a taxon: {resolution:?}");
    };

    assert_eq!(resolution.reference_qid.as_deref(), Some("Q77"));
    assert!(
        resolution.dependency_blocks.is_empty(),
        "{:?}",
        resolution.dependency_blocks
    );
}

/// Repository with configurable SPARQL-index taxon outcome and live-Wikidata answers.
struct LiveRepo {
    index_taxon: Option<&'static str>,
    live_taxon: lotus_curation::LiveAnswer,
    live_doi: lotus_curation::LiveAnswer,
}

impl CurationKnowledgeRepository for LiveRepo {
    fn resolve_or_create_taxon(
        &self,
        _name: &str,
        _pre_resolved_qid: Option<&str>,
    ) -> BoxedFuture<'_, ResolveTaxonResult> {
        let out = self.index_taxon.map_or_else(
            || (None, vec!["CREATE".to_owned()]),
            |qid| (Some(qid.to_owned()), Vec::new()),
        );
        Box::pin(async move { Ok(out) })
    }
    fn compound_has_taxon_with_ref(
        &self,
        _compound: &str,
        _taxon: &str,
        _reference: &str,
    ) -> BoxedFuture<'_, Result<bool, CurationError>> {
        Box::pin(async { Ok(false) })
    }
    fn compound_has_taxon(
        &self,
        _compound: &str,
        _taxon: &str,
    ) -> BoxedFuture<'_, Result<bool, CurationError>> {
        Box::pin(async { Ok(false) })
    }
    fn resolve_taxon_qids_batch(
        &self,
        _names: &[String],
    ) -> BoxedFuture<'_, Result<HashMap<String, String>, CurationError>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
    fn resolve_reference_qids_batch(
        &self,
        _dois: &[String],
    ) -> BoxedFuture<'_, Result<HashMap<String, String>, CurationError>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
    fn fetch_compounds_by_inchikeys(
        &self,
        _keys: &[String],
    ) -> BoxedFuture<'_, Result<HashMap<String, WikidataCompound>, CurationError>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
    fn existing_occurrences(
        &self,
        _pairs: &[(String, String)],
    ) -> BoxedFuture<'_, Result<HashSet<(String, String)>, CurationError>> {
        Box::pin(async { Ok(HashSet::new()) })
    }
    fn existing_occurrences_with_ref(
        &self,
        _triples: &[(String, String, String)],
    ) -> BoxedFuture<'_, Result<HashSet<(String, String, String)>, CurationError>> {
        Box::pin(async { Ok(HashSet::new()) })
    }
    fn live_items(
        &self,
        property: &str,
        _value: &str,
    ) -> BoxedFuture<'_, lotus_curation::LiveAnswer> {
        let answer = if property == lotus_curation::property::SCIENTIFIC_NAME {
            self.live_taxon.clone()
        } else if property == lotus_curation::property::DOI {
            self.live_doi.clone()
        } else {
            lotus_curation::LiveAnswer::Absent
        };
        Box::pin(async move { answer })
    }
}

#[test]
fn a_taxon_found_only_on_live_wikidata_is_linked_without_creating_it() {
    let mut fixture = Fixture::new();
    fixture.input.taxon = Some("Gentiana lutea".to_owned());
    let empty_map = Map::new();
    let repo = LiveRepo {
        index_taxon: None,
        live_taxon: lotus_curation::LiveAnswer::Present(vec!["Q88".to_owned()]),
        live_doi: lotus_curation::LiveAnswer::Absent,
    };

    let resolution = block_on(resolve_row_dependencies(
        Locale::En,
        &fixture.input,
        None,
        &repo,
        &empty_map,
        &empty_map,
    ));
    let Ok(Some(resolution)) = resolution else {
        unreachable!("dependencies resolved: {resolution:?}");
    };
    assert_eq!(resolution.taxon_qid.as_deref(), Some("Q88"));
    assert_eq!(resolution.dependency_blocks, Vec::<String>::new());
    assert_eq!(resolution.notes, Vec::<String>::new());
}

#[test]
fn live_wikidata_warnings_surface_in_result_notes_instead_of_comment_blocks() {
    let mut fixture = Fixture::new();
    fixture.input.taxon = Some("Gentiana lutea".to_owned());
    let empty_map = Map::new();

    // Unreachable live checks keep CREATE blocks without `## live Wikidata` comments,
    // and propagate warnings into result.note for both new and existing compounds.
    let unknown_repo = LiveRepo {
        index_taxon: None,
        live_taxon: lotus_curation::LiveAnswer::Unknown("rate limited".to_owned()),
        live_doi: lotus_curation::LiveAnswer::Unknown("timeout".to_owned()),
    };
    let resolution = block_on(resolve_row_dependencies(
        Locale::En,
        &fixture.input,
        None,
        &unknown_repo,
        &empty_map,
        &empty_map,
    ));
    let Ok(Some(mut resolution)) = resolution else {
        unreachable!("dependencies resolved: {resolution:?}");
    };
    assert_eq!(resolution.dependency_blocks.len(), 1);
    assert!(
        resolution
            .dependency_blocks
            .iter()
            .all(|block| !block.contains("## live Wikidata")),
        "warnings must not be buried in stripped comment lines: {:?}",
        resolution.dependency_blocks
    );

    // Exercise the DOI live-check fallback directly without invoking the WebView citation bridge.
    let mut doi_live = lotus_curation::LiveCheck::default();
    assert_eq!(
        block_on(dependencies::resolve_reference_qid(
            &unknown_repo,
            &empty_map,
            "10.1000/XYZ",
            &mut doi_live,
        )),
        None
    );
    let mut prefetched = Map::new();
    prefetched.insert("10.1000/XYZ".to_owned(), "Q99".to_owned());
    let mut prefetched_live = lotus_curation::LiveCheck::default();
    assert_eq!(
        block_on(dependencies::resolve_reference_qid(
            &unknown_repo,
            &prefetched,
            "10.1000/XYZ",
            &mut prefetched_live,
        ))
        .as_deref(),
        Some("Q99")
    );
    assert_eq!(prefetched_live.notes, Vec::<String>::new());
    resolution.notes.extend(doi_live.notes);
    assert!(
        resolution.notes.iter().any(|n| n.contains("taxon name"))
            && resolution.notes.iter().any(|n| n.contains("DOI")),
        "{:?}",
        resolution.notes
    );

    let row = fixture.row(Some(resolution));
    let created = build_new_compound_row(&row, lotus_curation::MassResolution::default(), false);
    assert!(
        created.note.contains("taxon name") && created.note.contains("DOI"),
        "new compound note must include live warnings: {}",
        created.note
    );

    let cache = Mutex::new(OccurrenceAskCache::default());
    let mut existing = Fixture::bare_item();
    existing.mass = Some(180.16);
    let updated = block_on(update_existing(&row, &existing, &unknown_repo, &cache));
    let Ok(updated) = updated else {
        unreachable!("existing update succeeded: {updated:?}");
    };
    assert!(
        updated.note.contains("taxon name") && updated.note.contains("DOI"),
        "existing compound note must include live warnings: {}",
        updated.note
    );
}

#[test]
fn multiple_live_matches_link_first_qid_and_warn_before_merging() {
    let mut fixture = Fixture::new();
    fixture.input.taxon = Some("Gentiana lutea".to_owned());
    let empty_map = Map::new();

    // Multiple live matches link the first QID and warn the curator to review before merging.
    let multi_repo = LiveRepo {
        index_taxon: None,
        live_taxon: lotus_curation::LiveAnswer::Present(vec!["Q1".to_owned(), "Q2".to_owned()]),
        live_doi: lotus_curation::LiveAnswer::Present(vec!["Q3".to_owned(), "Q4".to_owned()]),
    };
    let multi = block_on(resolve_row_dependencies(
        Locale::En,
        &fixture.input,
        Some("10.1000/XYZ"),
        &multi_repo,
        &empty_map,
        &empty_map,
    ));
    let Ok(Some(multi)) = multi else {
        unreachable!("dependencies resolved: {multi:?}");
    };
    assert_eq!(multi.taxon_qid.as_deref(), Some("Q1"));
    assert_eq!(multi.reference_qid.as_deref(), Some("Q3"));
    assert_eq!(multi.dependency_blocks, Vec::<String>::new());
    assert!(
        multi
            .notes
            .iter()
            .filter(|n| n.contains("review before merging"))
            .count()
            == 2,
        "{:?}",
        multi.notes
    );
    let multi_row = fixture.row(Some(multi));
    let multi_created =
        build_new_compound_row(&multi_row, lotus_curation::MassResolution::default(), false);
    assert!(
        multi_created.note.contains("review before merging"),
        "{}",
        multi_created.note
    );
}

#[test]
fn resolve_row_dependencies_checks_doi_even_without_taxon() {
    let fixture = Fixture::new();
    let mut input = fixture.input;
    input.taxon = None;
    input.doi = Some("10.1000/xyz".to_owned());
    let empty_map = Map::new();
    let repo = LiveRepo {
        index_taxon: None,
        live_taxon: lotus_curation::LiveAnswer::Absent,
        live_doi: lotus_curation::LiveAnswer::Present(vec!["Q77".to_owned()]),
    };

    let resolution = block_on(resolve_row_dependencies(
        Locale::En,
        &input,
        Some("10.1000/XYZ"),
        &repo,
        &empty_map,
        &empty_map,
    ));
    let Ok(Some(resolution)) = resolution else {
        unreachable!("DOI without taxon must still resolve dependencies: {resolution:?}");
    };
    assert_eq!(resolution.taxon_qid, None);
    assert_eq!(resolution.reference_qid.as_deref(), Some("Q77"));
    assert_eq!(resolution.pending_messages, Vec::<String>::new());
}

#[test]
fn append_stereo_warning_preserves_existing_note_and_skips_none() {
    let fixture = Fixture::new();
    let row = fixture.row(None);
    let mut result = build_new_compound_row(&row, lotus_curation::MassResolution::default(), false);
    result.note.clear();

    new_compound::append_stereo_warning(&mut result, None);
    assert_eq!(result.note, "");

    new_compound::append_stereo_warning(&mut result, Some("stereo unavailable"));
    assert_eq!(result.note, "stereo unavailable");

    new_compound::append_stereo_warning(&mut result, Some("second warning"));
    assert_eq!(result.note, "stereo unavailable; second warning");
}
