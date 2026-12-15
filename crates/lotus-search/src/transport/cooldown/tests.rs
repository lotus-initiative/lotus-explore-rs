// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `cooldown`, in their own file.

use super::*;

#[test]
fn a_refusal_cools_down_only_its_own_service() {
    let cooldowns = Cooldowns::new();
    cooldowns.note_refusal_at(Service::Qlever, Some(Duration::from_secs(46)), 1_000);
    assert_eq!(
        cooldowns.remaining_at(Service::Qlever, 2_000),
        Some(Duration::from_secs(45))
    );
    assert_eq!(cooldowns.remaining_at(Service::Wdqs, 2_000), None);
    assert_eq!(cooldowns.remaining_at(Service::Scholarly, 2_000), None);
    assert_eq!(cooldowns.remaining_at(Service::Qlever, 47_000), None);
}

#[test]
fn no_hint_uses_the_default_and_a_huge_hint_is_capped() {
    let cooldowns = Cooldowns::new();
    cooldowns.note_refusal_at(Service::Wdqs, None, 0);
    assert_eq!(
        cooldowns.remaining_at(Service::Wdqs, 0),
        Some(DEFAULT_COOLDOWN)
    );
    cooldowns.note_refusal_at(Service::Scholarly, Some(Duration::from_hours(24)), 0);
    assert_eq!(
        cooldowns.remaining_at(Service::Scholarly, 0),
        Some(MAX_COOLDOWN)
    );
}

#[test]
fn a_shorter_hint_does_not_shorten_a_running_cooldown() {
    let cooldowns = Cooldowns::new();
    cooldowns.note_refusal_at(Service::Qlever, Some(Duration::from_secs(600)), 0);
    cooldowns.note_refusal_at(Service::Qlever, Some(Duration::from_secs(5)), 0);
    assert_eq!(
        cooldowns.remaining_at(Service::Qlever, 0),
        Some(Duration::from_secs(600))
    );
}
