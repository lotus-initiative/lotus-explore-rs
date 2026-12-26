// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Molecular formula parsing into element counts and Hill notation.
//!
//! Wikidata writes `P274` with Unicode subscripts and superscript charges
//! (`C₁₅H₁₀O₇`, `C₅H₆N⁺`), people type ASCII (`C15H10O7`, `CuSO4·5H2O`).
//! Both read here into the same [`Formula`], so a comparison is by element
//! counts, never by text: `C6H` does not match `C16H…`, a hydrate counts
//! its water, and `(CH3)2` counts two carbons.

use std::cmp::Ordering;
use std::fmt::{self, Write as _};

/// Every element symbol, `H` to `Og`.
const ELEMENTS: [&str; 118] = [
    "H", "He", "Li", "Be", "B", "C", "N", "O", "F", "Ne", "Na", "Mg", "Al", "Si", "P", "S", "Cl",
    "Ar", "K", "Ca", "Sc", "Ti", "V", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn", "Ga", "Ge", "As",
    "Se", "Br", "Kr", "Rb", "Sr", "Y", "Zr", "Nb", "Mo", "Tc", "Ru", "Rh", "Pd", "Ag", "Cd", "In",
    "Sn", "Sb", "Te", "I", "Xe", "Cs", "Ba", "La", "Ce", "Pr", "Nd", "Pm", "Sm", "Eu", "Gd", "Tb",
    "Dy", "Ho", "Er", "Tm", "Yb", "Lu", "Hf", "Ta", "W", "Re", "Os", "Ir", "Pt", "Au", "Hg", "Tl",
    "Pb", "Bi", "Po", "At", "Rn", "Fr", "Ra", "Ac", "Th", "Pa", "U", "Np", "Pu", "Am", "Cm", "Bk",
    "Cf", "Es", "Fm", "Md", "No", "Lr", "Rf", "Db", "Sg", "Bh", "Hs", "Mt", "Ds", "Rg", "Cn", "Nh",
    "Fl", "Mc", "Lv", "Ts", "Og",
];

/// Characters that join the parts of an adduct or a hydrate (`CuSO4·5H2O`).
const PART_SEPARATORS: [char; 5] = ['.', '·', '•', '⋅', '*'];

/// A molecular formula as element counts in Hill order, plus a net charge.
///
/// Isotope labels are dropped and deuterium and tritium count as hydrogen,
/// as in Wikidata's own `P274` values.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Formula {
    atoms: Vec<(&'static str, u32)>,
    charge: i32,
}

impl Formula {
    /// Element counts in Hill order: carbon, then hydrogen, then the rest
    /// alphabetically; without carbon, every element alphabetically.
    #[must_use]
    pub fn atoms(&self) -> &[(&'static str, u32)] {
        &self.atoms
    }

    /// How many atoms of `symbol` the formula holds (0 when absent).
    #[must_use]
    pub fn count(&self, symbol: &str) -> u32 {
        self.atoms
            .iter()
            .find(|(element, _)| *element == symbol)
            .map_or(0, |&(_, count)| count)
    }

    /// Net charge (0 for a neutral formula).
    #[must_use]
    pub const fn charge(&self) -> i32 {
        self.charge
    }

    /// The canonical ASCII Hill string, such as `C6H12O6` or `C5H6N+`.
    #[must_use]
    pub fn hill(&self) -> String {
        self.to_string()
    }

    /// Exact monoisotopic mass in daltons using the NIST *Atomic Weights and
    /// Isotopic Compositions* relative isotopic masses and CODATA electron-mass
    /// adjustment (`-charge * m_e`), matching Wikidata `P2067` for organic ions
    /// (e.g. berberine `C20H18NO4+` = `336.123034 Da`) and [`crate::Adduct::mz_of_charged`].
    ///
    /// Returns `None` when any element lacks a natural terrestrial isotopic
    /// abundance (such as `Tc` or `Pm`) or when the adjusted mass is non-positive
    /// or non-finite.
    #[must_use]
    pub fn monoisotopic_mass(&self) -> Option<f64> {
        let mut total = 0.0_f64;
        for &(symbol, count) in &self.atoms {
            let mass = super::monoisotopic::monoisotopic_element_mass(symbol)?;
            total = f64::from(count).mul_add(mass, total);
        }
        let adjusted = (-f64::from(self.charge)).mul_add(crate::ELECTRON_MASS_DA, total);
        (adjusted.is_finite() && adjusted > 0.0).then_some(adjusted)
    }

    fn from_counts(counts: Vec<(&'static str, u32)>, charge: i32) -> Self {
        let has_carbon = counts.iter().any(|(element, _)| *element == "C");
        let mut atoms = counts;
        atoms.sort_by(|left, right| hill_cmp(left.0, right.0, has_carbon));
        Self { atoms, charge }
    }
}

impl fmt::Display for Formula {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for &(element, count) in &self.atoms {
            f.write_str(element)?;
            if count != 1 {
                write!(f, "{count}")?;
            }
        }
        match self.charge.unsigned_abs() {
            0 => {}
            1 => f.write_char(sign_char(self.charge))?,
            magnitude => write!(f, "{magnitude}{}", sign_char(self.charge))?,
        }
        Ok(())
    }
}

/// Orders formulas element by element in Hill order, then by count, so
/// `C6H12O6` sorts before `C10H…` and `C9H8O4` after `C6H…`.
impl Ord for Formula {
    fn cmp(&self, other: &Self) -> Ordering {
        for (left, right) in self.atoms.iter().zip(&other.atoms) {
            let order = sort_rank(left.0)
                .cmp(&sort_rank(right.0))
                .then_with(|| left.0.cmp(right.0))
                .then_with(|| left.1.cmp(&right.1));
            if order.is_ne() {
                return order;
            }
        }
        self.atoms
            .len()
            .cmp(&other.atoms.len())
            .then_with(|| self.charge.cmp(&other.charge))
    }
}

impl PartialOrd for Formula {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

const fn sign_char(charge: i32) -> char {
    if charge.is_negative() { '-' } else { '+' }
}

/// Carbon first, hydrogen second, the rest after; used for sorting across
/// formulas, which need one order whether or not they contain carbon.
fn sort_rank(symbol: &str) -> u8 {
    match symbol {
        "C" => 0,
        "H" => 1,
        _ => 2,
    }
}

fn hill_cmp(left: &str, right: &str, has_carbon: bool) -> Ordering {
    if has_carbon {
        sort_rank(left)
            .cmp(&sort_rank(right))
            .then_with(|| left.cmp(right))
    } else {
        left.cmp(right)
    }
}

/// A formula typed into a filter, which may name only some elements.
///
/// Every element it names must have exactly that count in a matching
/// formula, and elements it does not name are free: `C15H24` matches
/// `C15H24O` and `C15H24O2`, never `C16H…`. A charge is checked only when
/// the query states one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaQuery {
    formula: Formula,
}

impl FormulaQuery {
    /// Parses a filter input, or `None` when it is not a formula.
    #[must_use]
    pub fn parse(input: &str) -> Option<Self> {
        parse_formula(input).map(|formula| Self { formula })
    }

    /// True when `candidate` has the queried count of every queried element.
    #[must_use]
    pub fn matches(&self, candidate: &Formula) -> bool {
        (self.formula.charge == 0 || self.formula.charge == candidate.charge)
            && self
                .formula
                .atoms
                .iter()
                .all(|&(element, wanted)| candidate.count(element) == wanted)
    }
}

fn element_symbol(text: &str) -> Option<&'static str> {
    match text {
        "D" | "T" => Some("H"),
        _ => ELEMENTS.iter().copied().find(|symbol| *symbol == text),
    }
}

/// Parses a molecular formula, or `None` when the text is not one.
///
/// Accepts ASCII or Unicode subscript counts, nested `(…)` and `[…]` groups,
/// hydrate and adduct parts joined by `.`, `·` or `*` with a leading
/// multiplier (`·5H2O`), isotope labels (`¹³C`, `[13C]`), `D` and `T`, and a
/// trailing charge per part (`+`, `2-`, `+2`, `⁺`, `²⁻`, `^2+`).
#[must_use]
pub fn parse_formula(input: &str) -> Option<Formula> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut counts: Vec<(&'static str, u32)> = Vec::new();
    let mut charge = 0i32;
    for part in trimmed.split(|ch| PART_SEPARATORS.contains(&ch)) {
        let part = part.trim();
        let (part_counts, part_charge) = parse_part(part)?;
        for (element, count) in part_counts {
            add_count(&mut counts, element, count)?;
        }
        charge = charge.checked_add(part_charge)?;
    }
    (!counts.is_empty()).then(|| Formula::from_counts(counts, charge))
}

fn add_count(
    counts: &mut Vec<(&'static str, u32)>,
    element: &'static str,
    count: u32,
) -> Option<()> {
    if let Some(entry) = counts.iter_mut().find(|(symbol, _)| *symbol == element) {
        entry.1 = entry.1.checked_add(count)?;
    } else {
        counts.push((element, count));
    }
    Some(())
}

type Counts = Vec<(&'static str, u32)>;

fn parse_part(part: &str) -> Option<(Counts, i32)> {
    let mut cursor = Cursor {
        input: part,
        pos: 0,
    };
    let multiplier = cursor.ascii_number().ok()?.unwrap_or(1);
    let counts = cursor.sequence(None)?;
    let charge = cursor.charge()?;
    if cursor.pos != part.len() || counts.is_empty() || multiplier == 0 {
        return None;
    }
    let scaled = counts
        .into_iter()
        .map(|(element, count)| count.checked_mul(multiplier).map(|n| (element, n)))
        .collect::<Option<Counts>>()?;
    let charge = charge.checked_mul(i32::try_from(multiplier).ok()?)?;
    Some((scaled, charge))
}

struct Cursor<'a> {
    input: &'a str,
    pos: usize,
}

impl Cursor<'_> {
    fn rest(&self) -> &str {
        self.input.get(self.pos..).unwrap_or_default()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    const fn bump_char(&mut self, ch: char) {
        self.pos = self.pos.saturating_add(ch.len_utf8());
    }

    /// Reads consecutive digits accepted by `digit`.
    ///
    /// Returns `Ok(None)` when no digit is present, `Ok(Some(n))` on success,
    /// and `Err(())` on `u32` overflow.
    fn digits(&mut self, digit: fn(char) -> Option<u32>) -> Result<Option<u32>, ()> {
        let mut iter = self.rest().chars();
        let mut value = 0u32;
        let mut saw_any = false;
        let mut consumed = 0usize;
        for ch in &mut iter {
            let Some(d) = digit(ch) else {
                break;
            };
            saw_any = true;
            consumed = consumed.saturating_add(ch.len_utf8());
            value = value
                .checked_mul(10)
                .and_then(|v| v.checked_add(d))
                .ok_or(())?;
        }
        if !saw_any {
            return Ok(None);
        }
        self.pos = self.pos.saturating_add(consumed);
        Ok(Some(value))
    }

    fn ascii_number(&mut self) -> Result<Option<u32>, ()> {
        self.digits(|ch| ch.to_digit(10))
    }

    /// A count after an atom or group: ASCII or subscript digits, at least 1.
    fn count(&mut self) -> Option<u32> {
        match self.digits(|ch| ch.to_digit(10).or_else(|| subscript_digit(ch))) {
            Ok(None) => Some(1),
            Ok(Some(0)) | Err(()) => None,
            Ok(Some(n)) => Some(n),
        }
    }

    /// Reads atoms and groups until `closer` (consumed) or a charge or the end.
    fn sequence(&mut self, closer: Option<char>) -> Option<Counts> {
        let mut counts = Counts::new();
        loop {
            let before = self.pos;
            let Some(ch) = self.peek() else {
                return closer.is_none().then_some(counts);
            };
            if Some(ch) == closer {
                self.bump_char(ch);
                return Some(counts);
            }
            match ch {
                '(' | '[' => {
                    self.bump_char(ch);
                    if ch == '[' && self.peek().is_some_and(|c| c.is_ascii_digit()) {
                        // `[13C]`: a leading number inside brackets is an isotope label.
                        let _ = self.ascii_number().ok()?;
                    }
                    let inner = self.sequence(Some(if ch == '(' { ')' } else { ']' }))?;
                    if inner.is_empty() {
                        return None;
                    }
                    let times = self.count()?;
                    for (element, count) in inner {
                        add_count(&mut counts, element, count.checked_mul(times)?)?;
                    }
                }
                _ if superscript_digit(ch).is_some() && self.isotope_follows() => {
                    let _ = self.digits(superscript_digit).ok()?;
                }
                'A'..='Z' => {
                    let element = self.element()?;
                    let times = self.count()?;
                    add_count(&mut counts, element, times)?;
                }
                // Anything else ends the atoms: at the top level it must be a
                // charge, which `parse_part` checks reads to the end; inside a
                // group it is an error.
                _ if closer.is_none() => return Some(counts),
                _ => return None,
            }
            // A pass that consumed nothing would repeat forever.
            if self.pos == before {
                return None;
            }
        }
    }

    /// True when superscript digits at the cursor are followed by an atom.
    fn isotope_follows(&self) -> bool {
        let chars = self.rest().chars();
        for ch in chars {
            if superscript_digit(ch).is_none() {
                return ch.is_ascii_uppercase();
            }
        }
        false
    }

    fn element(&mut self) -> Option<&'static str> {
        let rest = self.rest();
        if let Some(pair) = rest.get(..2)
            && pair.as_bytes().get(1).is_some_and(u8::is_ascii_lowercase)
            && let Some(symbol) = element_symbol(pair)
        {
            self.pos = self.pos.saturating_add(2);
            return Some(symbol);
        }
        let first = rest.chars().next()?;
        let symbol = element_symbol(first.encode_utf8(&mut [0u8; 4]))?;
        self.bump_char(first);
        Some(symbol)
    }

    /// A trailing charge: `+`, `++`, `2-`, `+2`, `^2+`, `⁺`, `²⁻`; 0 when absent.
    fn charge(&mut self) -> Option<i32> {
        let has_caret = self.peek() == Some('^');
        if has_caret {
            self.bump_char('^');
        }
        let leading = match self.digits(superscript_digit) {
            Ok(Some(n)) => Some(n),
            Ok(None) => self.ascii_number().ok()?,
            Err(()) => return None,
        };
        let mut signs = 0i32;
        let mut sign = 0i32;
        while let Some(ch) = self.peek() {
            let Some(s) = charge_sign(ch) else {
                break;
            };
            if sign != 0 && s != sign {
                return None;
            }
            sign = s;
            signs = signs.checked_add(1)?;
            self.bump_char(ch);
        }
        if sign == 0 {
            return (!has_caret && leading.is_none()).then_some(0);
        }
        let trailing = self.ascii_number().ok()?;
        let magnitude = match (leading, trailing) {
            (Some(n), None) | (None, Some(n)) if signs == 1 && n > 0 => i32::try_from(n).ok()?,
            (None, None) => signs,
            _ => return None,
        };
        sign.checked_mul(magnitude)
    }
}

const fn charge_sign(ch: char) -> Option<i32> {
    match ch {
        '+' | '⁺' => Some(1),
        '-' | '−' | '⁻' => Some(-1),
        _ => None,
    }
}

fn subscript_digit(ch: char) -> Option<u32> {
    ('₀'..='₉')
        .contains(&ch)
        .then(|| u32::from(ch) - u32::from('₀'))
}

const fn superscript_digit(ch: char) -> Option<u32> {
    match ch {
        '⁰' => Some(0),
        '¹' => Some(1),
        '²' => Some(2),
        '³' => Some(3),
        '⁴'..='⁹' => Some(ch as u32 - '⁴' as u32 + 4),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
