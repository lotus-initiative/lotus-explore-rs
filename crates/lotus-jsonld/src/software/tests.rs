// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for the citation metadata.
//!
//! A citation file that parses is not necessarily a valid one: YAML reads a
//! bare year as a number where a date is required, and a resolver URL where a
//! bare DOI is required, without complaining. Most of what follows exists to
//! catch exactly those.

#![allow(clippy::expect_used, clippy::indexing_slicing)]

use super::*;
use crate::profile::check;
use crate::{Profile, SOFTWARE};

#[test]
fn the_software_conforms_on_the_bioschemas_profile() {
    let doc = software_jsonld(&crate::SOFTWARE);
    let issues = check(&doc, Profile::SoftwareApplication);
    assert!(
        issues.is_empty(),
        "expected zero violations and zero warnings: {issues:?}"
    );
    let subcategories = doc["applicationSubCategory"]
        .as_array()
        .expect("applicationSubCategory array");
    assert!(
        subcategories.contains(&json!(edam::TOPIC_CHEMINFORMATICS)),
        "expected EDAM cheminformatics topic in applicationSubCategory: {subcategories:?}"
    );
    let features = doc["featureList"].as_array().expect("featureList array");
    assert!(
        features.contains(&json!(edam::OPERATION_STRUCTURE_DATABASE_SEARCH)),
        "expected EDAM structure database search operation in featureList: {features:?}"
    );
    assert_eq!(
        doc["input"][0]["additionalType"],
        json!(edam::DATA_SMALL_MOLECULE_STRUCTURE)
    );
    assert_eq!(doc["output"][0]["@type"], json!("FormalParameter"));
}

#[test]
fn codemeta_names_the_repository_and_the_version() {
    let node = codemeta(&crate::SOFTWARE);
    assert_eq!(node["@type"], json!("SoftwareSourceCode"));
    assert_eq!(node["codeRepository"], json!(crate::SOFTWARE.repository));
    assert_eq!(node["version"], json!(crate::SOFTWARE.version));
    assert_eq!(
        node["author"],
        software_jsonld(&crate::SOFTWARE)["author"],
        "codemeta and SoftwareApplication JSON-LD should share the author organization"
    );
}

#[test]
fn the_citation_file_is_valid_cff() {
    let cff = citation_cff(&crate::SOFTWARE);
    assert!(cff.starts_with("cff-version: 1.2.0\n"), "got: {cff}");
    assert!(cff.contains("type: software"));
    assert!(cff.contains("authors:"));
    // The DOI is bare. This assertion used to require the resolver URL, which
    // is the wrong form: CFF defines `doi` as the identifier without a
    // prefix. It passed here because the URL has a colon and so also
    // happened to demonstrate the quoting rule, which is why the wrong form
    // survived as long as it did.
    assert!(cff.contains("doi: 10.7554/eLife.70780"), "got: {cff}");
    assert!(
        cff.contains("\n    year: 2022\n"),
        "CFF 1.2.0 requires integer year: {cff}"
    );
}

#[test]
fn a_scalar_with_a_colon_is_quoted_and_one_without_is_not() {
    assert_eq!(yaml_scalar("LOTUS Explorer"), "LOTUS Explorer");
    assert_eq!(
        yaml_scalar("https://example.org"),
        "\"https://example.org\""
    );
    // A bare DOI has no colon, so it stays unquoted. Quoting it would be
    // harmless, but the point is that the value is not being rescued by a
    // quote that the resolver URL used to need.
    assert_eq!(yaml_scalar("10.7554/eLife.70780"), "10.7554/eLife.70780");
    assert_eq!(yaml_scalar("a: b"), "\"a: b\"");
    assert_eq!(yaml_scalar(""), "\"\"");
}

#[test]
fn the_citation_names_the_lotus_paper_when_there_is_one() {
    assert!(citation_cff(&crate::SOFTWARE).contains("10.7554/eLife.70780"));
}

#[test]
fn the_licence_is_an_spdx_id_and_not_the_url() {
    // `cffconvert` and GitHub's widget read `license` as a licence *name*.
    // A URL there is not a licence name, and the terms are what a reader
    // needs to see before they cite.
    let cff = citation_cff(&SOFTWARE);
    assert!(
        cff.contains(&format!("license: {}", SOFTWARE.license)),
        "the SPDX identifier is the licence field: {cff}"
    );
    assert!(
        !cff.contains(&format!("license: {}", SOFTWARE.license_url)),
        "the URL is not a licence name"
    );
    assert_eq!(SOFTWARE.license, "AGPL-3.0-only");
}

#[test]
fn the_paper_is_referenced_rather_than_preferred() {
    // The citable work is the software. `preferred-citation` would point a
    // reader at the LOTUS paper instead, which is the dataset it queries,
    // not this tool.
    let cff = citation_cff(&SOFTWARE);
    assert!(!cff.contains("preferred-citation"), "got: {cff}");
    assert!(
        cff.contains("references:"),
        "the paper is cited as a reference"
    );
}

#[test]
fn codemeta_states_the_toolchain_the_build_actually_needs() {
    // The workspace pins 1.100.0 and is edition 2024, so a consumer on an older
    // toolchain fails at compile time. The requirement is stated rather than
    // discovered.
    let document = codemeta(&SOFTWARE);
    let empty = Vec::new();
    let requirements = document["softwareRequirements"]
        .as_array()
        .unwrap_or(&empty);
    assert_eq!(requirements.len(), 1);
    assert_eq!(requirements[0]["name"], "Rust");
    assert!(
        requirements[0]["version"]
            .as_str()
            .is_some_and(|v| v.contains("1.100.0")),
        "the pinned toolchain is named, got {requirements:?}"
    );
}

#[test]
fn the_language_is_a_node_a_registry_can_link() {
    let document = codemeta(&SOFTWARE);
    assert_eq!(document["programmingLanguage"]["@type"], "ComputerLanguage");
    assert_eq!(document["programmingLanguage"]["name"], "Rust");
    assert!(
        document["programmingLanguage"]["url"]
            .as_str()
            .is_some_and(|u| u.starts_with("https://")),
        "the language node carries somewhere to link to"
    );
}

#[test]
fn the_document_carries_the_pages_that_describe_the_software() {
    let document = codemeta(&SOFTWARE);
    assert!(
        document["issueTracker"]
            .as_str()
            .is_some_and(|u| u.ends_with("/issues")),
        "a defect report has somewhere to go"
    );
    assert!(
        document["readme"]
            .as_str()
            .is_some_and(|u| u.ends_with("README.md")),
        "the readme is where a registry shows the description"
    );
    assert_eq!(
        document["developmentStatus"],
        "https://www.repostatus.org/#active"
    );
    assert!(
        document["relatedLink"]
            .as_array()
            .is_some_and(|l| l.len() >= 2),
        "more than one related page"
    );
}

/// Every check the `CFF` and `CodeMeta` documents have to pass, as assertions.
///
/// A citation file that parses is not necessarily a valid one: YAML will
/// read `2026` as a number where a date is required, and a resolver URL
/// where a bare DOI is required, without complaining. These are the
/// mistypings that survive a parse.
#[test]
fn the_citation_document_survives_the_mistypings_yaml_allows() {
    let cff = citation_cff(&SOFTWARE);

    // There is no release tag yet, so there is no release date to state.
    // Emitting one would mean inventing a day, and a citation file carrying a
    // fabricated date is worse than one that omits an optional field.
    assert!(
        !cff.contains("date-released"),
        "no release has been tagged, so no date is claimed:\n{cff}"
    );
    // `license` is read as a licence name, not a place to read the terms.
    assert!(!cff.contains("license: http"), "got:\n{cff}");
    // One `keywords:` key. A repeated key parses and silently keeps the last.
    assert_eq!(
        cff.matches("keywords:").count(),
        1,
        "a repeated key drops the earlier values:\n{cff}"
    );
    // Every list item starts a line of its own. A missing newline joins two
    // items into one line, which YAML then reads as a single longer value
    // rather than as two -- so the second entry is lost without complaint.
    for (label, key, expected) in [
        ("keywords", "keywords:", SOFTWARE.keywords.len()),
        (
            "identifiers",
            "identifiers:",
            1 + usize::from(SOFTWARE.doi.is_some()),
        ),
    ] {
        let tail = cff
            .split_once(&format!("\n{key}\n"))
            .map_or("", |(_, rest)| rest);
        let indented: Vec<&str> = tail.lines().take_while(|l| l.starts_with(' ')).collect();
        let items = indented
            .iter()
            .filter(|l| l.trim_start().starts_with("- "))
            .count();
        assert_eq!(
            items, expected,
            "{label} has {expected} items, each on its own line:\n{cff}"
        );
    }
    assert!(
        cff.contains("family-names: Rutz")
            && cff.contains("family-names: Allard")
            && !cff.contains("references:\n  - type: article\n    title: \"The LOTUS initiative for open knowledge management in natural products research\"\n    journal: eLife\n    year: 2022\n    doi: 10.7554/eLife.70780\n    url: https://doi.org/10.7554/eLife.70780\n    authors:\n      - name: \"LOTUS Initiative\""),
        "paper reference credits published eLife authors:\n{cff}"
    );
    assert!(
        cff.lines().all(|l| l.trim_end() == l),
        "no trailing whitespace, so the file diffs cleanly:\n{cff}"
    );
}

#[test]
fn a_doi_is_bare_in_both_places_cff_carries_it() {
    // CFF defines `doi`, and an identifier of `type: doi`, as the identifier
    // without a prefix: `cffconvert --validate` rejects a resolver URL in
    // either, and a consumer that prepends the prefix itself doubles it.
    let software = crate::software::Software {
        doi: Some("10.5281/zenodo.123"),
        ..SOFTWARE
    };
    let cff = citation_cff(&software);
    assert!(
        cff.contains("\ndoi: 10.5281/zenodo.123\n"),
        "the doi field is bare, got:\n{cff}"
    );
    assert!(
        cff.contains("  - type: doi\n    value: 10.5281/zenodo.123"),
        "and so is the identifier, got:\n{cff}"
    );
    assert!(!cff.contains("https://doi.org/10.5281"), "got:\n{cff}");
}

/// The software has no DOI of its own. The LOTUS article's belongs to the
/// article, which the citation file credits under `references`; stated as the
/// software's, citation tools resolved this program to the 2022 paper.
#[test]
fn the_software_does_not_claim_the_papers_doi() {
    assert_eq!(SOFTWARE.doi, None);
    let cff = citation_cff(&SOFTWARE);
    let (head, references) = cff.split_once("\nreferences:").unwrap_or((&cff, ""));
    assert!(!head.contains("10.7554/eLife.70780"), "got:\n{cff}");
    assert!(
        references.contains("doi: 10.7554/eLife.70780"),
        "got:\n{cff}"
    );
}

#[test]
fn the_citation_files_agree_on_the_author_and_link_the_build_instructions() {
    let meta = codemeta(&SOFTWARE);
    let author = meta["author"]["name"].as_str().unwrap_or_default();
    assert!(
        citation_cff(&SOFTWARE).contains(&format!("authors:\n  - name: \"{author}\"")),
        "CITATION.cff and codemeta.json name the same author, {author:?}"
    );
    // `buildInstructions` is a URL in CodeMeta, not a command.
    assert!(
        meta["buildInstructions"]
            .as_str()
            .is_some_and(|url| url.starts_with(SOFTWARE.repository)),
        "{meta:#}"
    );
    for keyword in SOFTWARE.keywords {
        assert!(
            !SOFTWARE.keywords.contains(&format!("{keyword}s").as_str()),
            "{keyword:?} is listed in the singular and the plural"
        );
    }
}

#[test]
fn no_keyword_is_listed_twice() {
    // A registry folds this list into a search index, so a repeated term
    // weights the software twice and tells a reader nothing twice.
    let mut seen = std::collections::HashSet::new();
    for keyword in SOFTWARE.keywords {
        assert!(
            seen.insert(*keyword),
            "{keyword:?} is listed twice, in {:?}",
            SOFTWARE.keywords
        );
    }
}

#[test]
fn every_keyword_survives_as_a_list() {
    // A YAML mapping with `keywords:` repeated keeps only the last value.
    // The document named five keywords and described the software by one.
    let cff = citation_cff(&SOFTWARE);
    assert_eq!(
        cff.matches("keywords:").count(),
        1,
        "a repeated key silently drops the earlier values:\n{cff}"
    );
    // Count the indented list items that follow the key. `skip_while`
    // rather than `position`, so an empty list does not silently count the
    // next section's items.
    let mut lines = cff.lines().skip_while(|l| !l.starts_with("keywords:"));
    lines.next();
    let entries = lines.take_while(|l| l.starts_with("  - ")).count();
    assert_eq!(entries, SOFTWARE.keywords.len(), "{cff}");
    for keyword in SOFTWARE.keywords {
        assert!(cff.contains(keyword), "{keyword} missing from:\n{cff}");
    }
}

#[test]
fn the_lotus_paper_is_a_scholarly_article_keyed_by_its_doi() {
    // The citation is what a consumer resolves the software to a paper with,
    // so both the type and the identifier have to be right.
    let paper = Paper {
        title: "A paper",
        doi: "10.1000/lotus",
        year: 2026,
    };
    let node = lotus_paper(&paper);
    assert_eq!(node["@type"], "ScholarlyArticle");
    assert_eq!(node["identifier"], "https://doi.org/10.1000/lotus");
    assert_eq!(node["datePublished"], "2026");

    let cm = codemeta(&SOFTWARE);
    let authors = cm["citation"][0]["author"]
        .as_array()
        .expect("eLife paper authors in codemeta citation");
    assert_eq!(authors.len(), 15);
    assert_eq!(authors[0]["familyName"], "Rutz");
    assert_eq!(authors[14]["familyName"], "Allard");
}

#[test]
fn a_yaml_scalar_is_quoted_for_each_thing_that_needs_it() {
    // One case per clause of the `||` chain, because `&&` in place of `||`
    // quotes only the value that fails every test at once.
    for needs in [
        "a: b",       // a colon would start a mapping
        "a #b",       // a hash would start a comment
        "a\nb",       // a newline would end the scalar
        "a\rb",       // a carriage return would break the scalar
        "a\tb",       // a tab must be quoted and escaped
        " a",         // leading space is significant in YAML
        "a ",         // and so is trailing
        "",           // an empty scalar has to be spelled out
        "0x1f",       // hex int literal
        "0XFF",       // uppercase hex int literal
        "0o77",       // octal int literal
        "0O10",       // uppercase octal int literal
        ".inf",       // YAML infinity
        "-.inf",      // YAML negative infinity
        ".nan",       // YAML NaN
        "a\u{2028}b", // JS/YAML line separator
        "a\u{2029}b", // JS/YAML paragraph separator
    ] {
        assert!(
            yaml_scalar(needs).starts_with('"'),
            "{needs:?} must be quoted, got {:?}",
            yaml_scalar(needs)
        );
    }
    for plain in [
        "CCO",
        "C6H6O",
        "10.1000/xyz",
        "Gentiana-lutea",
        "0x",
        "0xzz",
        "0o",
        "0o89",
    ] {
        assert_eq!(yaml_scalar(plain), plain, "an ordinary word stays readable");
    }
}

#[test]
fn a_leading_quote_is_quoted_because_it_opens_one() {
    // Unquoted, `"abc` is a double-quoted scalar with nothing closing it, and
    // the file the emitter writes no longer parses.
    for leading in [r#""abc"#, "'abc"] {
        assert!(
            yaml_scalar(leading).starts_with('"'),
            "{leading:?} would open a scalar it never closes"
        );
    }
    // Anywhere but the front, a quote is just a character.
    assert_eq!(yaml_scalar(r#"a"b"#), r#"a"b"#);
}

#[test]
fn a_quoted_scalar_escapes_what_would_end_the_quotes() {
    // Escaping only happens on the way to being quoted: in a plain scalar a
    // backslash is an ordinary character and needs nothing.
    assert_eq!(yaml_scalar(r#"a: "b""#), r#""a: \"b\"""#);
    assert_eq!(yaml_scalar(r"a: \b"), r#""a: \\b""#);
    assert_eq!(
        yaml_scalar(r"a\b"),
        r"a\b",
        "a plain scalar needs no escaping"
    );
    assert_eq!(
        yaml_scalar("line1\nline2\r\t\"\\"),
        r#""line1\nline2\r\t\"\\""#,
        "newlines, tabs, quotes, and backslashes must be escaped cleanly in YAML scalars"
    );
}

#[test]
fn software_jsonld_uses_license_url_and_cff_normalizes_doi_and_other_papers() {
    let sw_doc = software_jsonld(&SOFTWARE);
    assert_eq!(sw_doc["license"], json!(SOFTWARE.license_url));

    let prefixed = Software {
        doi: Some(" https://doi.org/10.5281/zenodo.999 "),
        paper: Some(Paper {
            title: "Other Paper",
            doi: "doi:10.1000/other",
            year: 2025,
        }),
        ..SOFTWARE
    };
    let cff = citation_cff(&prefixed);
    assert!(cff.contains("\ndoi: 10.5281/zenodo.999\n"), "{cff}");
    assert!(
        cff.contains("  - type: doi\n    value: 10.5281/zenodo.999\n"),
        "{cff}"
    );
    assert!(cff.contains("    doi: 10.1000/other\n"), "{cff}");
    assert!(!cff.contains("journal: eLife"), "{cff}");
    assert!(
        cff.contains("    authors:\n      - name: \"LOTUS Initiative\""),
        "non-eLife paper must still carry a valid authors entry:\n{cff}"
    );
    assert!(
        !cff.contains("- rust\n\nauthors:"),
        "keywords list must not emit a blank separator line:\n{cff}"
    );

    assert_eq!(yaml_scalar("y"), "\"y\"");
    assert_eq!(yaml_scalar("n"), "\"n\"");
    assert_eq!(yaml_scalar("42"), "\"42\"");
    assert_eq!(yaml_scalar("1.5"), "\"1.5\"");
    assert_eq!(yaml_scalar("a\x07b"), "\"a\\u0007b\"");
    assert_eq!(yaml_scalar("0.1.0"), "0.1.0");
}
