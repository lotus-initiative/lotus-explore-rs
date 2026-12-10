// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Incremental RFC 4180 CSV byte-chunk record splitter.

/// Incremental RFC 4180 CSV record splitter operating over arbitrary byte chunks.
#[derive(Debug, Default)]
pub struct CsvSplitter {
    cell: Vec<u8>,
    slots: Vec<Vec<u8>>,
    slot_count: usize,
    quoted: bool,
    closing_quote: bool,
}

impl CsvSplitter {
    /// Creates an empty splitter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` when bytes of an incomplete record are buffered.
    #[must_use]
    pub const fn is_mid_record(&self) -> bool {
        self.slot_count != 0 || !self.cell.is_empty() || self.quoted || self.closing_quote
    }

    /// Feeds `chunk`, appending every completed record to `out`.
    pub fn feed(&mut self, chunk: &[u8], out: &mut Vec<Vec<Vec<u8>>>) {
        self.feed_with(chunk, |record| out.push(record.to_vec()));
    }

    /// Feeds `chunk`, passing each completed record as a borrowed slice to `on_record`.
    pub fn feed_with(&mut self, chunk: &[u8], mut on_record: impl FnMut(&[Vec<u8>])) {
        let mut rem = chunk;
        while !rem.is_empty() {
            if self.closing_quote {
                self.closing_quote = false;
                if let Some(after) = rem.strip_prefix(b"\"") {
                    self.cell.push(b'"');
                    rem = after;
                    continue;
                }
                self.quoted = false;
            }

            let next_special = if self.quoted {
                rem.iter().position(|&b| b == b'"')
            } else {
                rem.iter().position(|&b| is_csv_delim(b))
            };
            let Some((plain, tail)) = next_special.and_then(|pos| rem.split_at_checked(pos)) else {
                self.cell.extend_from_slice(rem);
                break;
            };
            self.cell.extend_from_slice(plain);
            let Some((&delim, after)) = tail.split_first() else {
                break;
            };
            rem = after;

            if self.quoted {
                self.closing_quote = true;
                continue;
            }
            match delim {
                b'"' if self.cell.is_empty() => self.quoted = true,
                b',' => self.finish_cell(),
                b'\n' => self.emit_record(&mut on_record),
                b'\r' => {}
                other => self.cell.push(other),
            }
        }
    }

    /// Flushes any trailing record into `out`, returning `true` if EOF occurred inside quotes.
    pub fn end_of_input(&mut self, out: &mut Vec<Vec<Vec<u8>>>) -> bool {
        self.end_of_input_with(|record| out.push(record.to_vec()))
    }

    /// Flushes any trailing record to `on_record`, returning `true` if EOF occurred inside quotes.
    pub fn end_of_input_with(&mut self, mut on_record: impl FnMut(&[Vec<u8>])) -> bool {
        let unclosed_quote = self.quoted && !self.closing_quote;
        let pending = self.is_mid_record();
        self.closing_quote = false;
        if pending {
            self.emit_record(&mut on_record);
        }
        unclosed_quote
    }

    fn finish_cell(&mut self) {
        if let Some(buf) = self.slots.get_mut(self.slot_count) {
            std::mem::swap(&mut self.cell, buf);
            self.cell.clear();
        } else {
            self.slots.push(std::mem::take(&mut self.cell));
        }
        self.slot_count += 1;
    }

    fn emit_record(&mut self, on_record: &mut impl FnMut(&[Vec<u8>])) {
        self.finish_cell();
        let len = self.slot_count;
        self.slot_count = 0;
        self.quoted = false;
        self.closing_quote = false;
        on_record(self.slots.get(..len).unwrap_or_default());
    }
}

const fn is_csv_delim(byte: u8) -> bool {
    matches!(byte, b'"' | b',' | b'\n' | b'\r')
}
