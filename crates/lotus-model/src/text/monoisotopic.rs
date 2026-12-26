// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! NIST monoisotopic relative atomic masses for naturally occurring elements.
//!
//! Values are the relative isotopic masses (in daltons, 12C = 12) of each
//! element's most abundant naturally occurring terrestrial isotope, from the
//! NIST *Atomic Weights and Isotopic Compositions* database. Purely synthetic
//! or short-lived radioactive elements without natural terrestrial isotopic
//! abundances (e.g. `Tc`, `Pm`, `Po`..`Ac`, `Pa`, `Np`..`Og`) are omitted.

/// Relative isotopic mass (Da) of the most abundant naturally occurring
/// terrestrial isotope for each element, sorted by symbol for binary search.
const MONOISOTOPIC_MASSES: &[(&str, f64)] = &[
    ("Ag", 106.905_091_6),
    ("Al", 26.981_538_53),
    ("Ar", 39.962_383_123_7),
    ("As", 74.921_594_57),
    ("Au", 196.966_569),
    ("B", 11.009_305_36),
    ("Ba", 137.905_247),
    ("Be", 9.012_183_065),
    ("Bi", 208.980_399),
    ("Br", 78.918_337_6),
    ("C", 12.0),
    ("Ca", 39.962_590_863),
    ("Cd", 113.903_365_09),
    ("Ce", 139.905_443_1),
    ("Cl", 34.968_852_682),
    ("Co", 58.933_194_29),
    ("Cr", 51.940_506_23),
    ("Cs", 132.905_452_0),
    ("Cu", 62.929_597_72),
    ("Dy", 163.929_181_9),
    ("Er", 165.930_299_5),
    ("Eu", 152.921_238_0),
    ("F", 18.998_403_162_73),
    ("Fe", 55.934_936_33),
    ("Ga", 68.925_573_5),
    ("Gd", 157.924_112_3),
    ("Ge", 73.921_177_761),
    ("H", 1.007_825_032_23),
    ("He", 4.002_603_254_13),
    ("Hf", 179.946_557_0),
    ("Hg", 201.970_643),
    ("Ho", 164.930_328_8),
    ("I", 126.904_471_9),
    ("In", 114.903_878_776),
    ("Ir", 192.962_921_6),
    ("K", 38.963_706_486_4),
    ("Kr", 83.911_497_728_2),
    ("La", 138.906_356_3),
    ("Li", 7.016_003_436_6),
    ("Lu", 174.940_775_2),
    ("Mg", 23.985_041_697),
    ("Mn", 54.938_043_91),
    ("Mo", 97.905_404_8),
    ("N", 14.003_074_004_43),
    ("Na", 22.989_769_282_0),
    ("Nb", 92.906_373_0),
    ("Nd", 141.907_729_0),
    ("Ne", 19.992_440_176_2),
    ("Ni", 57.935_342_41),
    ("O", 15.994_914_619_57),
    ("Os", 191.961_477_0),
    ("P", 30.973_761_998_42),
    ("Pb", 207.976_652),
    ("Pd", 105.903_480_4),
    ("Pr", 140.907_657_6),
    ("Pt", 194.964_791_7),
    ("Rb", 84.911_789_7),
    ("Re", 186.955_750_1),
    ("Rh", 102.905_498_0),
    ("Ru", 101.904_344_1),
    ("S", 31.972_071_174_4),
    ("Sb", 120.903_812_0),
    ("Sc", 44.955_908_28),
    ("Se", 79.916_521_8),
    ("Si", 27.976_926_534_65),
    ("Sm", 151.919_739_7),
    ("Sn", 119.902_201_63),
    ("Sr", 87.905_612_5),
    ("Ta", 180.947_996),
    ("Tb", 158.925_354_7),
    ("Te", 129.906_222_748),
    ("Th", 232.038_055_8),
    ("Ti", 47.947_941_98),
    ("Tl", 204.974_428),
    ("Tm", 168.934_217_9),
    ("U", 238.050_788_4),
    ("V", 50.943_957_04),
    ("W", 183.950_931),
    ("Xe", 131.904_155),
    ("Y", 88.905_840_3),
    ("Yb", 173.938_866_4),
    ("Zn", 63.929_142_01),
    ("Zr", 89.904_697_7),
];

/// Returns the monoisotopic relative atomic mass (Da) for `symbol`, or `None`
/// if the element lacks a natural terrestrial isotopic abundance.
pub(super) fn monoisotopic_element_mass(symbol: &str) -> Option<f64> {
    MONOISOTOPIC_MASSES
        .binary_search_by_key(&symbol, |&(el, _)| el)
        .ok()
        .and_then(|idx| MONOISOTOPIC_MASSES.get(idx))
        .map(|&(_, mass)| mass)
}
