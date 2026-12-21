// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

//! The single clock boundary in the app.
//!
//! `lotus-model` is pure and accepts the calendar year as a parameter. Native
//! reads `std::time::SystemTime`; `wasm32` reads `js_sys::Date` because
//! `SystemTime::now` panics at runtime on `wasm32-unknown-unknown`.

/// The current instant, as an ISO-8601 stamp in UTC.
///
/// The export name and the metadata document both date themselves, and both
/// take the stamp from here rather than reading a clock of their own — the
/// domain crates cannot see one.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn now_iso8601() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};

    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    lotus_model::utc::UtcDateTime::from_unix_seconds(secs).format_iso_utc()
}

/// The current instant, from the browser's clock.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn now_iso8601() -> String {
    let millis = js_sys::Date::now();
    if !millis.is_finite() || !(0.0..=MAX_MILLIS).contains(&millis) {
        return format!("{FALLBACK_YEAR}-01-01T00:00:00Z");
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "guarded by the 0.0..=MAX_MILLIS range check above"
    )]
    let secs = (millis / 1000.0) as i64;
    lotus_model::utc::UtcDateTime::from_unix_seconds(secs).format_iso_utc()
}

/// The current calendar year.
///
/// Used for the default upper year bound on a publication date, so a reference
/// dated next year is not rejected before it is published, and as the upper
/// bound when deciding whether a year filter is doing anything.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn current_year() -> u16 {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0_i64, |d| {
            i64::try_from(d.as_secs()).unwrap_or(i64::MAX) / 86_400
        });
    lotus_model::utc::year_from_days_since_epoch(days)
}

/// The current calendar year, from the browser's clock.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn current_year() -> u16 {
    // `Date::now` is milliseconds since the epoch as an `f64`. It returns
    // `NaN` rather than throwing when there is no working clock, and `NaN`
    // would flow through the arithmetic below into a cast, which is defined to
    // yield 0 -- and a day count of 0 reads as 1970, which rejects every
    // reference as predating 1800 and returns an empty result set. That looks
    // like correct behaviour, so the guard is here rather than at the call
    // site.
    let millis = js_sys::Date::now();
    if !millis.is_finite() || !(0.0..=MAX_MILLIS).contains(&millis) {
        return FALLBACK_YEAR;
    }
    // Truncating is what we want, not rounding: the year is the year the current
    // instant falls in, and an instant one second before midnight UTC is still
    // the earlier year. The cast is guarded by the range check above, which puts
    // the value inside the range a `f64` represents exactly at this magnitude.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "guarded by the range check above; the fractional part is seconds"
    )]
    let days = (millis / 86_400_000.0) as i64;
    lotus_model::utc::year_from_days_since_epoch(days)
}

/// The largest millisecond timestamp the conversion above accepts.
///
/// Two bounds, and both matter. `f64` represents whole numbers exactly only
/// below 2^53, so a larger timestamp is not an exact count of milliseconds. And
/// the largest `i64` is about 9.2e18, which in milliseconds is 2.9e13 years --
///
/// far past any date a browser reports, so this is a guard against a tampered
/// or polyfilled `Date` rather than a real limit. Exceeding it is handled by the
/// fallback, which widens the search instead of emptying it.
#[cfg(target_arch = "wasm32")]
const MAX_MILLIS: f64 = 4_503_599_627_370_496.0; // 2^52

/// Used only when the host has no usable clock at all.
#[cfg(target_arch = "wasm32")]
const FALLBACK_YEAR: u16 = 9999;

#[cfg(test)]
#[path = "clock/tests.rs"]
mod tests;
