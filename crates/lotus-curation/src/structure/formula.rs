// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Pure `InChI` molecular formula extraction, subscript normalisation, and SMILES stereo stripping.

/// The molecular formula of the species a standard `InChI` describes.
///
/// `"InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3"` gives `Some("C2H6O")`.
///
/// The formula layer alone is the neutral parent. Charge (`/q`) and mobile
/// protons (`/p`) are separate layers, so choline (`/q+1`) and acetylsalicylate
/// (`/p-1`) would otherwise get the formula of a molecule they are not. For a
/// single component, the protons are added to the hydrogen count and the net
/// charge is written in superscript, as Wikidata's `P274` does: `C₅H₁₄NO⁺`,
/// `C₉H₇O₄⁻`. A multi-component formula (a salt) is returned as its layer.
#[must_use]
pub fn extract_formula_from_inchi(inchi: &str) -> Option<String> {
    let cleaned = inchi.trim();
    if !cleaned.starts_with("InChI=") {
        return None;
    }
    let mut layers = cleaned.split('/');
    let formula = layers.nth(1)?;
    if formula.is_empty() {
        return None;
    }
    if formula.contains('.') {
        return Some(formula.into());
    }
    let mut charge = 0_i32;
    let mut protons = 0_i32;
    for layer in layers {
        if layer.starts_with('f') || layer.starts_with('r') {
            break;
        }
        let (slot, value) = match layer.split_at_checked(1) {
            Some(("q", value)) => (&mut charge, value),
            Some(("p", value)) => (&mut protons, value),
            _ => continue,
        };
        let Ok(parsed) = value.parse() else {
            return Some(formula.into());
        };
        *slot = parsed;
    }
    if charge == 0 && protons == 0 {
        return Some(formula.into());
    }
    let Some(mut atoms) = flat_formula_atoms(formula) else {
        return Some(formula.into());
    };
    let hydrogens = atoms
        .iter()
        .find(|(element, _)| element == "H")
        .map_or(0, |(_, count)| i64::from(*count))
        + i64::from(protons);
    let Ok(hydrogens) = u32::try_from(hydrogens) else {
        return Some(formula.into());
    };
    atoms.retain(|(element, _)| element != "H");
    if hydrogens > 0 {
        // Hill order: hydrogen follows carbon, or sorts alphabetically without it.
        if atoms.iter().any(|(element, _)| element == "C") {
            atoms.insert(1.min(atoms.len()), ("H".to_owned(), hydrogens));
        } else {
            atoms.push(("H".to_owned(), hydrogens));
            atoms.sort_by(|left, right| left.0.cmp(&right.0));
        }
    }
    let mut out: String = atoms
        .iter()
        .map(|(element, count)| match count {
            1 => element.clone(),
            n => format!("{element}{n}"),
        })
        .collect();
    let Some(net_charge) = charge.checked_add(protons) else {
        return Some(formula.into());
    };
    out.push_str(&superscript_charge(net_charge));
    Some(out)
}

/// `(element, count)` pairs of a flat formula such as `C9H8O4`, or `None`
/// for anything with brackets, charges or isotopes.
fn flat_formula_atoms(formula: &str) -> Option<Vec<(String, u32)>> {
    let mut atoms = Vec::new();
    let mut chars = formula.chars().peekable();
    while let Some(first) = chars.next() {
        if !first.is_ascii_uppercase() {
            return None;
        }
        let mut element = String::from(first);
        while let Some(lower) = chars.next_if(char::is_ascii_lowercase) {
            element.push(lower);
        }
        let mut digits = String::new();
        while let Some(digit) = chars.next_if(char::is_ascii_digit) {
            digits.push(digit);
        }
        let count = if digits.is_empty() {
            1
        } else {
            digits.parse().ok()?
        };
        atoms.push((element, count));
    }
    Some(atoms)
}

/// A net charge in superscript, as `P274` writes it: `⁺`, `²⁻`; empty at zero.
fn superscript_charge(charge: i32) -> String {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    if charge == 0 {
        return String::new();
    }
    let magnitude = charge.unsigned_abs();
    let mut out = String::new();
    if magnitude > 1 {
        out.extend(
            magnitude
                .to_string()
                .bytes()
                .filter_map(|digit| DIGITS.get(usize::from(digit.wrapping_sub(b'0')))),
        );
    }
    out.push(if charge.is_positive() { '⁺' } else { '⁻' });
    out
}

/// Convert ASCII digits in a molecular formula to Unicode subscript digits as
/// stored in Wikidata `P274` (e.g. `"C2H6O"` -> `"C₂H₆O"`).
#[must_use]
pub fn normalize_formula_for_wikidata(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '0' => '₀',
            '1' => '₁',
            '2' => '₂',
            '3' => '₃',
            '4' => '₄',
            '5' => '₅',
            '6' => '₆',
            '7' => '₇',
            '8' => '₈',
            '9' => '₉',
            _ => ch,
        })
        .collect()
}

/// Whether a `SMILES` string carries tetrahedral (`@`) or double-bond (`/`, `\`)
/// stereochemistry markers.
#[must_use]
pub fn has_stereo_marks(smiles: &str) -> bool {
    smiles.contains('@') || smiles.contains('/') || smiles.contains('\\')
}

/// Strip stereo markers (`@`, `/`, `\`) and trailing CXSMILES (` |...|`) from a `SMILES` string.
///
/// Prepares the structure for non-isomeric canonical `SMILES` (`P233`) by unbracketing
/// unsubstituted chiral carbons (`[C@@H]`, `[C@H]`, `[C@@]`, `[C@]`, `[c@@H]`, `[c@H]`),
/// dropping `@`/`/`/`\` markers while leaving isotope/charge brackets intact, and preserving
/// strings beginning with `|` (such as `"|raw|"`).
#[must_use]
pub fn strip_stereo_marks(smiles: &str) -> String {
    let trimmed = smiles.trim();
    let core = trimmed
        .strip_suffix('|')
        .and_then(|prefix| prefix.rsplit_once(" |"))
        .filter(|(head, _)| !head.trim().is_empty())
        .map_or(trimmed, |(head, _)| head);
    let unbracketed = core
        .replace("[C@@H]", "C")
        .replace("[C@H]", "C")
        .replace("[C@@]", "C")
        .replace("[C@]", "C")
        .replace("[c@@H]", "c")
        .replace("[c@H]", "c");
    unbracketed
        .chars()
        .filter(|c| !matches!(c, '@' | '/' | '\\'))
        .collect()
}
