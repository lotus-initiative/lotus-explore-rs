// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `i18n`, in their own file.

use super::{
    CountNoun, Locale, TextKey, aria_chemical_structure, aria_graph_kind_toggle,
    aria_search_inchikey, aria_sort_toggle, aria_wikidata_statement, count_label,
    err_api_not_configured, err_compound_not_found, err_element_count_too_high,
    err_element_range_invalid, err_mass_out_of_range, err_mass_range_invalid,
    err_query_stage_failed, err_reference_not_an_identifier, err_reference_not_found,
    err_similarity_threshold_invalid, err_structure_not_a_molecule, err_structure_too_long,
    err_taxon_not_found, err_taxon_parse_failed, err_taxon_too_long, err_truncated_by_endpoint,
    err_unsupported_format, err_year_out_of_range, err_year_range_invalid, format_count,
    graph_two_type_note, msg_tsv_missing_column, t, warn_ambiguous_compound,
    warn_ambiguous_reference, warn_ambiguous_taxon, warn_compound_resolved,
    warn_input_standardized, warn_salt_or_mixture, warn_structure_capped, warn_structure_matches,
    warn_taxon_common_name, warn_wdqs_fallback,
};
use lotus_explore_core::explore::truncation::Reason;

#[test]
fn the_subtitle_says_what_a_search_returns_in_every_locale() {
    let expected = [
        (
            Locale::En,
            "Find which compounds are reported from an organism, in which articles, as recorded in Wikidata by the LOTUS initiative.",
        ),
        (
            Locale::Fr,
            "Trouvez quels composés sont rapportés dans un organisme, et dans quels articles, d'après les données réunies dans Wikidata par l'initiative LOTUS.",
        ),
        (
            Locale::De,
            "Finden Sie heraus, welche Verbindungen aus einem Organismus beschrieben wurden und in welchen Artikeln, so wie die LOTUS-Initiative es in Wikidata erfasst hat.",
        ),
        (
            Locale::It,
            "Trova quali composti sono riportati in un organismo, e in quali articoli, secondo i dati raccolti in Wikidata dall'iniziativa LOTUS.",
        ),
    ];
    for (locale, sentence) in expected {
        assert_eq!(t(locale, TextKey::PageSubtitle), sentence);
    }
}

#[test]
fn the_structure_modes_say_what_they_compare() {
    // A pasted structure is resolved by the structure service at a cutoff of
    // one, which is not an identity test: stereoisomers come back too.
    assert_eq!(
        t(Locale::En, TextKey::Exact),
        "Exact (a pasted structure can also match its stereoisomers)"
    );
    assert_eq!(
        super::threshold_label(Locale::En, 0.85),
        "Tanimoto similarity (IDSM structure service), at least 0.85"
    );
    assert_eq!(
        super::threshold_label(Locale::Fr, 0.85),
        "Similarité de Tanimoto (service de structures IDSM), au moins 0.85"
    );
    assert_eq!(
        super::threshold_label(Locale::De, 0.85),
        "Tanimoto-Ähnlichkeit (Strukturdienst IDSM), mindestens 0.85"
    );
    assert_eq!(
        super::threshold_label(Locale::It, 0.85),
        "Somiglianza di Tanimoto (servizio di strutture IDSM), almeno 0.85"
    );
}

#[test]
fn tsv_missing_column_messages_are_localized() {
    for locale in [Locale::En, Locale::Fr, Locale::De, Locale::It] {
        let message = msg_tsv_missing_column(locale, "name");
        // `contains` already implies non-empty, so this asserts the column
        // name survived substitution in every locale, which is the thing that
        // can actually break.
        assert!(
            message.contains("name"),
            "{locale:?} dropped the column name: {message:?}"
        );
    }
}

#[test]
fn every_truncation_reason_is_translated_in_every_locale() {
    // The two strings `lotus-query` puts around its own wording. A rendered
    // message that still contains them is English inside a translated frame.
    const NOTICE_CLAUSE: &str = "the endpoint stopped sending before the result was complete";
    const REASON_OPEN: &str = "(the endpoint said: ";
    const LOCALES: [Locale; 4] = [Locale::En, Locale::Fr, Locale::De, Locale::It];

    for locale in LOCALES {
        for reason in [Reason::TimedOut, Reason::Cancelled, Reason::Other] {
            let message = err_truncated_by_endpoint(locale, reason);
            assert!(
                !message.contains(REASON_OPEN) && !message.contains(NOTICE_CLAUSE),
                "{locale:?}/{reason:?} still carries the raw detail: {message}"
            );
            assert!(
                !message.contains('{') && !message.contains('}'),
                "{locale:?}/{reason:?} has an unsubstituted placeholder: {message}"
            );
            assert!(message.chars().count() > 40, "{locale:?}: {message}");
        }
    }

    // And the four locales are actually different from each other, so a missing
    // translation cannot pass as one.
    let rendered: Vec<String> = LOCALES
        .iter()
        .map(|locale| err_truncated_by_endpoint(*locale, Reason::TimedOut))
        .collect();
    for (i, a) in rendered.iter().enumerate() {
        for b in rendered.iter().skip(i + 1) {
            assert_ne!(a, b, "two locales render the same truncation message");
        }
    }
}

#[test]
fn graph_two_type_note_and_legend_toggle_aria_are_localized_and_label_in_name() {
    const LOCALES: [Locale; 4] = [Locale::En, Locale::Fr, Locale::De, Locale::It];

    let mut single_notes = Vec::new();
    let mut multi_notes = Vec::new();
    for locale in LOCALES {
        let single = graph_two_type_note(locale, "Reference", 1, "1", "refs");
        let multi = graph_two_type_note(locale, "Reference", 4, "4", "refs");
        assert!(single.contains("Reference"), "{locale:?}: {single}");
        assert!(
            multi.contains("4 refs") && multi.contains("Reference"),
            "{locale:?}: {multi}"
        );
        assert!(
            !single.contains('—') && !multi.contains('—'),
            "{locale:?} must not use em dashes"
        );
        single_notes.push(single);
        multi_notes.push(multi);

        for (active, can_toggle) in [(true, true), (true, false), (false, true), (false, false)] {
            let aria = aria_graph_kind_toggle(locale, "Reference", "4", active, can_toggle);
            assert!(
                aria.starts_with("Reference 4"),
                "WCAG Label in Name broken for {locale:?}: {aria}"
            );
        }
    }

    for i in 0..LOCALES.len() {
        for j in (i + 1)..LOCALES.len() {
            assert_ne!(single_notes.get(i), single_notes.get(j));
            assert_ne!(multi_notes.get(i), multi_notes.get(j));
        }
    }
}

#[test]
fn duplicate_rows_explanation_names_triples_across_all_locales() {
    for locale in [Locale::En, Locale::Fr, Locale::De, Locale::It] {
        let text = t(locale, TextKey::DuplicateRowsExplain).to_lowercase();
        assert!(
            text.contains("triple") || text.contains("tripel"),
            "{locale:?} DuplicateRowsExplain must explain compound-taxon-reference triples: {text}"
        );
    }
}

const ALL_TEXT_KEYS: &[TextKey] = &[
    TextKey::Share,
    TextKey::ShareableLink,
    TextKey::TsvFileUpload,
    TextKey::Copy,
    TextKey::Copied,
    TextKey::CopyToClipboard,
    TextKey::Notice,
    TextKey::Error,
    TextKey::DismissError,
    TextKey::Language,
    TextKey::PageTitle,
    TextKey::DarkModeToggle,
    TextKey::DarkMode,
    TextKey::LightMode,
    TextKey::SkipToResults,
    TextKey::PageSubtitle,
    TextKey::PageNotFound,
    TextKey::PageNotFoundDescription,
    TextKey::ReturnHome,
    TextKey::ResolvedTaxon,
    TextKey::LinkedNamesIncluded,
    TextKey::DuplicateRowsHint,
    TextKey::DuplicateRowsExplain,
    TextKey::QueryHash,
    TextKey::ResultHash,
    TextKey::CopyTaxonQid,
    TextKey::CopyFullQueryHash,
    TextKey::CopyFullResultHash,
    TextKey::CopyShareableLink,
    TextKey::Unique,
    TextKey::TwoDStructures,
    TextKey::MassFromMz,
    TextKey::MassMzValue,
    TextKey::MassMzIon,
    TextKey::MassMzPpm,
    TextKey::MassMzApply,
    TextKey::LoadingTitle,
    TextKey::LoadingHint,
    TextKey::LoadingResolvingTaxon,
    TextKey::LoadingResolvingStructure,
    TextKey::LoadingResolvingReference,
    TextKey::LoadingFetchingResults,
    TextKey::LoadingRowsSoFar,
    TextKey::LoadingProcessingResults,
    TextKey::LoadingRendering,
    TextKey::Retry,
    TextKey::ErrorHintValidation,
    TextKey::ErrorHintConfiguration,
    TextKey::ErrorHintNetwork,
    TextKey::ErrorHintRateLimit,
    TextKey::ErrorHintQueryTooExpensive,
    TextKey::ErrorHintBadRequest,
    TextKey::ErrorHintParse,
    TextKey::ErrorHintTruncated,
    TextKey::ErrorHintUnknown,
    TextKey::ExampleQueryExecute,
    TextKey::ExampleApiUrls,
    TextKey::SearchExamples,
    TextKey::ExampleQueryTaxon,
    TextKey::ExampleQueryStructure,
    TextKey::ExampleQueryAdvanced,
    TextKey::AdvancedFilters,
    TextKey::Taxon,
    TextKey::TaxonField,
    TextKey::TaxonPlaceholder,
    TextKey::TaxonNomenclature,
    TextKey::TaxonNomenclatureAccepted,
    TextKey::TaxonNomenclatureBasionym,
    TextKey::TaxonNomenclatureProtonym,
    TextKey::TaxonNomenclatureReplacement,
    TextKey::Examples,
    TextKey::ExampleSets,
    TextKey::StructureSmilesOrMol,
    TextKey::StructurePlaceholder,
    TextKey::Exact,
    TextKey::Substructure,
    TextKey::Similarity,
    TextKey::StructureSearchMode,
    TextKey::ReferenceField,
    TextKey::EditCopyDaylightSmiles,
    TextKey::CopyExtendedSmilesMol,
    TextKey::FormulaFilter,
    TextKey::ExactFormula,
    TextKey::MinCount,
    TextKey::MaxCount,
    TextKey::MinCountAria,
    TextKey::MaxCountAria,
    TextKey::ElementRequirement,
    TextKey::ElementStateAllowed,
    TextKey::ElementStateRequired,
    TextKey::ElementStateExcluded,
    TextKey::Search,
    TextKey::Searching,
    TextKey::MolecularMass,
    TextKey::Min,
    TextKey::Max,
    TextKey::PublicationYear,
    TextKey::YearFrom,
    TextKey::YearTo,
    TextKey::RunSearch,
    TextKey::KetcherSummary,
    TextKey::KetcherHintA,
    TextKey::KetcherHintB,
    TextKey::KetcherHintC,
    TextKey::KetcherHintD,
    TextKey::KetcherIframeTitle,
    TextKey::KetcherClickToLoad,
    TextKey::KetcherNotBundled,
    TextKey::StageTaxonSearch,
    TextKey::StageStructureSearch,
    TextKey::StageReferenceSearch,
    TextKey::StageResultsQuery,
    TextKey::DatasetStatistics,
    TextKey::DownloadResults,
    TextKey::PreparingDownload,
    TextKey::DownloadOnlyHint,
    TextKey::StartingCsvDownload,
    TextKey::PreparingJsonDownload,
    TextKey::PreparingRdfDownload,
    TextKey::DownloadCsvTitle,
    TextKey::DownloadCsvLabel,
    TextKey::DownloadJsonTitle,
    TextKey::DownloadJsonLabel,
    TextKey::DownloadRdfTitle,
    TextKey::DownloadRdfLabel,
    TextKey::DownloadMetadataTitle,
    TextKey::DownloadMetadataLabel,
    TextKey::OpenInQlever,
    TextKey::OpenInQleverTitle,
    TextKey::OpenInEndpoint,
    TextKey::OpenInEndpointTitle,
    TextKey::NoResults,
    TextKey::ResetSearchFilters,
    TextKey::WholeGraphSearchWarning,
    TextKey::FilterColumn,
    TextKey::FilterTextPlaceholder,
    TextKey::FilterShowing,
    TextKey::FilterOf,
    TextKey::FilterNoMatches,
    TextKey::ClearFilters,
    TextKey::Structure,
    TextKey::Compound,
    TextKey::Mass,
    TextKey::Formula,
    TextKey::TaxonCol,
    TextKey::Reference,
    TextKey::Year,
    TextKey::FooterData,
    TextKey::FooterCitation,
    TextKey::FooterCode,
    TextKey::FooterArchive,
    TextKey::FooterPrograms,
    TextKey::FooterLicense,
    TextKey::FooterForData,
    TextKey::FooterForCode,
    TextKey::TableTriplesAria,
    TextKey::OpenFullSizeDepiction,
    TextKey::OpenInWikidata,
    TextKey::OpenInScholia,
    TextKey::OpenInCompoundScholia,
    TextKey::OpenInTaxonScholia,
    TextKey::OpenInReferenceScholia,
    TextKey::OpenDoi,
    TextKey::Statement,
    TextKey::SparqlQuery,
    TextKey::CopySparqlQuery,
    TextKey::ShowFailedQuery,
    TextKey::FailedQueryReconstructed,
    TextKey::StaleResults,
    TextKey::ViewInNetwork,
    TextKey::NetworkStarterHeading,
    TextKey::NetworkStarterSubtitle,
    TextKey::NetworkQuickSearchLabel,
    TextKey::NetworkQuickSearchPlaceholder,
    TextKey::NetworkQuickSearchSubmit,
    TextKey::NetworkQuickSearchKindLabel,
    TextKey::NetworkStarterTitleBetaSitosterol,
    TextKey::NetworkStarterDescBetaSitosterol,
    TextKey::NetworkStarterTitleGentianaGenus,
    TextKey::NetworkStarterDescGentianaGenus,
    TextKey::NetworkStarterTitleGentianaLutea,
    TextKey::NetworkStarterDescGentianaLutea,
    TextKey::NetworkStarterTitleIndole,
    TextKey::NetworkStarterDescIndole,
    TextKey::OpenAdvancedSearch,
    TextKey::PreviousSearch,
    TextKey::TableAndFilters,
    TextKey::GraphProjectionLabel,
    TextKey::ProjectionAuto,
    TextKey::ProjectionCompoundTaxon,
    TextKey::ProjectionCompoundReference,
    TextKey::ProjectionTaxonReference,
    TextKey::ProjectionTripartite,
    TextKey::GraphNodeSearchLabel,
    TextKey::GraphNodeSearchPlaceholder,
    TextKey::GraphZoomIn,
    TextKey::GraphZoomOut,
    TextKey::GraphResetView,
    TextKey::GraphPauseMotion,
    TextKey::GraphResumeMotion,
    TextKey::GraphDownloadPng,
    TextKey::GraphNodeLimitLabel,
    TextKey::NetworkWorkspaceRegionAria,
    TextKey::NetworkControlsNavAria,
    TextKey::NetworkInspectorRegionAria,
    TextKey::GraphCanvasAriaPrefix,
    TextKey::GraphCanvasHint,
    TextKey::GraphLegendAria,
    TextKey::GraphBackToOverview,
    TextKey::GraphEgoBadgePrefix,
    TextKey::GraphCappedNoticePrefix,
    TextKey::GraphCappedNoticeSuffix,
    TextKey::GraphNoOccurrenceEdges,
    TextKey::GraphCenterNotInRows,
    TextKey::GraphWebglUnavailable,
    TextKey::GraphContextLost,
    TextKey::TopConnectedEntities,
    TextKey::FocusNeighborhood,
    TextKey::FilterTableToEntity,
    TextKey::ExploreInLotus,
    TextKey::LinkedEntities,
    TextKey::CloseInspector,
    TextKey::NodeDegreeLabel,
    TextKey::NodeOccurrencesLabel,
    TextKey::GraphCorroborationRefs,
    TextKey::GraphCorroborationTaxa,
    TextKey::GraphCorroborationCompounds,
    TextKey::GraphSmilesLabel,
    TextKey::CopySmiles,
    TextKey::GraphActiveFilters,
    TextKey::GraphMode3d,
    TextKey::GraphMode2d,
    TextKey::GraphViewModeAria,
];

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive match statically enforces that ALL_TEXT_KEYS covers every TextKey variant"
)]
const fn assert_exhaustive_text_key(key: TextKey) -> TextKey {
    match key {
        TextKey::Share
        | TextKey::ShareableLink
        | TextKey::TsvFileUpload
        | TextKey::Copy
        | TextKey::Copied
        | TextKey::CopyToClipboard
        | TextKey::Notice
        | TextKey::Error
        | TextKey::DismissError
        | TextKey::Language
        | TextKey::PageTitle
        | TextKey::DarkModeToggle
        | TextKey::DarkMode
        | TextKey::LightMode
        | TextKey::SkipToResults
        | TextKey::PageSubtitle
        | TextKey::PageNotFound
        | TextKey::PageNotFoundDescription
        | TextKey::ReturnHome
        | TextKey::ResolvedTaxon
        | TextKey::LinkedNamesIncluded
        | TextKey::DuplicateRowsHint
        | TextKey::DuplicateRowsExplain
        | TextKey::QueryHash
        | TextKey::ResultHash
        | TextKey::CopyTaxonQid
        | TextKey::CopyFullQueryHash
        | TextKey::CopyFullResultHash
        | TextKey::CopyShareableLink
        | TextKey::Unique
        | TextKey::TwoDStructures
        | TextKey::MassFromMz
        | TextKey::MassMzValue
        | TextKey::MassMzIon
        | TextKey::MassMzPpm
        | TextKey::MassMzApply
        | TextKey::LoadingTitle
        | TextKey::LoadingHint
        | TextKey::LoadingResolvingTaxon
        | TextKey::LoadingResolvingStructure
        | TextKey::LoadingResolvingReference
        | TextKey::LoadingFetchingResults
        | TextKey::LoadingRowsSoFar
        | TextKey::LoadingProcessingResults
        | TextKey::LoadingRendering
        | TextKey::Retry
        | TextKey::ErrorHintValidation
        | TextKey::ErrorHintConfiguration
        | TextKey::ErrorHintNetwork
        | TextKey::ErrorHintRateLimit
        | TextKey::ErrorHintQueryTooExpensive
        | TextKey::ErrorHintBadRequest
        | TextKey::ErrorHintParse
        | TextKey::ErrorHintTruncated
        | TextKey::ErrorHintUnknown
        | TextKey::ExampleQueryExecute
        | TextKey::ExampleApiUrls
        | TextKey::SearchExamples
        | TextKey::ExampleQueryTaxon
        | TextKey::ExampleQueryStructure
        | TextKey::ExampleQueryAdvanced
        | TextKey::AdvancedFilters
        | TextKey::Taxon
        | TextKey::TaxonField
        | TextKey::TaxonPlaceholder
        | TextKey::TaxonNomenclature
        | TextKey::TaxonNomenclatureAccepted
        | TextKey::TaxonNomenclatureBasionym
        | TextKey::TaxonNomenclatureProtonym
        | TextKey::TaxonNomenclatureReplacement
        | TextKey::Examples
        | TextKey::ExampleSets
        | TextKey::StructureSmilesOrMol
        | TextKey::StructurePlaceholder
        | TextKey::Exact
        | TextKey::Substructure
        | TextKey::Similarity
        | TextKey::StructureSearchMode
        | TextKey::ReferenceField
        | TextKey::EditCopyDaylightSmiles
        | TextKey::CopyExtendedSmilesMol
        | TextKey::FormulaFilter
        | TextKey::ExactFormula
        | TextKey::MinCount
        | TextKey::MaxCount
        | TextKey::MinCountAria
        | TextKey::MaxCountAria
        | TextKey::ElementRequirement
        | TextKey::ElementStateAllowed
        | TextKey::ElementStateRequired
        | TextKey::ElementStateExcluded
        | TextKey::Search
        | TextKey::Searching
        | TextKey::MolecularMass
        | TextKey::Min
        | TextKey::Max
        | TextKey::PublicationYear
        | TextKey::YearFrom
        | TextKey::YearTo
        | TextKey::RunSearch
        | TextKey::KetcherSummary
        | TextKey::KetcherHintA
        | TextKey::KetcherHintB
        | TextKey::KetcherHintC
        | TextKey::KetcherHintD
        | TextKey::KetcherIframeTitle
        | TextKey::KetcherClickToLoad
        | TextKey::KetcherNotBundled
        | TextKey::StageTaxonSearch
        | TextKey::StageStructureSearch
        | TextKey::StageReferenceSearch
        | TextKey::StageResultsQuery
        | TextKey::DatasetStatistics
        | TextKey::DownloadResults
        | TextKey::PreparingDownload
        | TextKey::DownloadOnlyHint
        | TextKey::StartingCsvDownload
        | TextKey::PreparingJsonDownload
        | TextKey::PreparingRdfDownload
        | TextKey::DownloadCsvTitle
        | TextKey::DownloadCsvLabel
        | TextKey::DownloadJsonTitle
        | TextKey::DownloadJsonLabel
        | TextKey::DownloadRdfTitle
        | TextKey::DownloadRdfLabel
        | TextKey::DownloadMetadataTitle
        | TextKey::DownloadMetadataLabel
        | TextKey::OpenInQlever
        | TextKey::OpenInQleverTitle
        | TextKey::OpenInEndpoint
        | TextKey::OpenInEndpointTitle
        | TextKey::NoResults
        | TextKey::ResetSearchFilters
        | TextKey::WholeGraphSearchWarning
        | TextKey::FilterColumn
        | TextKey::FilterTextPlaceholder
        | TextKey::FilterShowing
        | TextKey::FilterOf
        | TextKey::FilterNoMatches
        | TextKey::ClearFilters
        | TextKey::Structure
        | TextKey::Compound
        | TextKey::Mass
        | TextKey::Formula
        | TextKey::TaxonCol
        | TextKey::Reference
        | TextKey::Year
        | TextKey::FooterData
        | TextKey::FooterCitation
        | TextKey::FooterCode
        | TextKey::FooterArchive
        | TextKey::FooterPrograms
        | TextKey::FooterLicense
        | TextKey::FooterForData
        | TextKey::FooterForCode
        | TextKey::TableTriplesAria
        | TextKey::OpenFullSizeDepiction
        | TextKey::OpenInWikidata
        | TextKey::OpenInScholia
        | TextKey::OpenInCompoundScholia
        | TextKey::OpenInTaxonScholia
        | TextKey::OpenInReferenceScholia
        | TextKey::OpenDoi
        | TextKey::Statement
        | TextKey::SparqlQuery
        | TextKey::CopySparqlQuery
        | TextKey::ShowFailedQuery
        | TextKey::FailedQueryReconstructed
        | TextKey::StaleResults
        | TextKey::ViewInNetwork
        | TextKey::NetworkStarterHeading
        | TextKey::NetworkStarterSubtitle
        | TextKey::NetworkQuickSearchLabel
        | TextKey::NetworkQuickSearchPlaceholder
        | TextKey::NetworkQuickSearchSubmit
        | TextKey::NetworkQuickSearchKindLabel
        | TextKey::NetworkStarterTitleBetaSitosterol
        | TextKey::NetworkStarterDescBetaSitosterol
        | TextKey::NetworkStarterTitleGentianaGenus
        | TextKey::NetworkStarterDescGentianaGenus
        | TextKey::NetworkStarterTitleGentianaLutea
        | TextKey::NetworkStarterDescGentianaLutea
        | TextKey::NetworkStarterTitleIndole
        | TextKey::NetworkStarterDescIndole
        | TextKey::OpenAdvancedSearch
        | TextKey::PreviousSearch
        | TextKey::TableAndFilters
        | TextKey::GraphProjectionLabel
        | TextKey::ProjectionAuto
        | TextKey::ProjectionCompoundTaxon
        | TextKey::ProjectionCompoundReference
        | TextKey::ProjectionTaxonReference
        | TextKey::ProjectionTripartite
        | TextKey::GraphNodeSearchLabel
        | TextKey::GraphNodeSearchPlaceholder
        | TextKey::GraphZoomIn
        | TextKey::GraphZoomOut
        | TextKey::GraphResetView
        | TextKey::GraphPauseMotion
        | TextKey::GraphResumeMotion
        | TextKey::GraphDownloadPng
        | TextKey::GraphNodeLimitLabel
        | TextKey::NetworkWorkspaceRegionAria
        | TextKey::NetworkControlsNavAria
        | TextKey::NetworkInspectorRegionAria
        | TextKey::GraphCanvasAriaPrefix
        | TextKey::GraphCanvasHint
        | TextKey::GraphLegendAria
        | TextKey::GraphBackToOverview
        | TextKey::GraphEgoBadgePrefix
        | TextKey::GraphCappedNoticePrefix
        | TextKey::GraphCappedNoticeSuffix
        | TextKey::GraphNoOccurrenceEdges
        | TextKey::GraphCenterNotInRows
        | TextKey::GraphWebglUnavailable
        | TextKey::GraphContextLost
        | TextKey::TopConnectedEntities
        | TextKey::FocusNeighborhood
        | TextKey::FilterTableToEntity
        | TextKey::ExploreInLotus
        | TextKey::LinkedEntities
        | TextKey::CloseInspector
        | TextKey::NodeDegreeLabel
        | TextKey::NodeOccurrencesLabel
        | TextKey::GraphCorroborationRefs
        | TextKey::GraphCorroborationTaxa
        | TextKey::GraphCorroborationCompounds
        | TextKey::GraphSmilesLabel
        | TextKey::CopySmiles
        | TextKey::GraphActiveFilters
        | TextKey::GraphMode3d
        | TextKey::GraphMode2d
        | TextKey::GraphViewModeAria => key,
    }
}

#[test]
fn all_text_keys_are_non_empty_and_clean_in_every_locale() {
    for &key in ALL_TEXT_KEYS {
        let checked = assert_exhaustive_text_key(key);
        for locale in [Locale::En, Locale::Fr, Locale::De, Locale::It] {
            let value = t(locale, checked);
            assert!(
                !value.trim().is_empty(),
                "TextKey::{checked:?} must be non-empty in {locale:?}"
            );
            assert!(
                !value.contains('{') && !value.contains('}'),
                "TextKey::{checked:?} in {locale:?} contains raw braces: {value:?}"
            );
        }
    }
}

#[test]
fn locale_detection_counts_and_aria_helpers_cover_all_locales() {
    assert_eq!(Locale::detect("fr-CA"), Locale::Fr, "fr-CA -> Fr");
    assert_eq!(Locale::detect("de_DE"), Locale::De, "de_DE -> De");
    assert_eq!(Locale::detect(" it "), Locale::It, "trimmed it -> It");
    assert_eq!(Locale::detect("EN-us"), Locale::En, "EN-us -> En");
    assert_eq!(Locale::detect("ja-JP"), Locale::En, "unknown -> En");

    for (locale, code) in [
        (Locale::En, "en"),
        (Locale::Fr, "fr"),
        (Locale::De, "de"),
        (Locale::It, "it"),
    ] {
        assert_eq!(
            locale.lang_code(),
            code,
            "lang_code mismatch for {locale:?}"
        );
        assert_eq!(
            format_count(locale, 999),
            "999",
            "under-1000 count must not group in {locale:?}"
        );
        let grouped = format_count(locale, 1_234_567);
        assert!(
            grouped.contains("234") && grouped.contains("567") && grouped.len() == 9,
            "grouped count unexpected for {locale:?}: {grouped:?}"
        );

        for noun in [
            CountNoun::Compound,
            CountNoun::Taxon,
            CountNoun::Reference,
            CountNoun::Entry,
        ] {
            assert!(
                !count_label(locale, noun, 1).is_empty(),
                "singular count_label empty for {locale:?}/{noun:?}"
            );
            assert!(
                !count_label(locale, noun, 2).is_empty(),
                "plural count_label empty for {locale:?}/{noun:?}"
            );
        }

        let ik_aria = aria_search_inchikey(locale, "IK1");
        let chem_aria = aria_chemical_structure(locale, "Quercetin");
        let stmt_aria = aria_wikidata_statement(locale, "Q1-S1");
        let sort_desc = aria_sort_toggle(locale, "Mass", true);
        let sort_asc = aria_sort_toggle(locale, "Mass", false);
        assert!(ik_aria.contains("IK1"), "{locale:?}: {ik_aria}");
        assert!(chem_aria.contains("Quercetin"), "{locale:?}: {chem_aria}");
        assert!(stmt_aria.contains("Q1-S1"), "{locale:?}: {stmt_aria}");
        assert!(sort_desc.contains("Mass"), "{locale:?}: {sort_desc}");
        assert!(sort_asc.contains("Mass"), "{locale:?}: {sort_asc}");
        assert_ne!(
            sort_desc, sort_asc,
            "sort aria must distinguish direction in {locale:?}"
        );
    }
}

type DynamicErrMsg = (&'static str, fn(Locale) -> String);

#[test]
fn all_static_and_formatted_error_messages_are_localized_across_every_locale() {
    let static_fns: [DynamicErrMsg; 13] = [
        ("err_api_not_configured", err_api_not_configured),
        ("err_taxon_too_long", err_taxon_too_long),
        ("err_structure_too_long", err_structure_too_long),
        ("err_structure_not_a_molecule", err_structure_not_a_molecule),
        ("err_mass_out_of_range", err_mass_out_of_range),
        ("err_mass_range_invalid", err_mass_range_invalid),
        ("err_year_out_of_range", err_year_out_of_range),
        ("err_year_range_invalid", err_year_range_invalid),
        ("err_element_count_too_high", err_element_count_too_high),
        ("err_element_range_invalid", err_element_range_invalid),
        (
            "err_similarity_threshold_invalid",
            err_similarity_threshold_invalid,
        ),
        ("warn_wdqs_fallback", warn_wdqs_fallback),
        ("warn_salt_or_mixture", warn_salt_or_mixture),
    ];

    for (name, f) in static_fns {
        let en = f(Locale::En);
        assert!(!en.trim().is_empty(), "{name} empty in En");
        for locale in [Locale::Fr, Locale::De, Locale::It] {
            let localized = f(locale);
            assert!(
                !localized.trim().is_empty() && !localized.contains('{'),
                "{name} invalid in {locale:?}: {localized:?}"
            );
            assert_ne!(localized, en, "{name} untranslated in {locale:?}");
        }
    }

    for locale in [Locale::En, Locale::Fr, Locale::De, Locale::It] {
        for (name, rendered, expected) in [
            (
                "err_unsupported_format",
                err_unsupported_format(locale, "xlsx"),
                "xlsx",
            ),
            (
                "err_taxon_parse_failed",
                err_taxon_parse_failed(locale, "bad csv"),
                "bad csv",
            ),
            (
                "err_compound_not_found",
                err_compound_not_found(locale, "Taxol"),
                "Taxol",
            ),
            (
                "err_taxon_not_found",
                err_taxon_not_found(locale, "Gentiana"),
                "Gentiana",
            ),
            (
                "err_reference_not_found",
                err_reference_not_found(locale, "10.1/x"),
                "10.1/x",
            ),
            (
                "err_reference_not_an_identifier",
                err_reference_not_an_identifier(locale, "abc"),
                "abc",
            ),
            (
                "err_query_stage_failed",
                err_query_stage_failed(locale, "Results", "502"),
                "502",
            ),
            (
                "warn_input_standardized",
                warn_input_standardized(locale, "raw", "norm"),
                "norm",
            ),
            (
                "warn_taxon_common_name",
                warn_taxon_common_name(locale, "gentian", "Q42"),
                "Q42",
            ),
            (
                "warn_compound_resolved",
                warn_compound_resolved(locale, "aspirin", "Q18216"),
                "Q18216",
            ),
            (
                "warn_ambiguous_taxon",
                warn_ambiguous_taxon(locale, "Gentiana", "Q42", "Q42, Q43"),
                "Q42, Q43",
            ),
            (
                "warn_ambiguous_compound",
                warn_ambiguous_compound(locale, "Quercetin", "Q1", "Q1, Q2"),
                "Q1, Q2",
            ),
        ] {
            assert!(
                rendered.contains(expected) && !rendered.contains('{'),
                "{name} in {locale:?} malformed: {rendered:?}"
            );
        }
    }
}

#[test]
fn input_match_warnings_are_localized_across_every_locale() {
    for locale in [Locale::En, Locale::Fr, Locale::De, Locale::It] {
        for (name, rendered, expected) in [
            (
                "warn_ambiguous_reference",
                warn_ambiguous_reference(locale, "Q1", "Q1, Q2"),
                "Q1, Q2",
            ),
            (
                "warn_structure_matches",
                warn_structure_matches(locale, "113", "glucose (Q1)"),
                "113",
            ),
            (
                "warn_structure_capped",
                warn_structure_capped(locale, "500", "glucose (Q1)"),
                "500",
            ),
        ] {
            assert!(
                rendered.contains(expected) && !rendered.contains('{'),
                "{name} in {locale:?} malformed: {rendered:?}"
            );
        }
    }
}
