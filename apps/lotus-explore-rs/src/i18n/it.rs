// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Italian translation table.

use crate::i18n::TextKey;

// One flat match arm per `TextKey` variant; splitting the table into helper
// fns would hurt readability more than the line count helps it.
#[expect(
    clippy::too_many_lines,
    reason = "one flat table of translations; splitting it would mean a key is not findable by name"
)]
pub const fn it_t(key: TextKey) -> &'static str {
    match key {
        TextKey::Share => "Condividi",
        TextKey::ShareableLink => "Link condivisibile",
        TextKey::TsvFileUpload => "File TSV / CSV",
        TextKey::Copy => "Copia",
        TextKey::Copied => "Copiato!",
        TextKey::CopyToClipboard => "Copia negli appunti",
        TextKey::Notice => "Nota",
        TextKey::Error => "Errore",
        TextKey::DismissError => "Chiudi errore",
        TextKey::Language => "Lingua",
        TextKey::PageTitle => "Esploratore LOTUS",
        TextKey::DarkModeToggle => "Attiva/disattiva tema chiaro/scuro",
        TextKey::DarkMode => "Scuro",
        TextKey::LightMode => "Chiaro",
        TextKey::SkipToResults => "Vai al contenuto principale",
        TextKey::PageSubtitle => {
            "Trova quali composti sono riportati in un organismo, e in quali articoli, secondo i dati raccolti in Wikidata dall'iniziativa LOTUS."
        }

        TextKey::PageNotFound => "Pagina non trovata",
        TextKey::PageNotFoundDescription => "La pagina richiesta non esiste.",
        TextKey::ReturnHome => "Torna alla home page",
        TextKey::ResolvedTaxon => "Taxon cercato",
        TextKey::LinkedNamesIncluded => {
            "Sono inclusi i record registrati sotto un nome collegato, ad esempio un sinonimo o un basionimo."
        }
        TextKey::DuplicateRowsHint => "Perché alcuni composti compaiono più di una volta?",
        TextKey::DuplicateRowsExplain => {
            "Ogni riga rappresenta un record composto-taxon-riferimento proveniente da Wikidata. Un composto riportato in più taxa o articoli compare su più righe, e la stessa tripla composto-taxon-riferimento può ripetersi se corrispondono più dichiarazioni o sinonimi. Il numero più piccolo accanto al conteggio delle voci indica le triple composto-taxon-riferimento distinte; i composti distinti sono contati separatamente."
        }
        TextKey::QueryHash => "Hash della query",
        TextKey::ResultHash => "Hash del risultato",
        TextKey::CopyTaxonQid => "Copia QID del taxon",
        TextKey::CopyFullQueryHash => "Copia hash completo della query (SHA-256)",
        TextKey::CopyFullResultHash => "Copia hash completo del risultato (SHA-256)",
        TextKey::CopyShareableLink => "Copia link condivisibile",
        TextKey::Unique => "Uniche",
        TextKey::TwoDStructures => "strutture 2D",
        TextKey::MassFromMz => "Da un m/z misurato",
        TextKey::MassMzValue => "m/z",
        TextKey::MassMzIon => "Ione",
        TextKey::MassMzPpm => "ppm",
        TextKey::MassMzApply => "Imposta intervallo di massa",
        TextKey::LoadingTitle => "Interrogazione di Wikidata tramite QLever...",
        TextKey::LoadingHint => "Un elevato numero di risultati può richiedere alcuni secondi.",
        TextKey::LoadingResolvingStructure => "Risoluzione della struttura...",
        TextKey::LoadingResolvingReference => "Risoluzione del riferimento...",
        TextKey::LoadingResolvingTaxon => "Risoluzione del taxon...",
        TextKey::LoadingFetchingResults => "Recupero risultati...",
        TextKey::LoadingRowsSoFar => "finora",
        TextKey::LoadingProcessingResults => "Elaborazione dei conteggi dei risultati...",
        TextKey::LoadingRendering => "Rendering della tabella...",
        TextKey::Retry => "Riprova",
        TextKey::ErrorHintValidation => "Controlla l'input e riprova.",
        TextKey::ErrorHintConfiguration => {
            "In questo ambiente manca la configurazione di servizio richiesta."
        }
        TextKey::ErrorHintNetwork => "Problema di rete rilevato. Riprova può riuscire.",
        TextKey::ErrorHintRateLimit => {
            "Limite di richieste raggiunto sul servizio upstream. Attendi circa un minuto e riprova."
        }
        TextKey::ErrorHintQueryTooExpensive => {
            "Questa ricerca è troppo ampia: il servizio di interrogazione l'ha interrotta al suo limite di tempo. Restringila con un taxon, un intervallo di massa, un anno o una formula, poi riesegui la ricerca."
        }
        TextKey::ErrorHintBadRequest => {
            "Il server ha rifiutato la richiesta. Controlla i parametri di ricerca."
        }
        TextKey::ErrorHintParse => {
            "Impossibile interpretare la risposta. Riprova o affina la query."
        }
        TextKey::ErrorHintTruncated => {
            "Questo insieme di risultati è stato interrotto: le righe mostrate non sono la risposta completa. Restringi la ricerca per completarla."
        }
        TextKey::ErrorHintUnknown => "Errore inatteso. Riprova.",

        TextKey::ExampleQueryExecute => "Esegui",
        TextKey::ExampleQueryTaxon | TextKey::DownloadCsvLabel => "Scarica CSV",
        TextKey::ExampleQueryStructure | TextKey::DownloadJsonLabel => "Scarica JSON",
        TextKey::ExampleQueryAdvanced | TextKey::DownloadRdfLabel => "Scarica RDF",
        TextKey::ExampleApiUrls => "Esempi di URL API",
        TextKey::SearchExamples => "Esempi di ricerca",

        TextKey::AdvancedFilters => "Filtri avanzati",
        TextKey::Taxon | TextKey::TaxonCol => "Taxon",
        TextKey::TaxonField => "Nome scientifico o comune del taxon",
        TextKey::TaxonPlaceholder => "un nome, un QID o * per tutto",
        TextKey::TaxonNomenclature => "Cerca anche con altri nomi",
        TextKey::TaxonNomenclatureAccepted => "nome accettato e i suoi sinonimi",
        TextKey::TaxonNomenclatureBasionym => {
            "basionimo (il nome sotto cui è stato descritto originariamente)"
        }
        TextKey::TaxonNomenclatureProtonym => {
            "combinazione originale (il nome alla prima pubblicazione)"
        }
        TextKey::TaxonNomenclatureReplacement => "nome sostitutivo (nomen novum) e nome sostituito",

        TextKey::Examples => "Esempi",
        TextKey::ExampleSets => "Imposta il campo su",
        TextKey::StructureSmilesOrMol => "Struttura, nome del composto o InChIKey",
        TextKey::StructurePlaceholder => "SMILES, un Molfile, un nome o una chiave InChI",
        TextKey::Exact => {
            "Esatto (una struttura incollata può corrispondere anche ai suoi stereoisomeri)"
        }
        TextKey::Substructure => "Sottostruttura",
        TextKey::Similarity => "Somiglianza",
        TextKey::StructureSearchMode => "Modalità di ricerca per struttura",
        TextKey::ReferenceField => "QID o DOI del riferimento",

        TextKey::EditCopyDaylightSmiles => "Modifica -> Copia come SMILES Daylight",
        TextKey::CopyExtendedSmilesMol => "Copia come SMILES esteso / MOL V3000",

        TextKey::FormulaFilter => "Filtro formula",
        TextKey::ExactFormula => "Formula esatta",
        TextKey::MinCount => "min",
        TextKey::MaxCount => "max",
        TextKey::MinCountAria => "conteggio minimo",
        TextKey::MaxCountAria => "conteggio massimo",
        TextKey::ElementRequirement => "vincolo",
        TextKey::ElementStateAllowed => "consentito",
        TextKey::ElementStateRequired => "richiesto",
        TextKey::ElementStateExcluded => "escluso",
        TextKey::Search => "Cerca",
        TextKey::Searching => "Ricerca...",
        TextKey::MolecularMass => "Massa molecolare (Da)",
        TextKey::Min => "Min",
        TextKey::Max => "Max",
        TextKey::PublicationYear => "Anno di pubblicazione",
        TextKey::YearFrom => "Da",
        TextKey::YearTo => "A",
        TextKey::RunSearch => "Avvia ricerca",
        TextKey::ResetSearchFilters => "Reimposta i filtri",
        TextKey::WholeGraphSearchWarning => {
            "Nulla restringe questa ricerca, che chiede quindi l'intero grafo LOTUS: circa 670 000 righe, diversi minuti e gran parte del tempo di interrogazione orario che QLever concede a ogni visitatore. Aggiungi un taxon o un altro filtro, oppure premi di nuovo Cerca per scaricare tutto."
        }
        TextKey::KetcherSummary => "Editor di strutture (Ketcher)",
        TextKey::KetcherHintA => "Devi disegnare o cercare una struttura? Apri la scheda ",
        TextKey::KetcherHintB => " e poi copia con ",
        TextKey::KetcherHintC => " (oppure ",
        TextKey::KetcherHintD => ") e usalo nel campo struttura della scheda Ricerca.",
        TextKey::KetcherIframeTitle => "Editor di strutture Ketcher",
        TextKey::KetcherClickToLoad => "Clicca per caricare l'editor di strutture Ketcher.",
        TextKey::KetcherNotBundled => {
            "L'editor di strutture non è incluso in questa build. Esegui `cargo run -p lotus-web-assets --bin fetch-assets` e ricompila."
        }
        TextKey::KetcherPreparing => {
            "Preparazione dell'editor di strutture (solo al primo avvio)..."
        }
        TextKey::DatasetStatistics => "Statistiche del dataset",
        TextKey::DownloadResults => "Scarica i risultati",
        TextKey::PreparingDownload => "Preparazione download...",
        TextKey::DownloadOnlyHint => {
            "Nessun risultato ancora recuperato per questo link di download. Avvia la ricerca per generare l'esportazione."
        }
        TextKey::StartingCsvDownload => "Avvio download CSV...",
        TextKey::PreparingJsonDownload => "Preparazione download JSON...",
        TextKey::PreparingRdfDownload => "Preparazione download RDF...",
        TextKey::DownloadCsvTitle => "Scarica i risultati in CSV",
        TextKey::DownloadJsonTitle => "Scarica i risultati in JSON",
        TextKey::DownloadRdfTitle => "Scarica i risultati in RDF (Turtle)",
        TextKey::DownloadMetadataTitle => "Scarica metadati Schema.org (JSON-LD)",
        TextKey::DownloadMetadataLabel => "Scarica metadati della query",
        TextKey::OpenInQlever => "Apri in QLever",
        TextKey::OpenInQleverTitle => "Apri questa query nell'interfaccia web di QLever",
        TextKey::OpenInEndpoint => "Apri nell'endpoint",
        TextKey::OpenInEndpointTitle => {
            "Apri questa query nell'interfaccia web dell'endpoint SPARQL"
        }
        TextKey::NoResults => "Nessun risultato. Prova ad ampliare la ricerca.",
        TextKey::StageTaxonSearch => "risoluzione del taxon",
        TextKey::StageStructureSearch => "risoluzione della struttura",
        TextKey::StageResultsQuery => "recupero risultati",
        TextKey::DisplayCappedHint => {
            "Per sicurezza di memoria su questo dispositivo vengono mostrate solo le prime righe. I conteggi restano esatti."
        }
        TextKey::FilterColumn => "Filtra",
        TextKey::FilterTextPlaceholder => "Filtra…",
        TextKey::FilterShowing => "Visualizzate",
        TextKey::FilterOf => "di",
        TextKey::FilterNoMatches => "Nessuna riga corrisponde a questi filtri.",
        TextKey::ClearFilters => "Azzera i filtri",
        TextKey::Structure => "Struttura",
        TextKey::Compound => "Composto",
        TextKey::Mass => "Massa",
        TextKey::Formula => "Formula",
        TextKey::Reference => "Riferimento",
        TextKey::Year => "Anno",
        TextKey::FooterData => "Dati",
        TextKey::FooterCitation => "Citazione",
        TextKey::FooterCode => "Codice",
        TextKey::FooterArchive => "Archivio",
        TextKey::FooterPrograms => "Programmi",
        TextKey::FooterLicense => "Licenza",
        TextKey::FooterForData => " per i dati Wikidata ",
        TextKey::FooterForCode => " per il codice",
        TextKey::TableTriplesAria => "Triple composto-taxon-riferimento",
        TextKey::OpenFullSizeDepiction => "Apri la rappresentazione a grandezza naturale",
        TextKey::OpenInWikidata => "Apri in Wikidata",
        TextKey::OpenInScholia => "Apri in Scholia",
        TextKey::OpenInCompoundScholia => "Apri il composto in Scholia",
        TextKey::OpenInTaxonScholia => "Apri il taxon in Scholia",
        TextKey::OpenInReferenceScholia => "Apri il riferimento in Scholia",
        TextKey::OpenDoi => "Apri DOI",
        TextKey::Statement => "Dichiarazione · Segnala",
        TextKey::SparqlQuery => "Query SPARQL",
        TextKey::CopySparqlQuery => "Copia query SPARQL",
        TextKey::ShowFailedQuery => {
            "Questa ricerca non è stata completata — mostra la query utilizzata"
        }
        TextKey::FailedQueryReconstructed => {
            "Ricostruita dai criteri di ricerca, quindi vicina alla query inviata anziché una copia identica. Modificala ed esegui di nuovo."
        }
        TextKey::StaleResults => {
            "I criteri di ricerca sono cambiati. Esegui di nuovo la ricerca per vedere i risultati."
        }
        TextKey::ViewInNetwork => "Vedi nella rete",
        TextKey::NetworkStarterHeading => "Esplora il grafo della conoscenza LOTUS",
        TextKey::NetworkStarterSubtitle => {
            "Apri una costellazione composto–taxon–riferimento interattiva, oppure esegui una ricerca rapida qui sotto."
        }
        TextKey::NetworkQuickSearchLabel => "Ricerca rapida entità",
        TextKey::NetworkQuickSearchPlaceholder => "Taxon, QID/SMILES del composto o DOI/QID…",
        TextKey::NetworkQuickSearchSubmit => "Esplora grafo",
        TextKey::NetworkQuickSearchKindLabel => "Tipo di entità",
        TextKey::NetworkStarterTitleBetaSitosterol => "β-Sitosterolo",
        TextKey::NetworkStarterDescBetaSitosterol => {
            "Fitosterolo diffuso (Q121802) tra i taxa vegetali riportati"
        }
        TextKey::NetworkStarterTitleGentianaGenus => "Gentiana (genere)",
        TextKey::NetworkStarterDescGentianaGenus => "Genziane alpine: secoiridoidi, xantoni e taxa",
        TextKey::NetworkStarterTitleGentianaLutea => "Letteratura su Gentiana lutea",
        TextKey::NetworkStarterDescGentianaLutea => {
            "Composti della genziana maggiore (Q158572) collegati agli articoli"
        }
        TextKey::NetworkStarterTitleIndole => "Sottostruttura indolo",
        TextKey::NetworkStarterDescIndole => {
            "Composti con anello indolico nei diversi taxa biologici"
        }
        TextKey::OpenAdvancedSearch => "Apri ricerca avanzata e filtri",
        TextKey::PreviousSearch => "Ricerca precedente",
        TextKey::TableAndFilters => "Tabella / Modifica filtri",
        TextKey::GraphProjectionLabel => "Vista grafo",
        TextKey::ProjectionAuto => "Auto",
        TextKey::ProjectionCompoundTaxon => "Composti ↔ Taxa",
        TextKey::ProjectionCompoundReference => "Composti ↔ Riferimenti",
        TextKey::ProjectionTaxonReference => "Taxa ↔ Riferimenti",
        TextKey::ProjectionTripartite => "Tutti e 3 i tipi",
        TextKey::GraphNodeSearchLabel => "Trova entità nel grafo",
        TextKey::GraphNodeSearchPlaceholder => "Trova nodo (tasto /)…",
        TextKey::GraphZoomIn => "Zoom +",
        TextKey::GraphZoomOut => "Zoom −",
        TextKey::GraphResetView => "Ripristina vista",
        TextKey::GraphPauseMotion => "Metti in pausa",
        TextKey::GraphResumeMotion => "Riprendi moto",
        TextKey::GraphDownloadPng => "Scarica PNG",
        TextKey::GraphNodeLimitLabel => "Limite nodi",
        TextKey::NetworkWorkspaceRegionAria => "Area di lavoro rete interattiva LOTUS",
        TextKey::NetworkControlsNavAria => "Controlli del grafo di rete",
        TextKey::NetworkInspectorRegionAria => "Ispettore entità e vicini collegati",
        TextKey::GraphCanvasAriaPrefix => "Rete interattiva composto–taxon–riferimento LOTUS",
        TextKey::GraphCanvasHint => {
            "Trascina per ruotare/spostare · Scorri per zoom · Clicca un nodo · Tasti: + − 0 Esc"
        }
        TextKey::GraphLegendAria => "Legenda delle entità del grafo",
        TextKey::GraphBackToOverview => "Torna alla panoramica",
        TextKey::GraphEgoBadgePrefix => "Vicinato focalizzato:",
        TextKey::GraphCappedNoticePrefix => "Mostra i primi",
        TextKey::GraphCappedNoticeSuffix => {
            "nodi connessi — usa Trova entità per focalizzare qualsiasi elemento."
        }
        TextKey::GraphNoOccurrenceEdges => {
            "Questi risultati non hanno collegamenti taxon o riferimento da proiettare in rete."
        }
        TextKey::GraphCenterNotInRows => {
            "L'entità focalizzata è esclusa dai filtri attuali della tabella."
        }
        TextKey::GraphWebglUnavailable => {
            "WebGL2 non è disponibile qui; esplora gli hub principali e i vicini nell'ispettore."
        }
        TextKey::GraphPngSaved => "Istantanea PNG salvata:",
        TextKey::GraphContextLost => "Contesto WebGL2 sospeso; ripristino…",
        TextKey::TopConnectedEntities => "Entità più connesse",
        TextKey::FocusNeighborhood => "Focalizza vicinato",
        TextKey::FilterTableToEntity => "Filtra la tabella su questo",
        TextKey::ExploreInLotus => "Esplora in LOTUS",
        TextKey::LinkedEntities => "Entità collegate",
        TextKey::CloseInspector => "Chiudi ispettore",
        TextKey::NodeDegreeLabel => "Collegamenti",
        TextKey::NodeOccurrencesLabel => "Occorrenze",
        TextKey::GraphCorroborationRefs => "rif",
        TextKey::GraphCorroborationTaxa => "taxa",
        TextKey::GraphCorroborationCompounds => "composti",
        TextKey::GraphSmilesLabel => "SMILES",
        TextKey::CopySmiles => "Copia SMILES",
        TextKey::GraphActiveFilters => "Filtri tabella attivi",
        TextKey::GraphMode3d => "3D",
        TextKey::GraphMode2d => "2D",
        TextKey::GraphViewModeAria => "Modalità dimensione grafo",
    }
}
