// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use lotus_explore_core::explore::truncation::Reason;

pub fn err_api_not_configured() -> String {
    "L'API LOTUS non è configurata.".to_string()
}

pub fn err_taxon_too_long() -> String {
    "Il valore del taxon è troppo lungo. Mantienilo sotto i 500 caratteri.".to_string()
}

pub fn err_structure_too_long() -> String {
    "L'input della struttura è troppo lungo. Riduci il testo SMILES/Molfile.".to_string()
}

pub fn err_structure_not_a_molecule() -> String {
    "L'input della struttura non è una molecola valida.".to_string()
}

pub fn err_mass_out_of_range() -> String {
    "I valori di massa devono essere compresi tra 0 e 10000.".to_string()
}

pub fn err_mass_range_invalid() -> String {
    "La massa minima non può superare la massa massima.".to_string()
}

pub fn err_year_out_of_range() -> String {
    "L'anno è fuori dall'intervallo supportato.".to_string()
}

pub fn err_year_range_invalid() -> String {
    "L'anno iniziale non può superare l'anno finale.".to_string()
}

pub fn err_element_count_too_high() -> String {
    "I conteggi degli elementi della formula sono troppo alti.".to_string()
}

pub fn err_element_range_invalid() -> String {
    "Il minimo di un elemento della formula non può superare il massimo.".to_string()
}

pub fn err_similarity_threshold_invalid() -> String {
    "La soglia di similarità deve essere maggiore di 0.".to_string()
}

pub fn err_unsupported_format(fmt: &str) -> String {
    format!("Formato '{fmt}' non supportato. Usa csv, json o rdf.")
}

pub fn err_taxon_parse_failed(detail: &str) -> String {
    format!("Parsing del taxon non riuscito: {detail}")
}

pub fn err_query_stage_failed(stage: &str, detail: &str) -> String {
    format!("Fase di {stage} non riuscita: {detail}")
}

pub fn err_compound_not_found(input: &str) -> String {
    format!("Composto '{input}' non trovato in Wikidata.")
}

pub fn err_taxon_not_found(taxon: &str) -> String {
    format!("Taxon '{taxon}' non trovato in Wikidata.")
}

/// Un riferimento che Wikidata non conosce.
pub fn err_reference_not_found(input: &str) -> String {
    format!("Riferimento '{input}' non trovato in Wikidata.")
}

/// Un riferimento che non è né un QID né un DOI.
pub fn err_reference_not_an_identifier(input: &str) -> String {
    format!(
        "Un riferimento deve essere un QID di Wikidata o un DOI; '{input}' non è né l'uno né l'altro."
    )
}

pub fn warn_input_standardized(original: &str, normalized: &str) -> String {
    format!("Input standardizzato da '{original}' a '{normalized}'.")
}

/// The common-name notice. Says which property matched, because that is
/// the actionable part: P1843 rather than P225.
pub fn warn_taxon_common_name(name: &str, qid: &str) -> String {
    format!(
        "La ricerca per nome comune è sconsigliata: «{name}» è stato abbinato al taxon {qid} tramite il nome comune (P1843) anziché quello scientifico (P225)."
    )
}

/// The structure-resolved notice. Says which compound the name became,
/// because that is the actionable part: the search now runs against a
/// different structure than the one that was typed.
pub fn warn_compound_resolved(label: &str, qid: &str) -> String {
    format!("«{label}» è stato risolto nel composto {qid}, tramite InChIKey, etichetta o alias.")
}

pub fn warn_ambiguous_taxon(best_name: &str, best_qid: &str, names: &str) -> String {
    format!("Nome di taxon ambiguo; uso {best_name} ({best_qid}). Candidati: {names}")
}

/// More than one compound matched, and the one that was used is named.
///
/// Split from `warn_ambiguous_taxon` rather than shared: the reader's next move is
/// the same, but naming a compound "an ambiguous taxon name" points them at the
/// field they did not type into.
pub fn warn_ambiguous_compound(best_name: &str, best_qid: &str, names: &str) -> String {
    format!("Composto ambiguo; uso {best_name} ({best_qid}). Candidati: {names}")
}

pub fn warn_ambiguous_reference(best_qid: &str, names: &str) -> String {
    format!("Più riferimenti hanno questo DOI; uso {best_qid}. Candidati: {names}")
}

pub fn warn_structure_matches(searched: &str, names: &str) -> String {
    format!("La struttura corrisponde a {searched} composti, tutti cercati. Tra questi: {names}")
}

pub fn warn_structure_capped(searched: &str, names: &str) -> String {
    format!(
        "La struttura corrisponde a più di {searched} composti; ne vengono cercati solo {searched}, quindi il risultato è incompleto. Tra questi: {names}"
    )
}

/// La ricerca non nomina né struttura né taxon né riferimento, quindi scandisce
/// tutto LOTUS. Detto come fatto sulla scansione e non sulla risposta, perché i
/// filtri impostati restringono la risposta senza restringere la scansione.
pub fn warn_wdqs_fallback() -> String {
    "Query eseguita tramite Wikidata Query Service (fallback da QLever).".to_string()
}

pub fn warn_salt_or_mixture() -> String {
    "Rilevato SMILES multicomponente (.); valuta di cercare solo la struttura principale senza controioni o solventi."
        .to_string()
}

#[cfg(target_arch = "wasm32")]
pub const fn error_hint_memory() -> &'static str {
    "Risultato troppo grande per la memoria disponibile sul dispositivo."
}

/// Why the result set was cut short, in this locale.
///
/// `reason` is one of three classifications rather than the endpoint's own words.
/// `QLever`'s notice is English, so quoting it inside a translated sentence puts
/// a service diagnostic in the middle of the prose, and translating it means
/// translating a message another project may reword. An unrecognised reason is
/// reported as not-given rather than dropped: an unknown reason is still a
/// reason, and the reader still needs to know the answer was partial.
pub fn err_truncated_by_endpoint(reason: Reason) -> String {
    let reason = match reason {
        Reason::TimedOut => "la query ha esaurito il tempo",
        Reason::Cancelled => "la query è stata annullata",
        Reason::Other => "l'endpoint non l'ha precisato",
    };
    format!(
        "L'endpoint ha smesso di inviare prima che il risultato fosse completo: queste righe ne sono solo una parte e non vengono presentate come se fossero l'intera risposta. Motivo: {reason}. Riesegui la ricerca, oppure restringila."
    )
}
