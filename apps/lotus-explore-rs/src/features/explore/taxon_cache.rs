// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! In-process taxon name → resolution cache.
//!
//! The cached value is the whole resolution, not just the QID. Caching only the
//! QID makes the notice depend on the cache: the first run reports an ambiguous
//! name, the second — never re-reading the candidate list — cannot, so one query
//! tells the user two different things.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;

use lotus_explore_core::explore::error::LookupNotice;
use lotus_model::TaxonNameSource;

/// A resolved taxon name, together with the candidates that made it ambiguous.
///
/// `candidates` is empty when exactly one candidate matched; a non-empty list
/// is what [`LookupNotice::AmbiguousTaxon`] is reconstructed from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedTaxon {
    /// The chosen Wikidata QID.
    pub qid: String,
    /// The chosen candidate's display name, as the ambiguity notice shows it.
    pub label: String,
    /// Which of P225 and P1843 the name came from, which is what earns the
    /// common-name notice.
    pub source: TaxonNameSource,
    /// `"Name (QID)"` strings for the candidates offered, empty when unambiguous.
    pub candidates: Vec<String>,
}

impl CachedTaxon {
    /// The notices this resolution earns, in the order they apply.
    ///
    /// Same answer on every run, because the candidate list and the property it
    /// came from travel with the QID through the cache rather than being
    /// re-derived from a lookup that may not happen again.
    #[must_use]
    pub fn warnings(&self) -> Vec<LookupNotice> {
        let mut warnings = Vec::new();
        if self.source == TaxonNameSource::Common {
            warnings.push(LookupNotice::CommonName {
                chosen_name: self.label.clone(),
                chosen_qid: self.qid.clone(),
            });
        }
        if !self.candidates.is_empty() {
            warnings.push(LookupNotice::AmbiguousTaxon {
                chosen_name: self.label.clone(),
                chosen_qid: self.qid.clone(),
                candidates: self.candidates.clone(),
            });
        }
        warnings
    }
}

const MAX_CACHE_ENTRIES: usize = 512;

type TaxonCache = HashMap<String, CachedTaxon>;

thread_local! {
    static CACHE: RefCell<TaxonCache> = RefCell::new(HashMap::new());
    static NO_SCIENTIFIC: RefCell<std::collections::HashSet<String>> = RefCell::new(std::collections::HashSet::new());
    static UNRESOLVED: RefCell<std::collections::HashSet<String>> = RefCell::new(std::collections::HashSet::new());
}

fn normalize_key(name: &str) -> Cow<'_, str> {
    let trimmed = name.trim();
    if trimmed
        .bytes()
        .all(|b| b.is_ascii() && !b.is_ascii_uppercase())
    {
        Cow::Borrowed(trimmed)
    } else {
        Cow::Owned(trimmed.to_lowercase())
    }
}

/// Returns the cached resolution for the given taxon `name`, or `None` if not cached.
pub fn lookup(name: &str) -> Option<CachedTaxon> {
    let key = normalize_key(name);
    if key.is_empty() {
        return None;
    }
    CACHE.with(|cache| cache.borrow().get(key.as_ref()).cloned())
}

/// Whether `name` was already checked against `P225` and returned no scientific match.
pub fn has_no_scientific_match(name: &str) -> bool {
    let key = normalize_key(name);
    !key.is_empty() && NO_SCIENTIFIC.with(|set| set.borrow().contains(key.as_ref()))
}

/// Record that `name` matched no scientific name (`P225`), so a retry after a
/// transient failure on the common-name lookup does not re-send the scientific query.
pub fn record_no_scientific_match(name: &str) {
    let key = normalize_key(name);
    if !key.is_empty() {
        NO_SCIENTIFIC.with(|set| {
            let mut set = set.borrow_mut();
            if set.len() >= MAX_CACHE_ENTRIES && !set.contains(key.as_ref()) {
                set.clear();
            }
            set.insert(key.into_owned());
        });
    }
}

/// Whether `name` was already checked against both `P225` and `P1843` and matched nothing.
pub fn is_unresolved(name: &str) -> bool {
    let key = normalize_key(name);
    !key.is_empty() && UNRESOLVED.with(|set| set.borrow().contains(key.as_ref()))
}

/// Record that `name` matched neither a scientific nor a common name in Wikidata.
pub fn record_unresolved(name: &str) {
    let key = normalize_key(name);
    if !key.is_empty() {
        UNRESOLVED.with(|set| {
            let mut set = set.borrow_mut();
            if set.len() >= MAX_CACHE_ENTRIES && !set.contains(key.as_ref()) {
                set.clear();
            }
            set.insert(key.into_owned());
        });
    }
}

/// Stores `resolution` in the cache under the normalised form of `name`.
pub fn store(name: &str, resolution: &CachedTaxon) {
    let key = normalize_key(name);
    if key.is_empty() || resolution.qid.trim().is_empty() {
        return;
    }
    UNRESOLVED.with(|set| {
        set.borrow_mut().remove(key.as_ref());
    });
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= MAX_CACHE_ENTRIES && !cache.contains_key(key.as_ref()) {
            cache.clear();
        }
        cache.insert(key.into_owned(), resolution.clone());
    });
}

#[cfg(test)]
pub fn clear() {
    CACHE.with(|c| c.borrow_mut().clear());
    NO_SCIENTIFIC.with(|c| c.borrow_mut().clear());
    UNRESOLVED.with(|c| c.borrow_mut().clear());
}

#[cfg(test)]
#[path = "taxon_cache/tests.rs"]
mod tests;
