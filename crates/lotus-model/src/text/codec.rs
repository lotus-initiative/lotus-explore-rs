// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Lowercase hex encoding and RFC 3986 percent-encoding codecs.

use std::borrow::Cow;

use super::{hex_char, hex_value};

/// Appends lowercase hexadecimal pairs for every byte in `bytes` to `out`.
pub fn push_hex_lower(out: &mut String, bytes: &[u8]) {
    out.reserve(bytes.len() * 2);
    for &byte in bytes {
        out.push(hex_char(byte >> 4, false));
        out.push(hex_char(byte, false));
    }
}

/// Encodes `bytes` as a lowercase hexadecimal string.
#[must_use]
pub fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    push_hex_lower(&mut out, bytes);
    out
}

const fn is_rfc3986_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~')
}

/// Percent-encodes bytes outside the RFC 3986 unreserved set using uppercase hex.
#[must_use]
pub fn percent_encode(input: &str) -> Cow<'_, str> {
    if input.bytes().all(is_rfc3986_unreserved) {
        return Cow::Borrowed(input);
    }
    let mut out = String::new();
    for byte in input.bytes() {
        if is_rfc3986_unreserved(byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(hex_char(byte >> 4, true));
            out.push(hex_char(byte, true));
        }
    }
    Cow::Owned(out)
}

/// Decodes `%XX` hex escapes into UTF-8, preserving incomplete or invalid `%` sequences verbatim.
///
/// # Errors
/// Returns `FromUtf8Error` if the decoded byte sequence is not valid UTF-8.
pub fn percent_decode(input: &str) -> Result<Cow<'_, str>, std::string::FromUtf8Error> {
    if !input.as_bytes().contains(&b'%') {
        return Ok(Cow::Borrowed(input));
    }
    let mut decoded = Vec::new();
    let mut cursor = input.as_bytes();
    while let Some((&head, rest)) = cursor.split_first() {
        if head == b'%'
            && let [hi_b, lo_b, tail @ ..] = rest
            && let (Some(hi), Some(lo)) = (hex_value(*hi_b), hex_value(*lo_b))
        {
            decoded.push((hi << 4) | lo);
            cursor = tail;
        } else {
            decoded.push(head);
            cursor = rest;
        }
    }
    String::from_utf8(decoded).map(Cow::Owned)
}
