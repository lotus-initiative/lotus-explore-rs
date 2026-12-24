// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

use lotus_explore_core::explore::truncation::Reason;

pub fn err_api_not_configured() -> String {
    "Die LOTUS-API ist nicht konfiguriert.".to_string()
}

pub fn err_taxon_too_long() -> String {
    "Die Taxon-Eingabe ist zu lang. Bitte unter 500 Zeichen bleiben.".to_string()
}

pub fn err_structure_too_long() -> String {
    "Die Struktur-Eingabe ist zu lang. Bitte den SMILES/Molfile-Text kürzen.".to_string()
}

pub fn err_structure_not_a_molecule() -> String {
    "Die Struktur-Eingabe ist kein gültiges Molekül.".to_string()
}

pub fn err_mass_out_of_range() -> String {
    "Massenwerte müssen zwischen 0 und 10000 liegen.".to_string()
}

pub fn err_mass_range_invalid() -> String {
    "Die minimale Masse darf die maximale Masse nicht überschreiten.".to_string()
}

pub fn err_year_out_of_range() -> String {
    "Das Jahr liegt außerhalb des unterstützten Bereichs.".to_string()
}

pub fn err_year_range_invalid() -> String {
    "Das Startjahr darf nicht größer als das Endjahr sein.".to_string()
}

pub fn err_element_count_too_high() -> String {
    "Die Elementanzahl in der Formel ist zu hoch.".to_string()
}

pub fn err_element_range_invalid() -> String {
    "Das Elementminimum in der Formel darf das Maximum nicht überschreiten.".to_string()
}

pub fn err_similarity_threshold_invalid() -> String {
    "Der Ähnlichkeitsschwellenwert muss größer als 0 sein.".to_string()
}

pub fn err_unsupported_format(fmt: &str) -> String {
    format!("Nicht unterstütztes Format '{fmt}'. Verwenden Sie csv, json oder rdf.")
}

pub fn err_taxon_parse_failed(detail: &str) -> String {
    format!("Taxon-Parsing fehlgeschlagen: {detail}")
}

pub fn err_query_stage_failed(stage: &str, detail: &str) -> String {
    format!("Schritt {stage} fehlgeschlagen: {detail}")
}

pub fn err_compound_not_found(input: &str) -> String {
    format!("Verbindung „{input}“ nicht in Wikidata gefunden.")
}

pub fn err_taxon_not_found(taxon: &str) -> String {
    format!("Taxon '{taxon}' wurde in Wikidata nicht gefunden.")
}

/// Eine Referenz, die Wikidata nicht kennt.
pub fn err_reference_not_found(input: &str) -> String {
    format!("Referenz '{input}' in Wikidata nicht gefunden.")
}

/// Eine Referenz, die weder QID noch DOI ist.
pub fn err_reference_not_an_identifier(input: &str) -> String {
    format!(
        "Eine Referenz muss eine Wikidata-QID oder eine DOI sein; '{input}' ist keine von beiden."
    )
}

pub fn warn_input_standardized(original: &str, normalized: &str) -> String {
    format!("Eingabe von '{original}' zu '{normalized}' standardisiert.")
}

/// The common-name notice. Says which property matched, because that is
/// the actionable part: P1843 rather than P225.
pub fn warn_taxon_common_name(name: &str, qid: &str) -> String {
    format!(
        "Die Suche nach einem Trivialnamen wird nicht empfohlen: „{name}“ wurde Taxon {qid} über den Trivialnamen (P1843) zugeordnet, nicht über den wissenschaftlichen Namen (P225)."
    )
}

/// The structure-resolved notice. Says which compound the name became,
/// because that is the actionable part: the search now runs against a
/// different structure than the one that was typed.
pub fn warn_compound_resolved(label: &str, qid: &str) -> String {
    format!(
        "„{label}“ wurde zur Verbindung {qid} aufgelöst, über InChIKey, Bezeichnung oder Alias."
    )
}

pub fn warn_ambiguous_taxon(best_name: &str, best_qid: &str, names: &str) -> String {
    format!("Mehrdeutiger Taxonname; verwendet wird {best_name} ({best_qid}). Kandidaten: {names}")
}

/// More than one compound matched, and the one that was used is named.
///
/// Split from `warn_ambiguous_taxon` rather than shared: the reader's next move is
/// the same, but naming a compound "an ambiguous taxon name" points them at the
/// field they did not type into.
pub fn warn_ambiguous_compound(best_name: &str, best_qid: &str, names: &str) -> String {
    format!("Mehrdeutige Verbindung; verwendet wird {best_name} ({best_qid}). Kandidaten: {names}")
}

pub fn warn_ambiguous_reference(best_qid: &str, names: &str) -> String {
    format!("Mehrere Referenzen haben diese DOI; {best_qid} wird verwendet. Kandidaten: {names}")
}

pub fn warn_structure_matches(searched: &str, names: &str) -> String {
    format!(
        "Die Struktur entspricht {searched} Verbindungen, die alle durchsucht werden. Darunter: {names}"
    )
}

pub fn warn_structure_capped(searched: &str, names: &str) -> String {
    format!(
        "Die Struktur entspricht mehr als {searched} Verbindungen; nur {searched} davon werden durchsucht, das Ergebnis ist also unvollständig. Darunter: {names}"
    )
}

/// Die Suche nennt weder Struktur noch Taxon noch Referenz und durchsucht daher
/// ganz LOTUS. Als Aussage über den Durchlauf formuliert und nicht über die Antwort,
/// weil zusätzliche Filter die Antwort einengen, ohne den Durchlauf einzuengen.
pub fn warn_wdqs_fallback() -> String {
    "Abfrage über Wikidata Query Service ausgeführt (Fallback von QLever).".to_string()
}

pub fn warn_salt_or_mixture() -> String {
    "Mehrkomponenten-SMILES erkannt (.); erwägen Sie die Suche nur nach der Stammstruktur ohne Gegenionen oder Lösungsmittel."
        .to_string()
}

#[cfg(target_arch = "wasm32")]
pub const fn error_hint_memory() -> &'static str {
    "Ergebnis ist zu groß für den verfügbaren Gerätspeicher."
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
        Reason::TimedOut => "die Abfrage hat ihr Zeitbudget überschritten",
        Reason::Cancelled => "die Abfrage wurde abgebrochen",
        Reason::Other => "der Endpunkt nannte keinen Grund",
    };
    format!(
        "Der Endpunkt hat aufgehört zu senden, bevor das Ergebnis vollständig war: Diese Zeilen sind nur ein Teil der Antwort und werden nicht ausgegeben, als wären sie die ganze. Grund: {reason}. Suche erneut ausführen oder einschränken."
    )
}
