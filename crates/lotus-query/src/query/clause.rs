// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Mass, year, reference, formula, and limit SPARQL clause rewriters.

use std::fmt::Write as _;

use lotus_model::{ElementState, SearchCriteria, normalize_formula_subscripts, parse_formula};

use super::shared::{escape_sparql_string, fold_subscripts_sparql, sanitize_qid};

fn push_element_count_bind(out: &mut String, symbol: &str) -> String {
    let var = format!("?_count_{}", symbol.to_ascii_lowercase());
    let bare = format!(r"\\|{symbol}(\\||$|[^a-z0-9])");
    let counted = format!(r"\\|{symbol}([0-9]+)(\\||$|[^a-z0-9])");
    let _ = writeln!(
        out,
        concat!(
            "BIND(IF(REGEX(?_formula_tokens, \"{counted}\"), ",
            "xsd:integer(REPLACE(?_formula_tokens, \"^.*?{counted}.*\", \"$1\")), ",
            "IF(REGEX(?_formula_tokens, \"{bare}\"), 1, 0)) AS {var})",
        ),
        counted = counted,
        bare = bare,
        var = var,
    );
    var
}

/// The text an exact formula is compared as: the Hill form of a neutral
/// formula, so `HOCH2CH3` finds Wikidata's `C₂H₆O`; otherwise the input with
/// subscripts folded. Charged formulas keep their spelling, because Wikidata
/// writes their charge as a superscript the query does not fold.
fn hill_or_folded(compact: &str) -> String {
    parse_formula(compact)
        .filter(|formula| formula.charge() == 0)
        .map_or_else(
            || normalize_formula_subscripts(compact),
            |formula| formula.hill(),
        )
}

fn append_formula_clauses(criteria: &SearchCriteria, required: &mut String, filters: &mut String) {
    if !criteria.has_formula_filter() {
        return;
    }
    let _ = writeln!(required, "?c wdt:P274 ?compound_formula .");
    let _ = writeln!(filters, "FILTER(BOUND(?compound_formula))");
    let _ = writeln!(filters, "BIND(STR(?compound_formula) AS ?_formula_raw)");
    let _ = writeln!(
        filters,
        r#"BIND(REPLACE(?_formula_raw, "\\s+", "") AS ?_formula_nospace)"#
    );
    let _ = writeln!(
        filters,
        "BIND({} AS ?_formula_norm)",
        fold_subscripts_sparql("?_formula_nospace")
    );
    let _ = writeln!(
        filters,
        r#"BIND(REPLACE(?_formula_norm, "([A-Z])", "|$1") AS ?_formula_tokens)"#
    );

    let mut deferred = Vec::new();
    for (sym, lo, hi, cap) in criteria.element_ranges() {
        if lo > 0 || hi < cap {
            let var = push_element_count_bind(filters, sym);
            deferred.push(format!("FILTER({var} >= {lo} && {var} <= {hi})"));
        }
    }
    for (sym, state) in criteria.halogen_states() {
        match state {
            ElementState::Allowed => {}
            ElementState::Required => {
                let var = push_element_count_bind(filters, sym);
                deferred.push(format!("FILTER({var} > 0)"));
            }
            ElementState::Excluded => {
                let var = push_element_count_bind(filters, sym);
                deferred.push(format!("FILTER({var} = 0)"));
            }
        }
    }
    for clause in &deferred {
        let _ = writeln!(filters, "{clause}");
    }

    let compact: String = criteria
        .formula_exact
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    let normalized = hill_or_folded(&compact);
    if !normalized.is_empty() {
        let escaped = escape_sparql_string(&normalized);
        let _ = writeln!(filters, "FILTER(?_formula_norm = \"{escaped}\")");
    }
}

/// Injects active mass, year, reference, and formula filters into `base`.
#[must_use]
pub fn with_filters(base: &str, criteria: &SearchCriteria, year_max: u16) -> String {
    let mut required = String::new();
    let mut filters = String::new();

    if criteria.has_mass_filter() && criteria.mass_min.is_finite() && criteria.mass_max.is_finite()
    {
        let _ = writeln!(
            filters,
            "FILTER(?compound_mass >= {:.6} && ?compound_mass <= {:.6})",
            criteria.mass_min, criteria.mass_max
        );
        let _ = writeln!(required, "?c wdt:P2067 ?compound_mass .");
    }
    if criteria.has_year_filter(year_max) {
        let _ = writeln!(
            filters,
            "FILTER(BOUND(?ref_date) && YEAR(?ref_date) >= {} && YEAR(?ref_date) <= {})",
            criteria.year_min, criteria.year_max
        );
    }
    if let Some(qid) = sanitize_qid(&criteria.reference) {
        let _ = writeln!(required, "VALUES ?r {{ wd:{qid} }}");
        let _ = writeln!(filters, "FILTER(BOUND(?statement_id))");
    }
    append_formula_clauses(criteria, &mut required, &mut filters);

    if required.is_empty() && filters.is_empty() {
        return base.to_owned();
    }
    base.trim_end().strip_suffix('}').map_or_else(
        || format!("{base}\n{required}{filters}"),
        |head| format!("{head}\n{required}{filters}\n}}"),
    )
}

/// Appends a `LIMIT` clause to `base`, omitting it when `limit == usize::MAX`.
#[must_use]
pub fn limit_query(base: &str, limit: usize) -> String {
    let trimmed = base.trim_end();
    if limit == usize::MAX {
        trimmed.to_owned()
    } else {
        format!("{trimmed}\nLIMIT {limit}")
    }
}

/// Strips a trailing ASCII-case-insensitive `LIMIT <digits>` clause while keeping inner/offset
/// limits intact.
#[must_use]
pub fn strip_limit_clause(query: &str) -> String {
    let trimmed = query.trim_end();
    let digit_start = trimmed
        .rfind(|ch: char| !ch.is_ascii_digit())
        .map_or(0, |pos| {
            pos + trimmed
                .get(pos..)
                .and_then(|s| s.chars().next())
                .map_or(0, char::len_utf8)
        });
    let Some((before_digits, digits)) = trimmed.split_at_checked(digit_start) else {
        return query.to_owned();
    };
    if digits.is_empty() {
        return query.to_owned();
    }
    let before_num = before_digits.trim_end();
    if before_num.len() == before_digits.len() {
        return query.to_owned();
    }
    let Some(kw_pos) = before_num.len().checked_sub(5) else {
        return query.to_owned();
    };
    let Some((prefix, kw)) = before_num.split_at_checked(kw_pos) else {
        return query.to_owned();
    };
    let boundary_ok =
        prefix.is_empty() || prefix.chars().next_back().is_some_and(char::is_whitespace);
    if kw.eq_ignore_ascii_case("limit") && boundary_ok {
        prefix.trim_end().to_owned()
    } else {
        query.to_owned()
    }
}
