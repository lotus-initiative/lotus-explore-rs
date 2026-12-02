// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Structure conversion, mass and stereochemistry, all through the `RDKit`
//! bridge.
//!
//! One path, for every renderer. Branching on the target made a desktop window
//! differ from a browser: the HTTP branch (`api.naturalproducts.net`) answered
//! `Unsupported output format: isomericsmiles`, had no exact-mass endpoint, and
//! made the structure editor and the curation page disagree with the web build.
//!
//! A desktop window is a `WebView`, so `RDKit` runs in it as in a browser. What
//! native cannot do is call `web_sys` -- there is no `window` object to reach --
//! and `document::eval` works in both.

// Every function here awaits `document::eval`, which is a `WebView` round trip
// and so produces a future that is not `Send`. Each is called from a component's
// own single-threaded task.
#![expect(
    clippy::future_not_send,
    reason = "`document::eval` holds a WebView channel handle that is not `Send`"
)]

use lotus_curation::{CurationError, MassResolution};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub(super) struct ConvertFormatsResponse {
    pub(super) canonical_smiles: String,
    pub(super) isomeric_smiles: String,
    pub(super) inchi: String,
    pub(super) inchikey: String,
}

#[derive(Debug, Deserialize)]
struct RdkitConvertResponse {
    canonicalsmiles: String,
    isomericsmiles: String,
    inchi: String,
    inchikey: String,
}

/// Convert a SMILES string to the four identifiers curation needs.
///
/// # Errors
/// Returns a message if the bridge is unavailable, `RDKit` cannot read the
/// structure, or its answer does not parse.
pub(super) async fn convert_smiles(smiles: &str) -> Result<ConvertFormatsResponse, CurationError> {
    let value = super::http_client::rdkit_bridge_call("convert", smiles).await?;
    let parsed = serde_json::from_value::<RdkitConvertResponse>(value)
        .map_err(|e| CurationError::Parse(format!("rdkit.js convert parse error: {e}")))?;
    Ok(ConvertFormatsResponse {
        canonical_smiles: parsed.canonicalsmiles,
        isomeric_smiles: parsed.isomericsmiles,
        inchi: parsed.inchi,
        inchikey: parsed.inchikey,
    })
}

pub(super) fn parse_exact_mass_value(value: &serde_json::Value) -> Result<f64, CurationError> {
    value.as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
        CurationError::Parse("rdkit.js exactMass did not return a finite number".to_string())
    })
}

pub(super) fn parse_undefined_stereo_value(
    value: &serde_json::Value,
) -> Result<bool, CurationError> {
    value.as_bool().ok_or_else(|| {
        CurationError::Parse("rdkit.js hasUndefinedStereo did not return a boolean".to_string())
    })
}

/// The exact molecular mass, in daltons.
///
/// # Errors
/// Returns a message if the bridge is unavailable or `RDKit` does not report a
/// mass for the structure.
pub(super) async fn descriptor_mass(smiles: &str) -> Result<f64, CurationError> {
    let value = super::http_client::rdkit_bridge_call("exactMass", smiles).await?;
    parse_exact_mass_value(&value)
}

/// Whether `RDKit` reports the structure as having undefined stereocentres.
///
/// # Errors
/// Returns an error if the bridge is unavailable or returns a non-boolean payload.
pub(super) async fn has_undefined_stereo(smiles: &str) -> Result<bool, CurationError> {
    let value = super::http_client::rdkit_bridge_call("hasUndefinedStereo", smiles).await?;
    parse_undefined_stereo_value(&value)
}

/// The mass to record, falling back to the input structure.
///
/// A canonical SMILES can be one the mass service will not read -- a mixture, or
/// a structure the toolkit cannot kekulise -- while the input is fine. Trying the
/// input is cheap and turns a missing mass into a warning rather than a gap.
pub(super) async fn resolve_exact_mass(
    input_smiles: &str,
    canonical_smiles: &str,
) -> MassResolution {
    match descriptor_mass(canonical_smiles).await {
        Ok(value) => MassResolution {
            exact_mass: Some(value),
            warning: None,
        },
        Err(canonical_err) => {
            if canonical_smiles.trim() == input_smiles.trim() {
                return MassResolution {
                    exact_mass: None,
                    warning: Some(format!("Mass unavailable - {canonical_err}")),
                };
            }
            descriptor_mass(input_smiles).await.map_or_else(
                |input_err| MassResolution {
                    exact_mass: None,
                    warning: Some(format!(
                        "Mass unavailable - canonical: {canonical_err}; input: {input_err}"
                    )),
                },
                |value| MassResolution {
                    exact_mass: Some(value),
                    warning: None,
                },
            )
        }
    }
}

#[cfg(test)]
#[path = "chemical/tests.rs"]
mod tests;

#[cfg(test)]
pub use tests::extract_exact_mass_from_json;
