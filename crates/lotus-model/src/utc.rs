// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Proleptic Gregorian UTC calendar conversion and RFC 3339 formatting/parsing.

use std::fmt;

use thiserror::Error;

const SECS_PER_DAY: i64 = 86_400;
const EPOCH_SHIFT_DAYS: i64 = 719_468;
const ERA_DAYS: i64 = 146_097;

/// Proleptic Gregorian UTC timestamp at whole-second resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UtcDateTime {
    /// Proleptic Gregorian year.
    pub year: i32,
    /// Calendar month in `1..=12`.
    pub month: u8,
    /// Day of month in `1..=31`.
    pub day: u8,
    /// Hour in `0..=23`.
    pub hour: u8,
    /// Minute in `0..=59`.
    pub minute: u8,
    /// Second in `0..=59`.
    pub second: u8,
}

/// Error returned when parsing an RFC 3339 timestamp fails.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("invalid RFC 3339 timestamp: {reason}")]
pub struct UtcParseError {
    reason: &'static str,
}

impl UtcParseError {
    const fn new(reason: &'static str) -> Self {
        Self { reason }
    }
}

impl UtcDateTime {
    /// Converts Unix epoch seconds (`1970-01-01T00:00:00Z`) into UTC calendar fields.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Euclidean remainder yields hour in 0..24 and minute/second in 0..60"
    )]
    pub const fn from_unix_seconds(secs: i64) -> Self {
        let days = secs.div_euclid(SECS_PER_DAY);
        let day_secs = secs.rem_euclid(SECS_PER_DAY);
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month,
            day,
            hour: (day_secs / 3_600) as u8,
            minute: ((day_secs % 3_600) / 60) as u8,
            second: (day_secs % 60) as u8,
        }
    }

    /// Formats as `YYYY-MM-DDTHH:MM:SSZ`.
    #[must_use]
    pub fn format_iso_utc(self) -> String {
        let mut out = String::with_capacity(20);
        let _ = write_iso_utc(self, &mut out);
        out
    }

    /// Formats as compact filename stamp `YYYYMMDDTHHMMSSZ`.
    #[must_use]
    pub fn format_compact_utc(self) -> String {
        use fmt::Write as _;
        let mut out = String::with_capacity(16);
        let _ = write_year(self.year, &mut out);
        let _ = write!(
            out,
            "{:02}{:02}T{:02}{:02}{:02}Z",
            self.month, self.day, self.hour, self.minute, self.second
        );
        out
    }

    /// Formats calendar date as `YYYY-MM-DD`.
    #[must_use]
    pub fn format_date(self) -> String {
        use fmt::Write as _;
        let mut out = String::with_capacity(10);
        let _ = write_year(self.year, &mut out);
        let _ = write!(out, "-{:02}-{:02}", self.month, self.day);
        out
    }

    /// Parses an RFC 3339 timestamp with `Z`/`z` or `±HH:MM` offset and normalizes to
    /// whole-second UTC.
    ///
    /// # Errors
    /// Returns `UtcParseError` for invalid syntax, out-of-range calendar/time values, or invalid
    /// offsets.
    pub fn parse_rfc3339_utc(input: &str) -> Result<Self, UtcParseError> {
        let bytes = input.as_bytes();
        if bytes.len() < 20 {
            return Err(UtcParseError::new("expected YYYY-MM-DDTHH:MM:SSZ"));
        }
        let Some(
            [
                y0,
                y1,
                y2,
                y3,
                b'-',
                m0,
                m1,
                b'-',
                d0,
                d1,
                b'T' | b't',
                h0,
                h1,
                b':',
                mi0,
                mi1,
                b':',
                s0,
                s1,
            ],
        ) = bytes.get(..19)
        else {
            return Err(UtcParseError::new(
                "expected YYYY-MM-DDTHH:MM:SS separators",
            ));
        };

        let year = i32::from(parse_four_digits(*y0, *y1, *y2, *y3)?);
        let month = parse_two_digits(*m0, *m1)?;
        let day = parse_two_digits(*d0, *d1)?;
        let hour = parse_two_digits(*h0, *h1)?;
        let minute = parse_two_digits(*mi0, *mi1)?;
        let second = parse_two_digits(*s0, *s1)?;

        if !(1..=12).contains(&month) {
            return Err(UtcParseError::new("month out of range"));
        }
        if day < 1 || day > month_length(year, month) {
            return Err(UtcParseError::new("day out of range"));
        }
        if hour > 23 || minute > 59 || second > 59 {
            return Err(UtcParseError::new("time component out of range"));
        }

        let tail = bytes.get(19..).unwrap_or_default();
        let tz_part = if let Some((&b'.', after_dot)) = tail.split_first() {
            let frac_count = after_dot
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            if frac_count == 0 {
                return Err(UtcParseError::new("empty fractional seconds"));
            }
            after_dot.get(frac_count..).unwrap_or_default()
        } else {
            tail
        };

        let offset_secs = parse_offset(tz_part)?;
        let days = days_from_civil(i64::from(year), i64::from(month), i64::from(day));
        let local_secs = days * SECS_PER_DAY
            + i64::from(hour) * 3_600
            + i64::from(minute) * 60
            + i64::from(second);
        Ok(Self::from_unix_seconds(local_secs - offset_secs))
    }
}

impl fmt::Display for UtcDateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_iso_utc(*self, f)
    }
}

fn write_iso_utc(dt: UtcDateTime, f: &mut impl fmt::Write) -> fmt::Result {
    write_year(dt.year, f)?;
    write!(
        f,
        "-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        dt.month, dt.day, dt.hour, dt.minute, dt.second
    )
}

fn write_year(year: i32, f: &mut impl fmt::Write) -> fmt::Result {
    if year < 0 {
        write!(f, "-{:04}", year.unsigned_abs())
    } else {
        write!(f, "{year:04}")
    }
}

/// Converts days since `1970-01-01` to the UTC calendar year, clamped to `0..=u16::MAX`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "year is clamped to 0..=u16::MAX before narrowing to u16"
)]
pub const fn year_from_days_since_epoch(days: i64) -> u16 {
    let (year, _, _) = civil_from_days(days);
    if year <= 0 {
        0
    } else if year >= u16::MAX as i32 {
        u16::MAX
    } else {
        year as u16
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "clamped era math keeps day-of-era non-negative and fields within target widths"
)]
const fn civil_from_days(days: i64) -> (i32, u8, u8) {
    const MIN_DAY: i64 = -700_000_000_000;
    const MAX_DAY: i64 = 700_000_000_000;
    let clamped = match days {
        ..=MIN_DAY => MIN_DAY,
        MAX_DAY.. => MAX_DAY,
        other => other,
    };
    let shifted = clamped + EPOCH_SHIFT_DAYS;
    let era = shifted.div_euclid(ERA_DAYS);
    let doe = (shifted - era * ERA_DAYS) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let base_year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 {
        (mp + 3) as u8
    } else {
        (mp - 9) as u8
    };
    let year = if month <= 2 { base_year + 1 } else { base_year };
    (year as i32, month, day)
}

const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let adjusted_year = if month <= 2 { year - 1 } else { year };
    let era = adjusted_year.div_euclid(400);
    let yoe = adjusted_year - era * 400;
    let march_month = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * march_month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * ERA_DAYS + doe - EPOCH_SHIFT_DAYS
}

const fn is_leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

const fn month_length(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

const fn parse_two_digits(hi: u8, lo: u8) -> Result<u8, UtcParseError> {
    if !hi.is_ascii_digit() || !lo.is_ascii_digit() {
        return Err(UtcParseError::new("expected ASCII digits"));
    }
    Ok((hi - b'0') * 10 + (lo - b'0'))
}

fn parse_four_digits(d0: u8, d1: u8, d2: u8, d3: u8) -> Result<u16, UtcParseError> {
    let mut acc = 0_u16;
    for byte in [d0, d1, d2, d3] {
        if !byte.is_ascii_digit() {
            return Err(UtcParseError::new("expected ASCII year digits"));
        }
        acc = acc * 10 + u16::from(byte - b'0');
    }
    Ok(acc)
}

fn parse_offset(slice: &[u8]) -> Result<i64, UtcParseError> {
    match slice {
        [b'Z' | b'z'] => Ok(0),
        [sign @ (b'+' | b'-'), h0, h1, b':', m0, m1] => {
            let hours = parse_two_digits(*h0, *h1)?;
            let minutes = parse_two_digits(*m0, *m1)?;
            if hours > 23 || minutes > 59 {
                return Err(UtcParseError::new("timezone offset out of range"));
            }
            let total = i64::from(hours) * 3_600 + i64::from(minutes) * 60;
            Ok(if *sign == b'-' { -total } else { total })
        }
        _ => Err(UtcParseError::new("expected Z or +HH:MM/-HH:MM offset")),
    }
}

#[cfg(test)]
mod tests;
