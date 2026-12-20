// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Minimal i18n helpers for user-facing labels and status text.

mod curation;
pub use curation::*;

pub mod faq;
pub use faq::*;

pub mod faq_guide;

mod de;
mod en;
mod fr;
mod it;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    En,
    Fr,
    De,
    It,
}

impl Locale {
    fn from_lang_tag(lang_tag: &str) -> Option<Self> {
        // Extract the language subtag: "fr-CA" → "fr", "de_DE" → "de", "en-US" → "en"
        let lang = lang_tag
            .trim()
            .split(['-', '_'])
            .next()?
            .trim()
            .to_ascii_lowercase();
        match lang.as_str() {
            "fr" => Some(Self::Fr),
            "de" => Some(Self::De),
            "it" => Some(Self::It),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    pub fn detect(lang_hint: &str) -> Self {
        if let Some(locale) = Self::from_lang_tag(lang_hint) {
            return locale;
        }

        #[cfg(target_arch = "wasm32")]
        {
            if let Some(win) = web_sys::window() {
                let win_js = wasm_bindgen::JsValue::from(win);
                if let Ok(nav) =
                    js_sys::Reflect::get(&win_js, &wasm_bindgen::JsValue::from_str("navigator"))
                    && let Ok(lang) =
                        js_sys::Reflect::get(&nav, &wasm_bindgen::JsValue::from_str("language"))
                    && let Some(code) = lang.as_string()
                    && let Some(locale) = Self::from_lang_tag(&code)
                {
                    return locale;
                }
            }
        }

        Self::En
    }

    pub const fn lang_code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
            Self::De => "de",
            Self::It => "it",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountNoun {
    Compound,
    Taxon,
    Reference,
    Entry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKey {
    // Generic/meta
    Share,
    ShareableLink,
    TsvFileUpload,
    Copy,
    Copied,
    CopyToClipboard,
    Notice,
    Error,
    DismissError,
    Language,
    // Header
    PageTitle,
    DarkModeToggle,
    DarkMode,
    LightMode,
    SkipToResults,
    PageSubtitle,
    PageNotFound,
    PageNotFoundDescription,
    ReturnHome,
    ResolvedTaxon,
    /// Why rows can carry another name than the one searched.
    LinkedNamesIncluded,

    /// Why one compound can appear on several rows. The label on the disclosure.
    DuplicateRowsHint,
    /// The explanation itself.
    DuplicateRowsExplain,
    QueryHash,
    ResultHash,
    CopyTaxonQid,
    CopyFullQueryHash,
    CopyFullResultHash,
    CopyShareableLink,
    Unique,
    TwoDStructures,
    MassFromMz,
    MassMzValue,
    MassMzIon,
    MassMzPpm,
    MassMzApply,
    // Loading/welcome
    LoadingTitle,
    LoadingHint,
    LoadingResolvingTaxon,
    LoadingResolvingStructure,
    LoadingResolvingReference,
    LoadingFetchingResults,
    /// Trailing half of the progress line: "12,345 entries so far".
    ///
    /// Its own key because the number leads in all four locales but the word
    /// order around it does not, and `t` returns a `&'static str` so there is no
    /// format string to interpolate into.
    LoadingRowsSoFar,
    LoadingProcessingResults,
    LoadingRendering,
    Retry,
    ErrorHintValidation,
    ErrorHintConfiguration,
    ErrorHintNetwork,
    ErrorHintRateLimit,
    /// The endpoint cancelled the query for running over its time budget.
    ///
    /// Its own key because the advice inverts: every other hint ends in "retry",
    /// and this one must not, or the reader clicks a button that spends the
    /// endpoint's whole budget again to be cancelled identically.
    ErrorHintQueryTooExpensive,
    ErrorHintBadRequest,
    ErrorHintParse,
    ErrorHintTruncated,
    ErrorHintUnknown,
    ExampleQueryExecute,
    ExampleApiUrls,
    SearchExamples,
    ExampleQueryTaxon,
    ExampleQueryStructure,
    ExampleQueryAdvanced,
    // Search panel
    /// Heading of the collapsed sub-filter disclosure in each entity group.
    AdvancedFilters,
    /// The green heading of the taxon filter group.
    Taxon,
    /// The black label on the taxon input itself. A different key from
    /// [`TextKey::Taxon`] because the field now accepts two kinds of name and says so,
    /// while the group it belongs to is about the organism either way.
    TaxonField,
    TaxonPlaceholder,
    TaxonNomenclature,
    TaxonNomenclatureAccepted,
    TaxonNomenclatureBasionym,
    TaxonNomenclatureProtonym,
    TaxonNomenclatureReplacement,
    Examples,
    ExampleSets,
    StructureSmilesOrMol,
    StructurePlaceholder,
    /// The compound the input resolved to, and nothing else.
    Exact,
    Substructure,
    Similarity,
    StructureSearchMode,
    ReferenceField,
    EditCopyDaylightSmiles,
    CopyExtendedSmilesMol,
    FormulaFilter,
    ExactFormula,
    MinCount,
    MaxCount,
    MinCountAria,
    MaxCountAria,
    ElementRequirement,
    ElementStateAllowed,
    ElementStateRequired,
    ElementStateExcluded,
    Search,
    Searching,
    MolecularMass,
    Min,
    Max,
    PublicationYear,
    YearFrom,
    YearTo,
    RunSearch,
    KetcherSummary,
    KetcherHintA,
    KetcherHintB,
    KetcherHintC,
    KetcherHintD,
    KetcherIframeTitle,
    KetcherClickToLoad,
    KetcherNotBundled,
    KetcherPreparing,
    // Error stage labels (used in transport error messages)
    StageTaxonSearch,
    StageStructureSearch,
    StageResultsQuery,
    // Table/export
    DatasetStatistics,
    DownloadResults,
    PreparingDownload,
    DownloadOnlyHint,
    StartingCsvDownload,
    PreparingJsonDownload,
    PreparingRdfDownload,
    DownloadCsvTitle,
    DownloadCsvLabel,
    DownloadJsonTitle,
    DownloadJsonLabel,
    DownloadRdfTitle,
    DownloadRdfLabel,
    DownloadMetadataTitle,
    DownloadMetadataLabel,
    OpenInQlever,
    OpenInQleverTitle,
    OpenInEndpoint,
    OpenInEndpointTitle,
    NoResults,
    DisplayCappedHint,
    /// Clear every search-form filter, as distinct from the results-table column
    /// filters, which are [`TextKey::ClearFilters`].
    ///
    /// Two keys for two things a user experiences as one: the column filters narrow
    /// the rows already fetched, this one changes what will be asked for. Clearing the
    /// latter without saying so is a filter that appears not to work.
    ResetSearchFilters,
    WholeGraphSearchWarning,
    // Column filters
    FilterColumn,
    FilterTextPlaceholder,
    FilterShowing,
    FilterOf,
    FilterNoMatches,
    ClearFilters,
    // Columns
    Structure,
    Compound,
    Mass,
    Formula,
    TaxonCol,
    Reference,
    Year,
    // Footer
    FooterData,
    FooterCitation,
    FooterCode,
    FooterArchive,
    FooterPrograms,
    FooterLicense,
    FooterForData,
    FooterForCode,
    TableTriplesAria,
    OpenFullSizeDepiction,
    OpenInWikidata,
    OpenInScholia,
    OpenInCompoundScholia,
    OpenInTaxonScholia,
    OpenInReferenceScholia,
    OpenDoi,
    Statement,
    SparqlQuery,
    CopySparqlQuery,
    /// Summary of the disclosure holding the query a failed search attempted.
    ///
    /// A warning rather than a neutral label, because this is the results area of
    /// a search that did not finish. It replaces an always-expanded query block,
    /// which made the largest thing on the page the least useful one.
    ShowFailedQuery,
    /// Said above the query inside that disclosure.
    ///
    /// Its own key because the query is rebuilt from the search criteria rather
    /// than remembered, so calling it the query that failed would overstate what
    /// is being shown.
    FailedQueryReconstructed,
    /// Shown when the form was edited but the search was not re-run.
    StaleResults,
    // Network view & /search bridge
    ViewInNetwork,
    NetworkStarterHeading,
    NetworkStarterSubtitle,
    NetworkQuickSearchLabel,
    NetworkQuickSearchPlaceholder,
    NetworkQuickSearchSubmit,
    NetworkQuickSearchKindLabel,
    NetworkStarterTitleBetaSitosterol,
    NetworkStarterDescBetaSitosterol,
    NetworkStarterTitleGentianaGenus,
    NetworkStarterDescGentianaGenus,
    NetworkStarterTitleGentianaLutea,
    NetworkStarterDescGentianaLutea,
    NetworkStarterTitleIndole,
    NetworkStarterDescIndole,
    OpenAdvancedSearch,
    PreviousSearch,
    TableAndFilters,
    GraphProjectionLabel,
    ProjectionAuto,
    ProjectionCompoundTaxon,
    ProjectionCompoundReference,
    ProjectionTaxonReference,
    ProjectionTripartite,
    GraphNodeSearchLabel,
    GraphNodeSearchPlaceholder,
    GraphZoomIn,
    GraphZoomOut,
    GraphResetView,
    GraphPauseMotion,
    GraphResumeMotion,
    GraphDownloadPng,
    GraphNodeLimitLabel,
    NetworkWorkspaceRegionAria,
    NetworkControlsNavAria,
    NetworkInspectorRegionAria,
    GraphCanvasAriaPrefix,
    GraphCanvasHint,
    GraphLegendAria,
    GraphBackToOverview,
    GraphEgoBadgePrefix,
    GraphCappedNoticePrefix,
    GraphCappedNoticeSuffix,
    GraphNoOccurrenceEdges,
    GraphCenterNotInRows,
    GraphWebglUnavailable,
    GraphPngSaved,
    GraphContextLost,
    TopConnectedEntities,
    FocusNeighborhood,
    FilterTableToEntity,
    ExploreInLotus,
    LinkedEntities,
    CloseInspector,
    NodeDegreeLabel,
    NodeOccurrencesLabel,
    GraphCorroborationRefs,
    GraphCorroborationTaxa,
    GraphCorroborationCompounds,
    GraphSmilesLabel,
    CopySmiles,
    GraphActiveFilters,
    GraphMode3d,
    GraphMode2d,
    GraphViewModeAria,
}

/// Resolve a [`TextKey`] for the given [`Locale`].
/// Delegates to the per-locale submodule functions so each translation table
/// lives in its own file and can be edited independently.
pub const fn t(locale: Locale, key: TextKey) -> &'static str {
    match locale {
        Locale::En => en::en_t(key),
        Locale::Fr => fr::fr_t(key),
        Locale::De => de::de_t(key),
        Locale::It => it::it_t(key),
    }
}

mod messages;

pub use messages::*;

#[cfg(test)]
mod tests;
