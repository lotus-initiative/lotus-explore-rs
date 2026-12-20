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

#[test]
fn each_service_has_its_own_storage_key() {
    let keys = [Service::Qlever, Service::Wdqs, Service::Scholarly]
        .map(|service| storage_key("lotus-explore-rs.cooldown.", service));
    assert_eq!(
        keys,
        [
            "lotus-explore-rs.cooldown.qlever",
            "lotus-explore-rs.cooldown.wdqs",
            "lotus-explore-rs.cooldown.wdqs-scholarly",
        ]
    );
}

#[test]
fn a_stored_value_is_parsed_and_capped() {
    let now = 5_000;
    assert_eq!(parse_stored("not a number", now), None);
    assert_eq!(parse_stored("", now), None);
    assert_eq!(parse_stored(" 1000 ", now), Some(1000));
    let far_future = parse_stored(&u64::MAX.to_string(), now).unwrap_or_default();
    let cap = u64::try_from(MAX_COOLDOWN.as_millis()).unwrap_or(u64::MAX);
    assert_eq!(
        far_future,
        now.saturating_add(cap),
        "a stored value must be capped relative to the supplied now_ms"
    );
}

#[test]
fn the_shared_set_is_persisted_and_a_plain_set_is_not() {
    assert!(SHARED.storage_prefix.is_some());
    assert!(Cooldowns::new().storage_prefix.is_none());
}

#[test]
fn the_clock_reads_wall_time_in_milliseconds() {
    // 2020-09-13, well before this code existed.
    assert!(now_ms() > 1_600_000_000_000);
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        });
    assert!(now_ms().abs_diff(wall) < 60_000);
}
