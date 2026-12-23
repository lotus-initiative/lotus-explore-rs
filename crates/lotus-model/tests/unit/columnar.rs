// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for the columnar store primitives re-exported from `lotus-model`.

#![allow(clippy::expect_used)]

use lotus_model::*;

/// A slot-keyed column holding `cells` in slots `0..cells.len()`.
fn column(cells: &[Option<&str>]) -> SparseStrings {
    let mut strings = SparseStrings::new();
    for (slot, cell) in cells.iter().enumerate() {
        strings.set(slot, *cell);
    }
    strings
}

#[test]
fn the_empty_fixture_row_is_a_compound_and_nothing_else() {
    // `lotus-query` builds its empty-cell tests on this row; it has to name a
    // compound, or those tests would exercise a row the builder never sees.
    let set = ColumnarResultSet::from_entries(&[lotus_model::testing::empty_row()]);
    assert_eq!(set.compound_qid_text(0).as_deref(), Some("Q42"));
    assert_eq!(set.taxon_qid(0), None);
    assert_eq!(set.reference_qid(0), None);
    assert_eq!(set.inchikey(0), None);
}

#[test]
fn each_compound_takes_exactly_one_slot_in_every_compound_column() {
    let set = ColumnarResultSet::from_entries(&[
        lotus_model::testing::full_row(),
        lotus_model::testing::empty_row(),
        lotus_model::testing::full_row(),
    ]);
    assert_eq!(
        set.stats().n_compounds,
        2,
        "two distinct compounds, not one per row"
    );
}

#[test]
fn duplicate_rows_share_the_same_arena_slice() {
    let set = ColumnarResultSet::from_entries(&[
        lotus_model::testing::full_row(),
        lotus_model::testing::full_row(),
    ]);
    let c0 = set.compound_label(0).expect("compound label 0");
    let c1 = set.compound_label(1).expect("compound label 1");
    assert!(
        std::ptr::eq(c0.as_ptr(), c1.as_ptr()) && c0 == c1,
        "compound name should borrow the same arena slice"
    );
    let t0 = set.taxon_label(0).expect("taxon label 0");
    let t1 = set.taxon_label(1).expect("taxon label 1");
    assert!(
        std::ptr::eq(t0.as_ptr(), t1.as_ptr()) && t0 == t1,
        "taxon name should borrow the same arena slice"
    );
    let k0 = set.inchikey(0).expect("inchikey 0");
    let k1 = set.inchikey(1).expect("inchikey 1");
    assert!(
        std::ptr::eq(k0.as_ptr(), k1.as_ptr()) && k0 == k1,
        "inchikey should borrow the same arena slice"
    );
    assert_eq!(
        set.entry(0).expect("row 0"),
        set.entry(1).expect("row 1"),
        "materialized duplicate rows must compare equal"
    );
}

#[test]
fn pushing_a_row_normalizes_subscript_digits_in_the_formula() {
    let mut builder = ColumnarBuilder::new();
    builder.push(RawRow {
        compound_qid: "Q1",
        name: "Quercetin",
        inchikey: None,
        smiles: None,
        smiles_isomeric: false,
        mass: None,
        formula: Some("C₁₅H₁₀O₇"),
        taxon_qid: "Q10",
        taxon_name: "",
        reference_qid: "",
        reference_node: "",
        ref_title: None,
        ref_doi: None,
        pub_year: None,
        statement: None,
    });
    builder.push(RawRow {
        compound_qid: "Q2",
        name: "Kaempferol",
        inchikey: None,
        smiles: None,
        smiles_isomeric: false,
        mass: None,
        formula: Some("C15H10O6"),
        taxon_qid: "Q20",
        taxon_name: "Quercus robur",
        reference_qid: "",
        reference_node: "",
        ref_title: None,
        ref_doi: None,
        pub_year: None,
        statement: None,
    });
    let set = builder.build();
    assert_eq!(set.formula(0), Some("C15H10O7"));
    assert_eq!(set.formula(1), Some("C15H10O6"));
    assert_eq!(set.taxon_label(0), None);
    assert_eq!(
        set.taxon_label(1),
        Some("Quercus robur"),
        "an earlier taxon without a scientific name must not drop later taxon names"
    );
}

#[test]
fn sparse_strings_set_grows_past_gaps_and_returns_value_ids() {
    let mut strings = SparseStrings::new();
    assert_eq!(strings.set(0, Some("first")), 0);
    assert_eq!(strings.set(2, Some("second")), 1);
    assert_eq!(strings.len(), 3);
    assert_eq!(strings.get(0), Some("first"));
    assert_eq!(strings.get(1), None);
    assert_eq!(strings.get(2), Some("second"));
}

const fn next_splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[test]
fn contains_folded_matches_naive_folded_substrings_and_rejects_non_ascii_on_ascii() {
    const ASCII_POOL: &[char] = &['a', 'B', 'c', 'D', '0', '9', '-', ' '];
    const GREEK_POOL: &[char] = &['a', 'B', 'α', 'Β', '₁', '₀', ' '];
    let mut seed = 0x243F_6A88_85A3_08D3_u64;

    for i in 0..256 {
        let hay_len = usize::try_from(next_splitmix(&mut seed) % 14).unwrap_or(0);
        let needle_len = usize::try_from(next_splitmix(&mut seed) % 6).unwrap_or(0);
        let pool = if i % 4 == 0 { GREEK_POOL } else { ASCII_POOL };
        let haystack: String = (0..hay_len)
            .map(|_| {
                let idx = usize::try_from(next_splitmix(&mut seed)).unwrap_or(0) % pool.len();
                pool.get(idx).copied().unwrap_or('a')
            })
            .collect();
        let needle_src: String = (0..needle_len)
            .map(|_| {
                let idx = usize::try_from(next_splitmix(&mut seed)).unwrap_or(0) % GREEK_POOL.len();
                GREEK_POOL.get(idx).copied().unwrap_or('a')
            })
            .collect();

        let folded_hay: String = folded(&haystack).into_iter().collect();
        let folded_needle_chars = folded(&needle_src);
        let folded_needle: String = folded_needle_chars.iter().collect();

        assert_eq!(
            contains_folded(&haystack, &folded_needle_chars),
            folded_hay.contains(&folded_needle),
            "contains_folded disagreed with naive folded substring for hay={haystack:?}, needle={needle_src:?}"
        );
        if haystack.is_ascii() && !folded_needle_chars.iter().all(char::is_ascii) {
            assert!(
                !contains_folded(&haystack, &folded_needle_chars),
                "non-ASCII needle must never match ASCII haystack {haystack:?}"
            );
        }
    }
}

#[test]
fn seed_from_grows_bitmask_when_called_after_pushing_more_entities() {
    let mut prev = ColumnarBuilder::new();
    for i in 1..=70_u32 {
        prev.push(RawRow {
            compound_qid: &format!("Q{i}"),
            name: &format!("Compound {i}"),
            reference_qid: &format!("Q{}", 1000 + i),
            ref_title: Some("Ref"),
            ..RawRow::default()
        });
    }
    let prev_set = prev.build();

    let mut next = ColumnarBuilder::new();
    next.push(RawRow {
        compound_qid: "Q1",
        reference_qid: "Q1001",
        ..RawRow::default()
    });
    next.seed_from(&prev_set);
    // Push >64 additional entities so Bitmask must grow on the second seed_from call.
    for i in 2..=70_u32 {
        next.push(RawRow {
            compound_qid: &format!("Q{i}"),
            reference_qid: &format!("Q{}", 1000 + i),
            ..RawRow::default()
        });
    }
    next.seed_from(&prev_set);
    assert_eq!(next.compound_qids().count(), 0);
    assert_eq!(next.reference_qids().count(), 0);
}

#[test]
fn a_set_remembers_which_smiles_is_isomeric_and_seeding_carries_it() {
    let mut prev = ColumnarBuilder::new();
    prev.push(RawRow {
        compound_qid: "Q1",
        smiles: Some("C[C@H](O)N"),
        smiles_isomeric: true,
        ..RawRow::default()
    });
    prev.push(RawRow {
        compound_qid: "Q2",
        smiles: Some("CCO"),
        ..RawRow::default()
    });
    let prev_set = prev.build();
    assert!(prev_set.smiles_is_isomeric(0));
    assert!(!prev_set.smiles_is_isomeric(1));

    let mut next = ColumnarBuilder::new();
    for compound_qid in ["Q1", "Q2"] {
        next.push(RawRow {
            compound_qid,
            ..RawRow::default()
        });
    }
    next.seed_from(&prev_set);
    let next_set = next.build();
    assert_eq!(next_set.smiles(0), Some("C[C@H](O)N"));
    assert!(next_set.smiles_is_isomeric(0));
    assert!(!next_set.smiles_is_isomeric(1));
}

#[test]
fn plan_filter_normalizes_unicode_subscripts_in_formula_filter() {
    let mut builder = ColumnarBuilder::new();
    builder.push(RawRow {
        compound_qid: "Q1",
        formula: Some("C₁₅H₁₀O₇"),
        ..RawRow::default()
    });
    let set = builder.build();
    let plan = set.plan_filter(&lotus_model::FilterSpec {
        formula: "C₁₅H₁₀O₇".into(),
        ..Default::default()
    });
    assert_eq!(plan.surviving_count(&set), 1);
}

#[test]
fn contains_folded_matches_word_final_sigma_consistently() {
    assert!(
        contains_folded("ΠΑΣ", &folded("ΠΑΣ")),
        "folded self-match must hold for word-final Greek sigma"
    );
}

#[test]
fn range_accepts_rejects_non_finite_values_and_bounds() {
    use lotus_model::Range;

    let open = Range {
        min: None,
        max: None,
    };
    assert!(!open.accepts(Some(f64::NAN)));
    assert!(!open.accepts(Some(f64::INFINITY)));
    assert!(!open.accepts(Some(f64::NEG_INFINITY)));

    let nan_bound = Range {
        min: Some(0.0),
        max: Some(f64::NAN),
    };
    assert!(!nan_bound.accepts(Some(5.0)));
}

#[test]
fn freezing_drops_the_interning_index_and_later_writes_still_deduplicate() {
    let mut strings = column(&[Some("alpha"), Some("beta")]);
    strings.freeze();
    assert_eq!(strings.get(0), Some("alpha"));
    assert_eq!(strings.get(1), Some("beta"));

    // A later write after freezing lazily rebuilds the index and reuses id 0 / arena slice.
    assert_eq!(strings.set(2, Some("alpha")), 0);
    assert_eq!(strings.distinct_len(), 2);
    let s0 = strings.get(0).expect("slot 0");
    let s2 = strings.get(2).expect("slot 2");
    assert!(std::ptr::eq(s0.as_ptr(), s2.as_ptr()) && s0 == s2);
    assert_eq!(strings.intern_text("beta"), 1);
    assert_eq!(strings.intern_text("gamma"), 2);
    assert_eq!(strings.distinct_len(), 3);
}

#[test]
fn building_preserves_interned_fields_and_reference_node() {
    let mut builder = ColumnarBuilder::new();
    builder.push(RawRow {
        compound_qid: "Q1",
        name: "Caffeine",
        inchikey: Some("RYYVLZVUVIJVGH-UHFFFAOYSA-N"),
        smiles: Some("Cn1cnc2c1c(=O)n(C)c(=O)n2C"),
        smiles_isomeric: false,
        mass: Some(194.19),
        formula: Some("C8H10N4O2"),
        taxon_qid: "Q10",
        taxon_name: "Coffea arabica",
        reference_qid: "Q20",
        reference_node: "deadbeef",
        ref_title: Some("A study"),
        ref_doi: Some("10.1000/test"),
        pub_year: Some(2020),
        statement: Some("custom-fallback-id"),
    });
    let set = builder.build();

    let entry = set.entry(0).expect("row 0");
    assert_eq!(entry.name.as_ref(), "Caffeine", "compound name matches");
    assert_eq!(
        entry.taxon_name.as_ref(),
        "Coffea arabica",
        "taxon name matches"
    );
    assert_eq!(
        entry.ref_doi.as_deref(),
        Some("10.1000/TEST"),
        "DOI is uppercased"
    );
    assert_eq!(
        set.reference_node_text(0).as_deref(),
        Some("deadbeef"),
        "reference_node_text matches"
    );
    assert_eq!(
        set.reference_node(0),
        Some("deadbeef"),
        "borrowed reference_node matches"
    );

    let mut stmt_buf = String::from("prefix:");
    assert!(
        set.write_statement(0, &mut stmt_buf),
        "write_statement must return true when statement is present"
    );
    assert_eq!(
        stmt_buf, "prefix:custom-fallback-id",
        "write_statement must append statement text without clearing out"
    );
    assert!(
        !set.write_statement(99, &mut stmt_buf),
        "out-of-bounds row must return false"
    );
}

#[test]
fn write_statement_formats_uuid_upper_and_lower_and_preserves_already_uppercase_doi() {
    let mut builder = ColumnarBuilder::new();
    builder.push(RawRow {
        compound_qid: "Q42",
        name: "",
        inchikey: None,
        smiles: None,
        smiles_isomeric: false,
        mass: None,
        formula: None,
        taxon_qid: "Q10",
        taxon_name: "",
        reference_qid: "Q20",
        reference_node: "",
        ref_title: None,
        ref_doi: Some("10.1000/UPPER"),
        pub_year: None,
        statement: Some("Q42-01234567-89AB-CDEF-0123-456789ABCDEF"),
    });
    builder.push(RawRow {
        compound_qid: "Q42",
        name: "",
        inchikey: None,
        smiles: None,
        smiles_isomeric: false,
        mass: None,
        formula: None,
        taxon_qid: "Q10",
        taxon_name: "",
        reference_qid: "Q21",
        reference_node: "",
        ref_title: None,
        ref_doi: Some("https://doi.org/10.1000/LOWER"),
        pub_year: None,
        statement: Some("Q42-01234567-89ab-cdef-0123-456789abcdef"),
    });
    let set = builder.build();

    let mut upper = String::new();
    assert!(set.write_statement(0, &mut upper), "upper uuid written");
    assert_eq!(
        upper, "Q42-01234567-89AB-CDEF-0123-456789ABCDEF",
        "uppercase UUID round-trips identically"
    );

    let mut lower = String::new();
    assert!(set.write_statement(1, &mut lower), "lower uuid written");
    assert_eq!(
        lower, "Q42-01234567-89ab-cdef-0123-456789abcdef",
        "lowercase UUID round-trips identically"
    );

    assert_eq!(
        set.reference_doi(0),
        Some("10.1000/UPPER"),
        "already-uppercase DOI is preserved"
    );
    assert_eq!(
        set.reference_doi(1),
        Some("10.1000/LOWER"),
        "prefixed DOI strips prefix while preserving uppercase"
    );
}
