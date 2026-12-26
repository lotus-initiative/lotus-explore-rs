// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `doi.org` CSL-JSON scholarly-article `QuickStatements` formatting.

#![allow(clippy::expect_used, clippy::indexing_slicing)]

use lotus_search::testing::Scripted;
use serde_json::json;

use super::*;
use crate::{ConvertedStructure, CreationLedger, CurationInputRow, WikidataLookup, to_result_row};

#[test]
fn formats_full_scholarly_article_create_block_and_matches_creation_ledger() {
    let csl = json!({
        "type": "article-journal",
        "title": ["<i>LOTUS</i>  natural\tproducts"],
        "language": "en-US",
        "issued": { "date-parts": [[2022, 5, 26]] },
        "ISSN": ["2050-084X", "9999-9999"],
        "volume": "11",
        "issue": 1,
        "page": "e70780--e70785",
        "PMID": "pmid:35616148",
        "PMCID": "PMC9135406",
        "author": [
            {
                "given": "Adriano",
                "family": "Rutz",
                "ORCID": "https://orcid.org/0000-0003-0443-9902"
            },
            {
                "given": "Jean",
                "dropping-particle": "de",
                "non-dropping-particle": "La",
                "family": "Fontaine",
                "suffix": "Jr.",
                "ORCID": "http://orcid.org/0000-0002-1825-009x"
            },
            {
                "literal": "LOTUS Consortium"
            }
        ]
    });
    let cache = CslWikidataCache {
        journals_by_issn: HashMap::from([("2050-084X".to_owned(), "Q19842264".to_owned())]),
        authors_by_orcid: HashMap::from([(
            "0000-0003-0443-9902".to_owned(),
            "Q56565656".to_owned(),
        )]),
    };

    let block = format_csl_reference_block("10.7554/eLife.70780", &csl, &cache)
        .expect("full block formatted");
    let expected_lines = [
        "## 10.7554/ELIFE.70780 — reference",
        "CREATE",
        "  LAST|Len|\"LOTUS natural products\"",
        "  LAST|P31|Q13442814",
        "  LAST|P356|\"10.7554/ELIFE.70780\"",
        "  LAST|P1476|en:\"LOTUS natural products\"",
        "  LAST|P407|Q1860",
        "  LAST|P577|+2022-05-26T00:00:00Z/11",
        "  LAST|P1433|Q19842264",
        "  LAST|P478|\"11\"",
        "  LAST|P433|\"1\"",
        "  LAST|P304|\"e70780-e70785\"",
        "  LAST|P698|\"35616148\"",
        "  LAST|P932|\"9135406\"",
        "  LAST|P50|Q56565656|P1545|\"1\"|P1932|\"Adriano Rutz\"",
        "  LAST|P2093|\"Jean de La Fontaine Jr.\"|P1545|\"2\"|P496|\"0000-0002-1825-009X\"",
        "  LAST|P2093|\"LOTUS Consortium\"|P1545|\"3\"",
    ];
    assert_eq!(block, expected_lines.join("\n"));

    let mut row = to_result_row(
        &CurationInputRow {
            name: "Compound".into(),
            smiles: "CCO".into(),
            taxon: None,
            doi: Some("10.7554/eLife.70780".into()),
            status: None,
        },
        &ConvertedStructure {
            inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
            ..ConvertedStructure::default()
        },
        &WikidataLookup::default(),
    );
    row.dependency_blocks = vec![block];
    assert_eq!(
        crate::creation_keys(&row),
        vec![
            "P356=10.7554/ELIFE.70780".to_owned(),
            "P235=LFQSCWFLJHTTHZ-UHFFFAOYSA-N".to_owned(),
        ]
    );
    let mut ledger = CreationLedger::default();
    ledger.record(&row, "batch 1");
    assert!(
        ledger.created.contains_key("P356=10.7554/ELIFE.70780"),
        "ledger must track normalized DOI key"
    );
}

#[test]
fn date_precisions_and_boundaries_are_validated() {
    let fmt = |val: Value| {
        format_csl_reference_block("10.1000/x", &val, &CslWikidataCache::default())
            .expect("object formats")
    };

    // Precision 9 (year only) and 10 (year-month), plus boundary values 1, 12, 31, 9999.
    assert!(
        fmt(json!({ "issued": { "date-parts": [[1]] } })).contains("P577|+0001-01-01T00:00:00Z/9")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[9999, 12]] } }))
            .contains("P577|+9999-12-01T00:00:00Z/10")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2020, 1, 31]] } }))
            .contains("P577|+2020-01-31T00:00:00Z/11")
    );
    assert!(
        fmt(json!({ "published-online": { "raw": "2021-07" } }))
            .contains("P577|+2021-07-01T00:00:00Z/10")
    );
    assert!(
        fmt(json!({ "published": { "raw": "2021-07-04" } }))
            .contains("P577|+2021-07-04T00:00:00Z/11")
    );

    // Out-of-bounds year, month, day drop precision or omit P577.
    assert!(!fmt(json!({ "issued": { "date-parts": [[0, 5, 10]] } })).contains("P577|"));
    assert!(!fmt(json!({ "issued": { "date-parts": [[10000, 5, 10]] } })).contains("P577|"));
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2020, 0, 10]] } }))
            .contains("P577|+2020-01-01T00:00:00Z/9")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2020, 13, 10]] } }))
            .contains("P577|+2020-01-01T00:00:00Z/9")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2020, 5, 0]] } }))
            .contains("P577|+2020-05-01T00:00:00Z/10")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2020, 5, 32]] } }))
            .contains("P577|+2020-05-01T00:00:00Z/10")
    );

    // Impossible Gregorian calendar dates degrade to precision /10; valid leap days keep /11.
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2023, 2, 29]] } }))
            .contains("P577|+2023-02-01T00:00:00Z/10")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2023, 2, 30]] } }))
            .contains("P577|+2023-02-01T00:00:00Z/10")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[1900, 2, 29]] } }))
            .contains("P577|+1900-02-01T00:00:00Z/10")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2023, 4, 31]] } }))
            .contains("P577|+2023-04-01T00:00:00Z/10")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2023, 6, 31]] } }))
            .contains("P577|+2023-06-01T00:00:00Z/10")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2023, 9, 31]] } }))
            .contains("P577|+2023-09-01T00:00:00Z/10")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2023, 11, 31]] } }))
            .contains("P577|+2023-11-01T00:00:00Z/10")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2024, 2, 29]] } }))
            .contains("P577|+2024-02-29T00:00:00Z/11")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2000, 2, 29]] } }))
            .contains("P577|+2000-02-29T00:00:00Z/11")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2023, 2, 28]] } }))
            .contains("P577|+2023-02-28T00:00:00Z/11")
    );
    assert!(
        fmt(json!({ "issued": { "date-parts": [[2023, 4, 30]] } }))
            .contains("P577|+2023-04-30T00:00:00Z/11")
    );
}

#[test]
fn clean_text_strips_html_tags_without_dropping_math_inequalities() {
    assert_eq!(
        clean_text("<i>LOTUS</i>  natural\tproducts"),
        "LOTUS natural products"
    );
    assert_eq!(
        clean_text("Inhibitors with IC50 <10 nM from Gentiana lutea"),
        "Inhibitors with IC50 <10 nM from Gentiana lutea"
    );
    assert_eq!(
        clean_text("Activity at <10 µM and selectivity >100-fold"),
        "Activity at <10 µM and selectivity >100-fold"
    );
    assert_eq!(
        clean_text("Value <!-- note --> <10 <em class=\"x\">active</em> <unclosed"),
        "Value <10 active <unclosed"
    );
}

#[test]
fn extract_issns_and_extract_orcids_deduplicate_and_filter_blanks() {
    assert_eq!(
        extract_issns(&json!({ "ISSN": ["", "  ", "2050-084X", "2050-084X", "1234-5678"] })),
        vec!["2050-084X".to_owned(), "1234-5678".to_owned()]
    );
    assert_eq!(
        extract_orcids(&json!({
            "author": [
                { "family": "NoOrcid" },
                { "family": "Bad", "ORCID": "invalid" },
                { "family": "One", "ORCID": "https://orcid.org/0000-0001-2345-6789" },
                { "family": "Dup", "orcid": "0000-0001-2345-6789" }
            ]
        })),
        vec!["0000-0001-2345-6789".to_owned()]
    );
    assert_eq!(extract_orcids(&json!({})), Vec::<String>::new());
}

#[test]
fn validates_pmcid_pmid_orcid_pages_truncation_and_non_objects() {
    assert_eq!(
        format_csl_reference_block("10.1000/x", &json!([]), &CslWikidataCache::default()),
        None,
        "non-object JSON must return None"
    );
    assert_eq!(
        format_csl_reference_block(
            "https://doi.org/   ",
            &json!({}),
            &CslWikidataCache::default()
        ),
        None,
        "empty DOI after prefix stripping must return None"
    );

    let long_title = "a".repeat(500);
    let block = format_csl_reference_block(
        "10.1000/x",
        &json!({
            "type": "book",
            "title": long_title,
            "language": "fr",
            "article-number": "42–45",
            "PMID": "abc123",
            "PMCID": "PMC0",
            "author": [
                { "family": "Bad", "ORCID": "not-an-orcid" },
                { "family": "Short", "ORCID": "0000-0002-1825-009" },
                { "family": "BadSep", "ORCID": "0000_0002-1825-009X" },
                { "family": "BadChar", "ORCID": "0000-0002-1825-009Z" },
                { "family": "NonDigit", "ORCID": "0000-0002-1825-00AX" }
            ]
        }),
        &CslWikidataCache::default(),
    )
    .expect("formats");

    let expected_label = "a".repeat(MAX_LABEL_CHARS);
    let expected_p1476 = "a".repeat(MAX_TITLE_CHARS);
    assert!(block.contains(&format!("LAST|Len|\"{expected_label}\"")));
    assert!(block.contains(&format!("LAST|P1476|fr:\"{expected_p1476}\"")));
    assert!(block.contains("LAST|P31|Q3331189"));
    assert!(block.contains("LAST|P407|Q150"));
    assert!(block.contains("LAST|P304|\"42-45\""));
    assert!(!block.contains("P698|"), "non-digit PMID omitted: {block}");
    assert!(
        !block.contains("P932|"),
        "PMC0 rejected by [1-9]\\d*: {block}"
    );
    assert!(!block.contains("P496|"), "invalid ORCIDs omitted: {block}");

    let bare_pmcid = format_csl_reference_block(
        "10.1000/x",
        &json!({ "PMCID": "12345" }),
        &CslWikidataCache::default(),
    )
    .expect("formats");
    assert!(bare_pmcid.contains("LAST|P932|\"12345\""));
    assert!(
        bare_pmcid.contains("LAST|Len|\"10.1000/X\""),
        "missing title falls back to DOI label"
    );

    let unknown_type_and_lang = format_csl_reference_block(
        "10.1000/x",
        &json!({ "type": "unknown", "language": "sv", "ISSN": "1234-5678", "title": "T" }),
        &CslWikidataCache {
            journals_by_issn: HashMap::from([("1234-5678".to_owned(), "Q99".to_owned())]),
            authors_by_orcid: HashMap::new(),
        },
    )
    .expect("formats");
    assert!(unknown_type_and_lang.contains("LAST|P31|Q13442814"));
    assert!(!unknown_type_and_lang.contains("P407|"));
    assert!(
        !unknown_type_and_lang.contains("P1476|en:"),
        "unmapped non-English title must not be falsely tagged en: {unknown_type_and_lang}"
    );
    assert!(unknown_type_and_lang.contains("LAST|Len|\"T\""));
    assert!(unknown_type_and_lang.contains("LAST|P1433|Q99"));

    for (work_type, expected_qid) in [
        ("book-chapter", "Q1980247"),
        ("proceedings-article", "Q23927052"),
        ("posted-content", "Q580922"),
        ("dissertation", "Q1266946"),
        ("journal-article", "Q13442814"),
    ] {
        let block = format_csl_reference_block(
            "10.1000/x",
            &json!({ "type": work_type, "title": "Work", "language": "  " }),
            &CslWikidataCache::default(),
        )
        .expect("formats");
        assert!(
            block.contains(&format!("LAST|P31|{expected_qid}")),
            "Crossref type {work_type} must map to {expected_qid}: {block}"
        );
        assert!(
            block.contains("LAST|P1476|en:\"Work\""),
            "blank language defaults to en: {block}"
        );
    }
}

#[test]
fn parse_key_qid_map_selects_lowest_numeric_qid_and_ignores_bad_rows() {
    let body = json!({
        "results": {
            "bindings": [
                {
                    "key": { "value": "2050-084X" },
                    "item": { "value": "http://www.wikidata.org/entity/Q1000" }
                },
                {
                    "key": { "value": "2050-084X" },
                    "item": { "value": "http://www.wikidata.org/entity/Q20" }
                },
                {
                    "key": { "value": "2050-084X" },
                    "item": { "value": "http://www.wikidata.org/entity/Q500" }
                },
                {
                    "key": { "value": "bad" },
                    "item": { "value": "not-a-uri" }
                }
            ]
        }
    })
    .to_string();
    let map = parse_key_qid_map(&body);
    assert_eq!(map.get("2050-084X").map(String::as_str), Some("Q20"));
    assert!(!map.contains_key("bad"));
}

#[test]
fn issn_and_orcid_queries_escape_values_and_use_expected_properties() {
    let issn_q = issn_lookup_query(&["2050-\"084X".to_owned()]);
    assert!(issn_q.contains("wdt:P236 ?key"));
    assert!(issn_q.contains(r#"2050-\"084X"#));

    let orcid_q = orcid_lookup_query(&["0000-0003-0443-9902".to_owned()]);
    assert!(orcid_q.contains("wdt:P496 ?key"));
    assert!(orcid_q.contains("\"0000-0003-0443-9902\""));
}

#[tokio::test]
async fn fetch_and_enrich_reference_dependencies_cache_hits_and_fallback_notes() {
    let csl_body = json!({
        "type": "article-journal",
        "title": "Shared Paper",
        "ISSN": ["2050-084X"],
        "issued": { "date-parts": [[2024]] },
        "author": [{ "given": "Ada", "family": "Lovelace", "ORCID": "0000-0001-2345-6789" }]
    })
    .to_string();
    let issn_reply = json!({
        "results": {
            "bindings": [
                { "key": { "value": "2050-084X" }, "item": { "value": "http://www.wikidata.org/entity/Q1000" } },
                { "key": { "value": "2050-084X" }, "item": { "value": "http://www.wikidata.org/entity/Q20" } }
            ]
        }
    })
    .to_string();
    let orcid_reply = json!({
        "results": {
            "bindings": [
                { "key": { "value": "0000-0001-2345-6789" }, "item": { "value": "http://www.wikidata.org/entity/Q42" } }
            ]
        }
    })
    .to_string();

    // Shared DOI across two rows hits doi.org + ISSN + ORCID only once (3 calls total).
    let http = Scripted::new(vec![
        (200, csl_body.as_str()),
        (200, issn_reply.as_str()),
        (200, orcid_reply.as_str()),
    ]);
    let make_row = |name: &str, key: &str, doi: &str| {
        to_result_row(
            &CurationInputRow {
                name: name.into(),
                smiles: "CCO".into(),
                taxon: None,
                doi: Some(doi.into()),
                status: None,
            },
            &ConvertedStructure {
                inchikey: Some(key.into()),
                ..ConvertedStructure::default()
            },
            &WikidataLookup::default(),
        )
    };
    let mut rows = vec![
        make_row("A", "LFQSCWFLJHTTHZ-UHFFFAOYSA-N", "10.1000/shared"),
        make_row("B", "OKKJLVBELUTLKV-UHFFFAOYSA-N", "10.1000/SHARED"),
    ];
    enrich_reference_dependencies(&http, &mut rows).await;
    assert_eq!(
        http.call_count(),
        3,
        "second row must reuse cached DOI block"
    );
    let queries = http.queries();
    assert!(
        queries
            .iter()
            .any(|q| q.contains("wdt:P496") && q.contains("\"0000-0001-2345-6789\"")),
        "ORCID lookup query must send the extracted ORCID: {queries:?}"
    );
    for row in &rows {
        let dep = row.dependency_blocks.join("\n");
        assert!(dep.contains("LAST|P1476|en:\"Shared Paper\""), "{dep}");
        assert!(dep.contains("LAST|P1433|Q20"), "{dep}");
        assert!(
            dep.contains("LAST|P50|Q42|P1545|\"1\"|P1932|\"Ada Lovelace\""),
            "{dep}"
        );
        assert!(dep.contains("LAST|P577|+2024-01-01T00:00:00Z/9"), "{dep}");
    }
}

#[tokio::test]
async fn enrich_reference_dependencies_preserves_stub_and_handles_degraded_replies() {
    let make_row = |name: &str, key: &str, doi: &str| {
        to_result_row(
            &CurationInputRow {
                name: name.into(),
                smiles: "CCO".into(),
                taxon: None,
                doi: Some(doi.into()),
                status: None,
            },
            &ConvertedStructure {
                inchikey: Some(key.into()),
                ..ConvertedStructure::default()
            },
            &WikidataLookup::default(),
        )
    };
    let csl_body = json!({
        "type": "article-journal",
        "title": "Shared Paper",
        "ISSN": ["2050-084X"],
        "issued": { "date-parts": [[2024]] },
        "author": [{ "given": "Ada", "family": "Lovelace", "ORCID": "0000-0001-2345-6789" }]
    })
    .to_string();

    // HTTP 404 keeps the stub and appends a curator note cleanly for empty and non-empty notes.
    let http_404 = Scripted::new(vec![(404, "not found")]);
    let mut missing = vec![make_row(
        "C",
        "LFQSCWFLJHTTHZ-UHFFFAOYSA-N",
        "10.1000/missing",
    )];
    let stub = missing[0].dependency_blocks[0].clone();
    enrich_reference_dependencies(&http_404, &mut missing).await;
    assert_eq!(missing[0].dependency_blocks, vec![stub.clone()]);
    assert!(
        missing[0]
            .note
            .contains("; doi.org metadata unavailable (HTTP 404)"),
        "non-empty note must use '; ' separator: {}",
        missing[0].note
    );

    let http_404_empty = Scripted::new(vec![(404, "not found")]);
    let mut missing_empty = vec![make_row(
        "D",
        "LFQSCWFLJHTTHZ-UHFFFAOYSA-N",
        "10.1000/missing",
    )];
    missing_empty[0].note.clear();
    enrich_reference_dependencies(&http_404_empty, &mut missing_empty).await;
    assert_eq!(missing_empty[0].dependency_blocks, vec![stub]);
    assert!(
        missing_empty[0]
            .note
            .starts_with("doi.org metadata unavailable (HTTP 404)"),
        "empty note must not start with '; ': {}",
        missing_empty[0].note
    );

    // Non-JSON 200 reply and SPARQL failure degrade cleanly.
    let http_bad_json = Scripted::new(vec![(200, "<html>")]);
    let err = fetch_doi_reference_block(&http_bad_json, "10.1000/bad")
        .await
        .expect_err("non-JSON must error");
    assert!(err.contains("not JSON"), "{err}");

    let http_sparql_fail = Scripted::new(vec![(200, csl_body.as_str()), (500, ""), (500, "")]);
    let degraded = fetch_doi_reference_block(&http_sparql_fail, "10.1000/shared")
        .await
        .expect("SPARQL error degrades to P2093 without failing");
    assert!(
        degraded.contains("LAST|P2093|\"Ada Lovelace\"|P1545|\"1\"|P496|\"0000-0001-2345-6789\"")
    );
    assert!(!degraded.contains("P1433|"));
}
