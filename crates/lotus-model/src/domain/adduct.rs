// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Mass-spectrometry ions: turning a measured m/z into a neutral mass range.
//!
//! LOTUS and `PubChem` imports store monoisotopic mass in Wikidata's `P2067`
//! (e.g. aspirin as 180.042 rather than 180.16), though individual Wikidata
//! items may carry average molecular weight. An m/z read from a spectrum is
//! converted to the neutral monoisotopic mass and filtered against `P2067`.

use super::request::ChargedMass;

/// Mass of an electron, in daltons.
const ELECTRON: f64 = 0.000_548_579_909;
/// Mass of a proton, in daltons.
const PROTON: f64 = 1.007_276_466_6;

/// One ion type: how many molecules, what was added or lost, and the charge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Adduct {
    /// The usual notation, such as `[M+H]+`.
    pub name: &'static str,
    /// Molecules in the ion (2 for a dimer such as `[2M+H]+`).
    pub molecules: u8,
    /// Mass added to the molecules, net of electrons, in daltons; negative
    /// for a loss.
    pub delta: f64,
    /// Signed charge of the ion.
    pub charge: i8,
}

/// The common electrospray ions, positive mode first.
pub const ADDUCTS: [Adduct; 12] = [
    Adduct {
        name: "[M+H]+",
        molecules: 1,
        delta: PROTON,
        charge: 1,
    },
    Adduct {
        name: "[M+Na]+",
        molecules: 1,
        delta: 22.989_769_28 - ELECTRON,
        charge: 1,
    },
    Adduct {
        name: "[M+K]+",
        molecules: 1,
        delta: 38.963_706_49 - ELECTRON,
        charge: 1,
    },
    Adduct {
        name: "[M+NH4]+",
        molecules: 1,
        delta: 18.034_374_13 - ELECTRON,
        charge: 1,
    },
    Adduct {
        name: "[M+H-H2O]+",
        molecules: 1,
        delta: PROTON - 18.010_564_68,
        charge: 1,
    },
    Adduct {
        name: "[M+2H]2+",
        molecules: 1,
        delta: 2.0 * PROTON,
        charge: 2,
    },
    Adduct {
        name: "[2M+H]+",
        molecules: 2,
        delta: PROTON,
        charge: 1,
    },
    Adduct {
        name: "[M]+",
        molecules: 1,
        delta: -ELECTRON,
        charge: 1,
    },
    Adduct {
        name: "[M-H]-",
        molecules: 1,
        delta: -PROTON,
        charge: -1,
    },
    Adduct {
        name: "[M+Cl]-",
        molecules: 1,
        delta: 34.968_852_68 + ELECTRON,
        charge: -1,
    },
    Adduct {
        name: "[M+HCOO]-",
        molecules: 1,
        delta: 44.997_654_0 + ELECTRON,
        charge: -1,
    },
    Adduct {
        name: "[2M-H]-",
        molecules: 2,
        delta: -PROTON,
        charge: -1,
    },
];

impl Adduct {
    /// Looks an ion up by its notation, ignoring ASCII case and whitespace
    /// (`[m+na]+`, `M+Na`), or `None` when it is not one of [`ADDUCTS`].
    ///
    /// Explicit brackets or charge suffixes are matched strictly so `[M+H]-`
    /// and `[M+2H]+` never alias to an ion of a different polarity or charge.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let bare_input = !name.contains(['[', ']']);
        ADDUCTS.iter().copied().find(|adduct| {
            eq_squeezed_ascii(adduct.name, name)
                || (bare_input && eq_squeezed_ascii(bare(adduct.name), name))
        })
    }

    /// The m/z this ion has for a molecule of neutral monoisotopic mass `mass`.
    #[must_use]
    pub fn mz(&self, mass: f64) -> f64 {
        f64::from(self.molecules).mul_add(mass, self.delta) / f64::from(self.charge.unsigned_abs())
    }

    /// The m/z this ion has for a molecule of mass `mass` and net charge
    /// `charge`, or `None` when that molecule does not form it.
    ///
    /// `P2067` of a cation is the mass of the cation itself, so a singly
    /// charged one is seen as `[M]+` at exactly that mass, and the ions that
    /// charge a neutral molecule do not apply to it.
    #[must_use]
    pub fn mz_of_charged(&self, mass: f64, charge: i32) -> Option<f64> {
        match charge {
            0 => Some(self.mz(mass)),
            1 if self.name == "[M]+" => Some(mass),
            _ => None,
        }
    }

    /// The neutral monoisotopic mass of the molecule an ion of m/z `mz` came from.
    #[must_use]
    pub fn neutral_mass(&self, mz: f64) -> f64 {
        mz.mul_add(f64::from(self.charge.unsigned_abs()), -self.delta) / f64::from(self.molecules)
    }

    /// How a compound that is itself charged is matched to this ion at m/z `mz`
    /// within `ppm`: as itself for `[M]+`, and not at all otherwise.
    #[must_use]
    pub fn charged_mass(&self, mz: f64, ppm: f64) -> ChargedMass {
        if self.name == "[M]+" {
            let tolerance = mz * ppm / 1e6;
            ChargedMass::Cation {
                min: mz - tolerance,
                max: mz + tolerance,
            }
        } else {
            ChargedMass::Excluded
        }
    }

    /// The neutral mass range an m/z measured within `ppm` parts per million
    /// can come from, as `(min, max)`; `None` for a non-positive or
    /// non-finite m/z, tolerance, or resulting neutral mass.
    #[must_use]
    pub fn neutral_mass_range(&self, mz: f64, ppm: f64) -> Option<(f64, f64)> {
        if !(mz.is_finite() && mz > 0.0 && ppm.is_finite() && ppm >= 0.0) {
            return None;
        }
        let tolerance = mz * ppm / 1e6;
        let low = self.neutral_mass(mz - tolerance);
        let high = self.neutral_mass(mz + tolerance);
        (low.is_finite() && high.is_finite() && low > 0.0).then_some((low, high))
    }
}

fn eq_squeezed_ascii(left: &str, right: &str) -> bool {
    let l = left
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| ch.to_ascii_uppercase());
    let mut r = right
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| ch.to_ascii_uppercase());
    l.eq(r.by_ref()) && r.next().is_none()
}

/// `[M+Na]+` -> `M+Na`. Applied only to canonical entries in [`ADDUCTS`].
fn bare(text: &str) -> &str {
    let inner = text.trim_start_matches('[');
    inner.split(']').next().unwrap_or(inner)
}

#[cfg(test)]
mod tests;
