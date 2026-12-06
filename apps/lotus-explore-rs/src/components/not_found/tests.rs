// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for the 404 recovery route helper.

use super::home_recovery_route;
use lotus_explore_core::explore::url_codec::QueryParams;

#[test]
fn home_recovery_route_preserves_global_params_only() {
    let params = QueryParams::from([
        ("lang".to_string(), "fr".to_string()),
        ("dark_mode".to_string(), "true".to_string()),
        ("api_base".to_string(), "https://example.org".to_string()),
        ("taxon".to_string(), "Gentiana".to_string()),
    ]);
    let nav = home_recovery_route(&params).navigation_string();
    assert!(nav.contains("lang=fr"), "{nav}");
    assert!(nav.contains("dark_mode=true"), "{nav}");
    assert!(nav.contains("api_base="), "{nav}");
    assert!(!nav.contains("taxon="), "{nav}");
}
