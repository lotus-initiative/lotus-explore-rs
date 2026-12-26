// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Streaming columnar CSV reader with truncation detection and enrichment.

use std::io::Read;

use lotus_model::ColumnarResultSet;

use super::ParseError;
use super::decode::ColumnarSink;
use super::lex::CsvSplitter;

const TAIL_WINDOW: usize = 1024;
const READ_CHUNK_SIZE: usize = 65_536;
const TRUNCATION_MARKER: &[u8] = b"!!!!>>#";
const TRUNCATION_REASONS: [&str; 2] = ["Operation timed out", "Query was canceled"];
const INCOMPLETE_ROW_MSG: &str = concat!(
    "the response ended in the middle of a row, so the result set is incomplete; ",
    "this usually means the endpoint timed out and the rows below are missing",
);

/// Streaming CSV-to-`ColumnarResultSet` reader supporting dictionary enrichment streams.
#[derive(Debug, Default)]
pub struct CsvColumnarReader {
    splitter: CsvSplitter,
    sink: ColumnarSink,
    bytes_read: usize,
    tail: Vec<u8>,
    stream_end_err: Option<ParseError>,
}

impl CsvColumnarReader {
    /// Creates an empty columnar CSV reader.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds the next body slice and returns the cumulative occurrence row count.
    ///
    /// # Errors
    /// Returns `ParseError` if any field contains invalid UTF-8.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<usize, ParseError> {
        self.stream_end_err = None;
        self.bytes_read += chunk.len();
        self.append_tail(chunk);
        self.ingest_first_err(Some(chunk))?;
        Ok(self.sink.builder.row_count())
    }

    /// Number of occurrence rows folded so far.
    #[must_use]
    pub const fn row_count(&self) -> usize {
        self.sink.builder.row_count()
    }

    /// Total bytes fed across all streams.
    #[must_use]
    pub const fn byte_count(&self) -> usize {
        self.bytes_read
    }

    /// Header column names of the active stream, if received.
    #[must_use]
    pub fn header(&self) -> Option<&[String]> {
        self.sink.header.as_deref()
    }

    /// Returns `true` if the active stream omitted compound labels and needs dictionary enrichment.
    #[must_use]
    pub fn needs_enrichment(&self) -> bool {
        self.sink.cols.is_some_and(|c| c.label.is_none())
    }

    /// Returns `true` if any ingested occurrence row lacks a taxon QID.
    #[must_use]
    pub fn has_untaxonomised_compounds(&self) -> bool {
        self.sink.builder.has_untaxonomised_compounds()
    }

    /// Seeds known compound and reference metadata from `previous` before enrichment.
    pub fn seed_from(&mut self, previous: &ColumnarResultSet) {
        self.sink.builder.seed_from(previous);
    }

    /// Iterates over distinct unseeded compound QIDs in first-seen order.
    pub fn compound_qids(&self) -> impl Iterator<Item = u32> + '_ {
        self.sink.builder.compound_qids()
    }

    /// Iterates over distinct unseeded reference QIDs in first-seen order.
    pub fn reference_qids(&self) -> impl Iterator<Item = u32> + '_ {
        self.sink.builder.reference_qids()
    }

    /// Takes extra dictionary entities received during enrichment that were not in the
    /// occurrence set.
    #[must_use]
    pub fn take_extra_entities(&mut self) -> Option<ColumnarResultSet> {
        let extra = std::mem::take(&mut self.sink.extra);
        (!extra.is_empty_dictionaries()).then(|| extra.build())
    }

    /// Flushes any trailing non-newline-terminated CSV record and validates the current stream end.
    ///
    /// Idempotent until the next [`Self::feed`] or [`Self::next_enrichment_stream`] call.
    ///
    /// # Errors
    /// Returns `ParseError` if the stream was truncated, ended inside quotes, had invalid UTF-8,
    /// or lacked a valid header.
    pub fn flush_stream(&mut self) -> Result<(), ParseError> {
        self.validate_stream_end()
    }

    /// Closes the current CSV stream and prepares the reader for a dictionary enrichment stream.
    ///
    /// # Errors
    /// Returns `ParseError` if the stream was truncated, had invalid UTF-8, or lacked a valid
    /// header.
    pub fn next_enrichment_stream(&mut self) -> Result<(), ParseError> {
        self.validate_stream_end()?;
        self.splitter = CsvSplitter::default();
        self.sink.cols = None;
        self.sink.header = None;
        self.tail.clear();
        self.stream_end_err = None;
        self.sink.enrich_only = true;
        Ok(())
    }

    /// Validates end-of-stream integrity and builds the final `ColumnarResultSet`.
    ///
    /// # Errors
    /// Returns `ParseError` if the payload lacked a valid header or was truncated.
    pub fn finish(mut self) -> Result<ColumnarResultSet, ParseError> {
        self.validate_stream_end()?;
        Ok(self.sink.builder.build())
    }

    fn append_tail(&mut self, chunk: &[u8]) {
        if chunk.len() >= TAIL_WINDOW {
            self.tail.clear();
            let start = chunk.len().saturating_sub(TAIL_WINDOW);
            if let Some(slice) = chunk.get(start..) {
                self.tail.extend_from_slice(slice);
            }
            return;
        }
        self.tail.extend_from_slice(chunk);
        let overflow = self.tail.len().saturating_sub(TAIL_WINDOW);
        self.tail.drain(..overflow);
    }

    fn ingest_first_err(&mut self, chunk: Option<&[u8]>) -> Result<bool, ParseError> {
        let sink = &mut self.sink;
        let mut first_err = None;
        let on_record = |record: &[Vec<u8>]| {
            if first_err.is_none()
                && let Err(err) = sink.ingest(record)
            {
                first_err = Some(err);
            }
        };
        let unclosed = match chunk {
            Some(bytes) => {
                self.splitter.feed_with(bytes, on_record);
                false
            }
            None => self.splitter.end_of_input_with(on_record),
        };
        if let Some(err) = first_err {
            return Err(err);
        }
        Ok(unclosed)
    }

    fn validate_stream_end(&mut self) -> Result<(), ParseError> {
        if let Some(err) = &self.stream_end_err {
            return Err(err.clone());
        }
        let result = (|| {
            if let Some(reason) = detect_truncation_notice(&self.tail) {
                return Err(ParseError::truncated(
                    reason,
                    format!(
                        "the endpoint stopped sending before the result was complete, so these rows \
                         are only part of the answer and are not being reported as if they were all \
                         of it (the endpoint said: {reason}); re-run the search, or narrow it"
                    ),
                ));
            }
            let unclosed = self.ingest_first_err(None)?;
            if unclosed {
                return Err(ParseError::new(INCOMPLETE_ROW_MSG));
            }
            self.sink.verify_header()
        })();
        if let Err(err) = &result {
            self.stream_end_err = Some(err.clone());
        }
        result
    }
}

/// How many trailing bytes of a response can hold the truncation notice.
///
/// A caller that forwards a response unparsed holds back this many bytes and
/// checks them with [`truncation_notice`] before releasing them.
pub const TRUNCATION_TAIL_WINDOW: usize = TAIL_WINDOW;

/// Returns the endpoint's reason if `tail` (the last bytes of a response body)
/// carries `QLever`'s truncation notice, which it appends to a `200` when the
/// query's time budget runs out mid-transfer.
#[must_use]
pub fn truncation_notice(tail: &[u8]) -> Option<&'static str> {
    detect_truncation_notice(tail)
}

fn detect_truncation_notice(tail: &[u8]) -> Option<&'static str> {
    let pos = tail
        .windows(TRUNCATION_MARKER.len())
        .rposition(|win| win == TRUNCATION_MARKER)?;
    let notice = String::from_utf8_lossy(tail.get(pos..)?);
    let reason = notice.lines().map(str::trim).find_map(|line| {
        let stripped = line.strip_suffix('.').unwrap_or(line);
        TRUNCATION_REASONS
            .iter()
            .find(|&&known| stripped.eq_ignore_ascii_case(known))
            .copied()
    });
    Some(reason.unwrap_or("the endpoint truncated the response"))
}

/// Streams a CSV `Read` source into a `ColumnarResultSet`.
///
/// # Errors
/// Returns `ParseError` on I/O failure, invalid UTF-8, truncation, or missing/unknown headers.
pub fn parse_compounds_columnar<R: Read>(mut reader: R) -> Result<ColumnarResultSet, ParseError> {
    let mut columnar = CsvColumnarReader::new();
    let mut buf = vec![0u8; READ_CHUNK_SIZE];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(n) => n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(ParseError::new(err)),
        };
        if n == 0 {
            break;
        }
        columnar.feed(buf.get(..n).unwrap_or_default())?;
    }
    columnar.finish()
}
