// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Per-column cell render functions for results-table rows.

/// An identifier under a cell's name: quiet monospace text, 24px tall for a
/// mouse and 44px for a finger. The caller adds the entity colour.
const ID_LINK_CLASS: &str = "inline-flex min-h-6 max-w-full items-center rounded-sm font-mono text-micro break-all hover:underline pointer-coarse:min-h-[44px] pointer-coarse:min-w-[44px] focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2";

/// The name a cell leads with, linked to its Wikidata item.
const NAME_LINK_CLASS: &str = "inline-flex min-h-6 items-center break-words font-medium leading-snug hover:underline pointer-coarse:min-h-[44px]";

mod compound;
mod numeric;
mod reference;
mod structure;
mod taxon;

pub(in crate::components::results_table::row_cells) use compound::compound_cell;
pub(in crate::components::results_table::row_cells) use numeric::{
    formula_cell, mass_cell, year_cell,
};
pub(in crate::components::results_table::row_cells) use reference::reference_cell;
pub(in crate::components::results_table::row_cells) use structure::structure_cell;
pub(in crate::components::results_table::row_cells) use taxon::taxon_cell;
