// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

#![allow(clippy::expect_used, clippy::float_cmp)]

use super::*;
use lotus_model::{ElementState, SearchCriteria, SmilesSearchType};
use lotus_query::ExportFormat;

#[test]
fn parse_criteria_supports_formula_and_halogens() {
    let mut params = QueryParams::new();
    params.insert("taxon".into(), "*".into());
    params.insert("formula_filter".into(), "true".into());
    params.insert("c_min".into(), "15".into());
    params.insert("c_max".into(), "25".into());
    params.insert("o_min".into(), "2".into());
    params.insert("o_max".into(), "8".into());
    params.insert("f_state".into(), "required".into());
    params.insert("cl_state".into(), "required".into());
    params.insert("br_state".into(), "excluded".into());
    params.insert("i_state".into(), "excluded".into());

    let crit = parse_criteria_from_params(&params, 2026);
    assert!(crit.formula_enabled);
    assert_eq!(crit.c_min, 15);
    assert_eq!(crit.c_max, 25);
    assert_eq!(crit.o_min, 2);
    assert_eq!(crit.o_max, 8);
    assert_eq!(crit.f_state, ElementState::Required);
    assert_eq!(crit.cl_state, ElementState::Required);
    assert_eq!(crit.br_state, ElementState::Excluded);
    assert_eq!(crit.i_state, ElementState::Excluded);
}

#[test]
fn parse_criteria_structure_without_taxon_leaves_taxon_empty() {
    let mut params = QueryParams::new();
    params.insert("structure".into(), "CCO".into());

    let crit = parse_criteria_from_params(&params, 2026);
    assert_eq!(crit.structure, "CCO");
    assert_eq!(crit.taxon.len(), 0, "expected no entries");
}

#[test]
fn molfile_blank_leading_lines_round_trip_through_query_params() {
    let mol = "\n  Mrv2014 010126\n\n  1  0  0  0  0  0            999 V2000\n    0.0000    0.0000    0.0000 C   0  0\nM  END\n";
    let mut crit = SearchCriteria::up_to_year(2026);
    crit.structure = mol.replace('\n', "\r\n");

    let params = criteria_query_params(&crit, 2026);
    assert_eq!(
        params.get("structure").map(String::as_str),
        Some(mol),
        "URL serialization must unify CRLF to LF without stripping leading header lines"
    );
    let parsed = parse_criteria_from_params(&params, 2026);
    assert_eq!(
        parsed.structure, mol,
        "decoded criteria must keep molfile header lines intact"
    );
}

#[test]
fn startup_action_execute_only() {
    let mut params = QueryParams::new();
    params.insert("execute".into(), "true".into());
    let startup = parse_startup_action_from_params(&params);
    assert!(startup.pending_format.is_none());
    assert!(startup.pending_invalid_format.is_none());
    assert!(startup.direct_execute);
}

#[test]
fn share_params_roundtrip_for_advanced_filters() {
    let mut crit = SearchCriteria {
        taxon: "*".into(),
        ..SearchCriteria::up_to_year(2026)
    };
    crit.formula_enabled = true;
    crit.c_min = 15;
    crit.c_max = 25;
    crit.o_min = 2;
    crit.o_max = 8;
    crit.f_state = ElementState::Required;
    crit.cl_state = ElementState::Required;
    crit.br_state = ElementState::Excluded;
    crit.i_state = ElementState::Excluded;

    let params = super::criteria_query_params(&crit, 2026);
    let reparsed = parse_criteria_from_params(&params, 2026);
    assert_eq!(reparsed.taxon, crit.taxon);
    assert_eq!(reparsed.c_min, crit.c_min);
    assert_eq!(reparsed.c_max, crit.c_max);
    assert_eq!(reparsed.o_min, crit.o_min);
    assert_eq!(reparsed.o_max, crit.o_max);
    assert_eq!(reparsed.f_state, crit.f_state);
    assert_eq!(reparsed.cl_state, crit.cl_state);
    assert_eq!(reparsed.br_state, crit.br_state);
    assert_eq!(reparsed.i_state, crit.i_state);
}

#[test]
fn share_params_keep_formula_toggle_but_omit_default_formula_bounds() {
    let crit = SearchCriteria {
        taxon: "Fungi".into(),
        formula_enabled: true,
        ..SearchCriteria::up_to_year(2026)
    };

    let params = super::criteria_query_params(&crit, 2026);
    let reparsed = parse_criteria_from_params(&params, 2026);

    assert_eq!(params.get("taxon").map(String::as_str), Some("Fungi"));
    assert_eq!(
        params.get("formula_filter").map(String::as_str),
        Some("true")
    );
    assert!(!params.contains_key("c_min"));
    assert!(!params.contains_key("c_max"));
    assert!(!params.contains_key("cl_state"));
    assert!(reparsed.formula_enabled);
    assert_eq!(reparsed.c_min, SearchCriteria::up_to_year(2026).c_min);
    assert_eq!(reparsed.c_max, SearchCriteria::up_to_year(2026).c_max);
    assert_eq!(reparsed.cl_state, SearchCriteria::up_to_year(2026).cl_state);
}

#[test]
fn startup_action_download_has_priority_over_execute() {
    let mut params = QueryParams::new();
    params.insert("download".into(), "yes".into());
    params.insert("execute".into(), "true".into());
    params.insert("format".into(), "rdf".into());
    let startup = parse_startup_action_from_params(&params);
    assert_eq!(startup.pending_format, Some(ExportFormat::Rdf));
    assert!(startup.pending_invalid_format.is_none());
    assert!(!startup.direct_execute);
}

#[test]
fn startup_action_invalid_download_format_is_preserved() {
    let mut params = QueryParams::new();
    params.insert("download".into(), "1".into());
    params.insert("format".into(), "nt".into());

    let startup = parse_startup_action_from_params(&params);
    assert!(startup.pending_format.is_none());
    assert_eq!(startup.pending_invalid_format.as_deref(), Some("nt"));
    assert!(!startup.direct_execute);
}

#[test]
fn parse_criteria_rejects_non_positive_similarity_threshold() {
    let mut params = QueryParams::new();
    params.insert("similarity_threshold".into(), "0".into());

    let crit = parse_criteria_from_params(&params, 2026);
    assert_eq!(
        crit.structure_threshold,
        SearchCriteria::up_to_year(2026).structure_threshold
    );
}

#[test]
fn parse_criteria_preserves_low_positive_and_rejects_out_of_bounds_threshold() {
    let mut params = QueryParams::new();
    params.insert("similarity_threshold".into(), "0.01".into());
    let crit = parse_criteria_from_params(&params, 2026);
    assert!((crit.structure_threshold - 0.01).abs() < f64::EPSILON);

    for bad in ["NaN", "inf", "1.5", "-0.2", "0"] {
        let mut bad_params = QueryParams::new();
        bad_params.insert("similarity_threshold".into(), bad.into());
        let parsed = parse_criteria_from_params(&bad_params, 2026);
        assert_eq!(
            parsed.structure_threshold,
            SearchCriteria::up_to_year(2026).structure_threshold,
            "invalid threshold {bad} must fall back to default rather than clamping"
        );
    }

    let fine = SearchCriteria {
        structure: "CCO".into(),
        structure_search: SmilesSearchType::Similarity,
        structure_threshold: 0.875,
        ..SearchCriteria::up_to_year(2026)
    };
    let encoded = criteria_query_params(&fine, 2026);
    assert_eq!(
        encoded.get("similarity_threshold").map(String::as_str),
        Some("0.875")
    );
    let decoded = parse_criteria_from_params(&encoded, 2026);
    assert!((decoded.structure_threshold - 0.875).abs() < f64::EPSILON);
}

#[test]
fn shareable_search_urls_use_the_search_route() {
    // The taxon is set explicitly. It used to be the value baked into
    // `SearchCriteria`, so this test passed without ever saying what
    // it was about -- and a default criteria that quietly searches one species
    // is a trap for whoever calls `default()` next.
    let criteria = SearchCriteria {
        taxon: "Gentiana lutea".into(),
        ..SearchCriteria::up_to_year(2026)
    };
    assert_eq!(
        build_shareable_url(&criteria, 2026),
        Some("/search?taxon=Gentiana%20lutea".to_string())
    );
}

#[test]
fn a_shareable_link_for_a_structure_carries_the_matching_mode() {
    let criteria = SearchCriteria {
        structure: "C[C@H](O)CO".into(),
        structure_search: SmilesSearchType::Similarity,
        structure_threshold: 0.85,
        ..SearchCriteria::up_to_year(2026)
    };
    let url = build_shareable_url(&criteria, 2026).expect("a structure is a search");
    assert!(url.contains("structure=C%5BC%40H%5D%28O%29CO"), "{url}");
    assert!(url.contains("structure_search_type=similarity"), "{url}");
    assert!(url.contains("similarity_threshold=0.85"), "{url}");
}

#[test]
fn a_named_compound_carries_the_mode_too() {
    // The mode applies to every input kind, not only to structures: a reader who
    // asks for compounds containing amarogentin gets them, and the link has to
    // say so or the search it reproduces comes back narrower than the one shared.
    let criteria = SearchCriteria {
        structure: "amarogentina".into(),
        structure_search: SmilesSearchType::Similarity,
        structure_threshold: 1.0,
        ..SearchCriteria::up_to_year(2026)
    };
    let url = build_shareable_url(&criteria, 2026).expect("a name is a search");
    assert!(url.contains("structure=amarogentina"), "{url}");
    assert!(url.contains("structure_search_type=similarity"), "{url}");
    assert!(url.contains("similarity_threshold=1.00"), "{url}");
}

#[test]
fn a_shareable_link_records_the_exact_mode_rather_than_omitting_it() {
    // Exact is the default, so leaving it out would work — until the day it does
    // not, and a link for a substructure search silently comes back as one row.
    let criteria = SearchCriteria {
        structure: "Q23118".into(),
        structure_search: SmilesSearchType::Exact,
        ..SearchCriteria::up_to_year(2026)
    };
    let url = build_shareable_url(&criteria, 2026).expect("a QID is a search");
    assert!(url.contains("structure=Q23118"), "{url}");
    assert!(url.contains("structure_search_type=exact"), "{url}");
    assert!(
        !url.contains("similarity_threshold"),
        "exact has no cutoff: {url}"
    );
}

#[test]
fn the_matching_mode_survives_a_named_compound_in_the_criteria() {
    let criteria = SearchCriteria {
        structure: "amarogentina".into(),
        structure_search: SmilesSearchType::Similarity,
        structure_threshold: 0.7,
        ..SearchCriteria::up_to_year(2026)
    };
    let url = build_shareable_url(&criteria, 2026).expect("named compound search builds a URL");
    let params = parse_query_string(url.trim_start_matches("/search"));
    let parsed = parse_criteria_from_params(&params, 2026);
    assert_eq!(parsed.structure, "amarogentina");
    assert_eq!(parsed.structure_search, SmilesSearchType::Similarity);
    assert!((parsed.structure_threshold - 0.7).abs() < f64::EPSILON);
}

#[test]
fn a_reference_round_trips_through_a_shareable_link_as_typed() {
    // The link carries the DOI, not the QID it resolves to. The reader shared what
    // they typed, and the lookup is the same either way.
    let criteria = SearchCriteria {
        reference: "10.1002/andp.18280880206".to_owned(),
        ..SearchCriteria::up_to_year(2026)
    };
    let url = build_shareable_url(&criteria, 2026).expect("a reference is a search");
    assert!(
        url.contains("reference=10.1002%2Fandp.18280880206"),
        "{url}"
    );

    // Decoded the way the browser hands them over, so this exercises the same
    // round trip a pasted link does rather than comparing raw text.
    let params = parse_query_string(url.trim_start_matches("/search"));
    let parsed = parse_criteria_from_params(&params, 2026);
    assert_eq!(parsed.reference, "10.1002/andp.18280880206");
}

#[test]
fn no_reference_in_the_link_means_no_reference_constraint() {
    let params = QueryParams::new();
    let parsed = parse_criteria_from_params(&params, 2026);
    assert!(
        parsed.reference.is_empty(),
        "a link written before the field existed must not arrive with one"
    );
}

#[test]
fn criteria_with_nothing_set_have_no_shareable_url() {
    // A URL that encodes no search is not a search, and offering one would put
    // an empty query string in someone's address bar.
    let empty = SearchCriteria::up_to_year(2026);
    assert!(build_shareable_url(&empty, 2026).is_none());
}

#[test]
fn build_shareable_url_encodes_query_pairs() {
    let mut params = QueryParams::new();
    params.insert("taxon name".into(), "Gentiana lutea".into());
    params.insert("structure".into(), "C=C".into());

    let query = encode_query_params(&params);
    assert!(query.contains("taxon%20name=Gentiana%20lutea"));
    assert!(query.contains("structure=C%3DC"));
    assert!(query.contains('&'));
    assert_eq!(parse_query_string(&format!("?{query}&")), params);
    assert_eq!(
        parse_query_string("?flag&key=value"),
        QueryParams::from([
            ("flag".into(), String::new()),
            ("key".into(), "value".into()),
        ])
    );
}

#[test]
fn only_the_recognised_spellings_are_true_flags() {
    for value in ["1", "true", " TRUE ", "yes", "On"] {
        assert!(is_true_flag(value), "{value}");
    }
    for value in ["0", "false", "no", "off", "", "2"] {
        assert!(!is_true_flag(value), "{value}");
    }
}

/// Every parameter family at once, written out and read back: the exact pairs
/// a shared link carries, and the criteria it reproduces.
#[test]
fn every_parameter_round_trips_through_a_shareable_link() {
    let crit = SearchCriteria {
        taxon: "Fungi".into(),
        reference: "10.1000/xyz".into(),
        taxon_names: lotus_model::TaxonNomenclature {
            basionyms: false,
            protonyms: false,
            ..lotus_model::TaxonNomenclature::ALL_ON
        },
        structure: "CCO".into(),
        structure_search: SmilesSearchType::Similarity,
        structure_threshold: 0.75,
        mass_min: 100.5,
        mass_max: 200.25,
        year_min: 2000,
        year_max: 2020,
        formula_enabled: true,
        formula_exact: "C2H6O".into(),
        n_max: 3,
        ..SearchCriteria::up_to_year(2026)
    };

    let params = criteria_query_params(&crit, 2026);
    let expected: QueryParams = [
        ("formula_exact", "C2H6O"),
        ("formula_filter", "true"),
        ("mass_filter", "true"),
        ("mass_max", "200.25"),
        ("mass_min", "100.5"),
        ("n_max", "3"),
        ("reference", "10.1000/xyz"),
        ("similarity_threshold", "0.75"),
        ("structure", "CCO"),
        ("structure_search_type", "similarity"),
        ("taxon", "Fungi"),
        ("taxon_basionyms", "false"),
        ("taxon_protonyms", "false"),
        ("year_end", "2020"),
        ("year_filter", "true"),
        ("year_start", "2000"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    assert_eq!(params, expected);

    assert_eq!(parse_criteria_from_params(&params, 2026), crit);
}

#[test]
fn a_blank_exact_formula_is_left_out_of_the_link() {
    let crit = SearchCriteria {
        taxon: "Fungi".into(),
        formula_enabled: true,
        formula_exact: "   ".into(),
        ..SearchCriteria::up_to_year(2026)
    };
    assert!(!criteria_query_params(&crit, 2026).contains_key("formula_exact"));
}

#[test]
fn each_search_type_spelling_parses_to_its_mode() {
    for (spelling, mode) in [
        ("exact", SmilesSearchType::Exact),
        ("substructure", SmilesSearchType::Substructure),
        ("similarity", SmilesSearchType::Similarity),
    ] {
        let params = QueryParams::from([("structure_search_type".to_owned(), spelling.to_owned())]);
        assert_eq!(
            parse_criteria_from_params(&params, 2026).structure_search,
            mode
        );
    }
}

#[test]
fn graph_view_defaults_parse_and_serialize_empty() {
    let empty = QueryParams::new();
    let parsed = parse_graph_view_from_params(&empty);
    assert_eq!(parsed, GraphViewParams::default());
    assert_eq!(parsed.effective_selected(), None);
    assert!(graph_view_query_params(&parsed).is_empty());
}

#[test]
fn graph_view_projection_mode_and_paused_round_trip() {
    use crate::graph::GraphProjection;

    for proj in [
        GraphProjection::CompoundTaxon,
        GraphProjection::CompoundReference,
        GraphProjection::TaxonReference,
        GraphProjection::Tripartite,
    ] {
        let view = GraphViewParams {
            projection: proj,
            ..GraphViewParams::default()
        };
        let params = graph_view_query_params(&view);
        assert_eq!(
            params.get("projection").map(String::as_str),
            Some(proj.as_str())
        );
        assert_eq!(parse_graph_view_from_params(&params), view);
    }

    let auto_explicit = QueryParams::from([("projection".to_owned(), "auto".to_owned())]);
    assert_eq!(
        parse_graph_view_from_params(&auto_explicit).projection,
        GraphProjection::Auto
    );
    let invalid_proj = QueryParams::from([("projection".to_owned(), "bogus".to_owned())]);
    assert_eq!(
        parse_graph_view_from_params(&invalid_proj).projection,
        GraphProjection::Auto
    );

    for (raw_mode, expected_3d) in [
        ("2d", false),
        (" 2D ", false),
        ("3d", true),
        ("other", true),
    ] {
        let params = QueryParams::from([("mode".to_owned(), raw_mode.to_owned())]);
        assert_eq!(parse_graph_view_from_params(&params).is_3d, expected_3d);
    }

    let mode_2d_paused = GraphViewParams {
        is_3d: false,
        paused: true,
        ..GraphViewParams::default()
    };
    let encoded = graph_view_query_params(&mode_2d_paused);
    assert_eq!(encoded.get("mode").map(String::as_str), Some("2d"));
    assert_eq!(encoded.get("paused").map(String::as_str), Some("true"));
    assert_eq!(parse_graph_view_from_params(&encoded), mode_2d_paused);

    let paused_false = QueryParams::from([("paused".to_owned(), "false".to_owned())]);
    assert!(!parse_graph_view_from_params(&paused_false).paused);
    let paused_one = QueryParams::from([("paused".to_owned(), "1".to_owned())]);
    assert!(parse_graph_view_from_params(&paused_one).paused);
}

#[test]
fn graph_view_scope_bounds_clamp_and_ignore_invalid() {
    use crate::graph::{
        DEFAULT_EGO_MAX_NEIGHBORS, DEFAULT_MAX_NODES, GraphScope, NodeKey, NodeKind,
    };

    for (raw, expected) in [
        ("1", 1),
        ("1000", 1_000),
        ("50000", MAX_OVERVIEW_NODES_LIMIT),
        ("50001", MAX_OVERVIEW_NODES_LIMIT),
        ("0", DEFAULT_MAX_NODES),
        ("abc", DEFAULT_MAX_NODES),
    ] {
        let params = QueryParams::from([
            ("max_nodes".to_owned(), raw.to_owned()),
            ("max_neighbors".to_owned(), "77".to_owned()),
        ]);
        assert_eq!(
            parse_graph_view_from_params(&params).scope,
            GraphScope::Overview {
                max_nodes: expected
            },
            "raw max_nodes={raw}"
        );
    }

    let center = NodeKey::new(NodeKind::Compound, 121_802);
    for (raw, expected) in [
        ("1", 1),
        ("120", 120),
        ("10000", MAX_EGO_NEIGHBORS_LIMIT),
        ("10001", MAX_EGO_NEIGHBORS_LIMIT),
        ("0", DEFAULT_EGO_MAX_NEIGHBORS),
        ("abc", DEFAULT_EGO_MAX_NEIGHBORS),
    ] {
        let params = QueryParams::from([
            ("focus".to_owned(), center.to_url_token()),
            ("max_nodes".to_owned(), "1000".to_owned()),
            ("max_neighbors".to_owned(), raw.to_owned()),
        ]);
        assert_eq!(
            parse_graph_view_from_params(&params).scope,
            GraphScope::Ego {
                center,
                max_neighbors: expected
            },
            "raw max_neighbors={raw}"
        );
    }
}

#[test]
fn graph_view_selection_rules_round_trip() {
    use crate::graph::{DEFAULT_EGO_MAX_NEIGHBORS, GraphScope, NodeKey, NodeKind};

    let center = NodeKey::new(NodeKind::Compound, 121_802);
    let other = NodeKey::new(NodeKind::Taxon, 158_572);

    let overview_sel = GraphViewParams {
        scope: GraphScope::Overview { max_nodes: 1_000 },
        selected: Some(other),
        ..GraphViewParams::default()
    };
    let overview_encoded = graph_view_query_params(&overview_sel);
    assert_eq!(
        overview_encoded.get("max_nodes").map(String::as_str),
        Some("1000")
    );
    assert_eq!(
        overview_encoded.get("selected").map(String::as_str),
        Some("taxon-Q158572")
    );
    assert_eq!(
        parse_graph_view_from_params(&overview_encoded),
        overview_sel
    );
    assert_eq!(overview_sel.effective_selected(), Some(other));

    let ego_same_sel = GraphViewParams {
        scope: GraphScope::Ego {
            center,
            max_neighbors: DEFAULT_EGO_MAX_NEIGHBORS,
        },
        selected: Some(center),
        ..GraphViewParams::default()
    };
    let ego_same_encoded = graph_view_query_params(&ego_same_sel);
    assert_eq!(
        ego_same_encoded.get("focus").map(String::as_str),
        Some("compound-Q121802")
    );
    assert!(!ego_same_encoded.contains_key("max_neighbors"));
    assert!(!ego_same_encoded.contains_key("selected"));
    let reparsed_ego = parse_graph_view_from_params(&ego_same_encoded);
    assert_eq!(reparsed_ego.selected, None);
    assert_eq!(reparsed_ego.effective_selected(), Some(center));

    let ego_distinct_sel = GraphViewParams {
        scope: GraphScope::Ego {
            center,
            max_neighbors: 120,
        },
        selected: Some(other),
        ..GraphViewParams::default()
    };
    let ego_distinct_encoded = graph_view_query_params(&ego_distinct_sel);
    assert_eq!(
        ego_distinct_encoded
            .get("max_neighbors")
            .map(String::as_str),
        Some("120")
    );
    assert_eq!(
        ego_distinct_encoded.get("selected").map(String::as_str),
        Some("taxon-Q158572")
    );
    assert_eq!(
        parse_graph_view_from_params(&ego_distinct_encoded),
        ego_distinct_sel
    );
    assert_eq!(ego_distinct_sel.effective_selected(), Some(other));

    let invalid_sel = QueryParams::from([("selected".to_owned(), "bad".to_owned())]);
    assert_eq!(parse_graph_view_from_params(&invalid_sel).selected, None);
}

#[test]
fn network_shareable_url_round_trips_criteria_and_viz_params() {
    use crate::graph::{GraphProjection, GraphScope, NodeKey, NodeKind};

    let crit = SearchCriteria {
        taxon: "Gentiana lutea".into(),
        ..SearchCriteria::up_to_year(2026)
    };
    let view = GraphViewParams {
        projection: GraphProjection::Tripartite,
        scope: GraphScope::Ego {
            center: NodeKey::new(NodeKind::Compound, 100),
            max_neighbors: 120,
        },
        is_3d: false,
        paused: true,
        selected: Some(NodeKey::new(NodeKind::Taxon, 2000)),
    };

    let url = build_network_shareable_url(&crit, 2026, &view).expect("non-empty criteria");
    assert_eq!(
        url,
        "/network?execute=true&focus=compound-Q100&max_neighbors=120&mode=2d&paused=true&projection=tripartite&selected=taxon-Q2000&taxon=Gentiana%20lutea"
    );

    let params = parse_query_string(url.trim_start_matches("/network"));
    assert_eq!(parse_criteria_from_params(&params, 2026), crit);
    assert!(parse_startup_action_from_params(&params).direct_execute);
    assert_eq!(parse_graph_view_from_params(&params), view);

    let empty = SearchCriteria::up_to_year(2026);
    assert_eq!(build_network_shareable_url(&empty, 2026, &view), None);

    let no_exec = network_query_params(&crit, 2026, &view, false);
    assert!(!no_exec.contains_key("execute"));
    assert_eq!(
        no_exec.get("taxon").map(String::as_str),
        Some("Gentiana lutea")
    );
    assert_eq!(
        no_exec.get("projection").map(String::as_str),
        Some("tripartite")
    );
}

#[test]
fn criteria_query_params_round_trip_deterministically() {
    let mut state = 0xA076_1D64_78BD_642F_u64;
    let states = [
        ElementState::Allowed,
        ElementState::Required,
        ElementState::Excluded,
    ];
    let taxa = ["", "*", "Gentiana lutea", "Q158572"];
    let refs = ["", "Q28496894", "10.1021/np50001a001"];
    let structures = ["", "CCO", "CC(=O)O"];
    let search_types = [
        SmilesSearchType::Exact,
        SmilesSearchType::Substructure,
        SmilesSearchType::Similarity,
    ];

    for _ in 0..200 {
        let mut pull = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(state >> 32).unwrap_or(0)
        };
        let pick_str = |choices: &[&str], idx: usize| {
            choices
                .get(idx % choices.len())
                .copied()
                .unwrap_or("")
                .to_string()
        };
        let pick_state = |idx: usize| {
            states
                .get(idx % states.len())
                .copied()
                .unwrap_or(ElementState::Allowed)
        };

        let mut crit = SearchCriteria::up_to_year(2026);
        crit.taxon = pick_str(&taxa, pull());
        if !crit.taxon.is_empty() {
            crit.taxon_names.accepted_synonyms = (pull() % 2) == 0;
            crit.taxon_names.basionyms = (pull() % 2) == 0;
            crit.taxon_names.protonyms = (pull() % 2) == 0;
            crit.taxon_names.replacements = (pull() % 2) == 0;
        }
        crit.reference = pick_str(&refs, pull());
        crit.structure = pick_str(&structures, pull());
        if !crit.structure.is_empty() {
            crit.structure_search = search_types
                .get(pull() % search_types.len())
                .copied()
                .unwrap_or(SmilesSearchType::Exact);
            if crit.structure_search == SmilesSearchType::Similarity {
                let pct = 50 + (pull() % 51);
                crit.structure_threshold = f64::from(u16::try_from(pct).unwrap_or(80)) / 100.0;
            }
        }
        if pull() % 2 == 0 {
            let low = pull() % 400;
            let span = 10 + (pull() % 500);
            crit.mass_min = f64::from(u16::try_from(low).unwrap_or(0));
            crit.mass_max = f64::from(u16::try_from(low + span).unwrap_or(500));
        }
        if pull() % 2 == 0 {
            let y0 = 1850 + u16::try_from(pull() % 100).unwrap_or(0);
            let y1 = (y0 + 1 + u16::try_from(pull() % 75).unwrap_or(10)).min(2026);
            crit.year_min = y0;
            crit.year_max = y1;
        }
        if pull() % 2 == 0 {
            crit.formula_enabled = true;
            crit.c_min = u16::try_from(pull() % 10).unwrap_or(0);
            crit.c_max = crit.c_min + u16::try_from(1 + pull() % 20).unwrap_or(10);
            crit.o_min = u16::try_from(pull() % 5).unwrap_or(0);
            crit.o_max = crit.o_min + u16::try_from(1 + pull() % 8).unwrap_or(4);
            crit.f_state = pick_state(pull());
            crit.cl_state = pick_state(pull());
            crit.br_state = pick_state(pull());
            crit.i_state = pick_state(pull());
        }

        let encoded = criteria_query_params(&crit, 2026);
        let decoded = parse_criteria_from_params(&encoded, 2026);
        assert_eq!(
            decoded, crit,
            "criteria round-trip failed for params={encoded:?}"
        );
        assert_eq!(
            criteria_query_params(&decoded, 2026),
            encoded,
            "re-encoding must be idempotent"
        );
    }
}

#[test]
fn parse_criteria_ignores_negative_and_non_finite_mass_bounds() {
    let defaults = SearchCriteria::up_to_year(2026);
    for (min, max) in [("-5", "-1"), ("inf", "inf")] {
        let mut params = QueryParams::new();
        params.insert("mass_filter".into(), "true".into());
        params.insert("mass_min".into(), min.into());
        params.insert("mass_max".into(), max.into());

        let parsed = parse_criteria_from_params(&params, 2026);
        assert_eq!(parsed.mass_min, defaults.mass_min, "min={min}");
        assert_eq!(parsed.mass_max, defaults.mass_max, "max={max}");
    }
}

#[test]
fn similarity_threshold_formatting_handles_exact_and_fractional_percentages() {
    let encode_threshold = |threshold: f64| {
        let criteria = SearchCriteria {
            structure: "CCO".into(),
            structure_search: SmilesSearchType::Similarity,
            structure_threshold: threshold,
            ..SearchCriteria::up_to_year(2026)
        };
        criteria_query_params(&criteria, 2026)
            .get("similarity_threshold")
            .cloned()
    };

    assert_eq!(encode_threshold(0.7).as_deref(), Some("0.70"));
    assert_eq!(encode_threshold(0.755).as_deref(), Some("0.755"));
    let boundary = 1e-9_f64 / 100.0;
    assert_eq!(
        encode_threshold(boundary).as_deref(),
        Some(format!("{boundary}").as_str())
    );
}
