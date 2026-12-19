// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The one way a whole result set is streamed into a columnar store.
//!
//! The browser, the server and the CLI used to each carry their own copy of
//! this: one route choice, one `WDQS` fallback, one rate-limit wait. They drifted
//! — the browser's dictionary queries had no fallback, the library's sent the
//! occurrence query to `WDQS` where the browser sent the whole query. This is the
//! surviving copy, and the front ends differ only in the [`SplitHooks`] they pass.
//!
//! The route:
//!
//! 1. A query that `needs_split_occurrences` (an unnarrowed or broad-clade one)
//!    is streamed as narrow occurrence edges, then the compound and reference
//!    dictionaries are streamed for the identifiers seen. Anything else is tried
//!    as one wide query first, and split only if that one times out or is cut
//!    short.
//! 2. When `QLever` cannot answer, the *whole* query, rewritten for `WDQS`, is
//!    sent instead of the occurrence query: its wide rows need no dictionaries,
//!    which spares `WDQS` the follow-up queries.
//! 3. Each dictionary query falls back to `WDQS` on its own.
//! 4. A rate-limit refusal whose own hint is short ([`MAX_IN_PLACE_WAIT`]) is
//!    waited out once, in place, when the transport can wait.

use std::future::Future;
use std::time::Duration;

use lotus_model::ColumnarResultSet;
use lotus_query::{
    CsvColumnarReader, FallbackService, needs_split_occurrences, occurrences_query, wdqs_fallback,
};

use crate::transport::{
    ChunkedBody, Endpoint, FetchError, Http, ResponseFormat, Service, execute_streaming,
};

use super::fold::{enrich_columnar_reader, feed_chunks_reporting};
use super::model::StreamProgress;

/// The longest rate-limit hint that is waited out in place rather than
/// answered by the fallback.
///
/// `qlever.dev` refuses in two ways: its proxy's short request-rate throttling,
/// and the per-client budget of query time (600 s per hour), whose refusal asks
/// for minutes. The first is worth sitting out; the second is not.
pub const MAX_IN_PLACE_WAIT: Duration = Duration::from_secs(10);

/// A little past the hint, so the retry does not land on the cooldown's last
/// millisecond.
const WAIT_MARGIN: Duration = Duration::from_millis(250);

/// A streamed result set, and the service that answered its main query.
#[derive(Debug)]
pub struct StreamedColumnar {
    /// The complete result set.
    pub set: ColumnarResultSet,
    /// `QLever`, or the `WDQS` service the query fell back to.
    pub answered_by: Service,
}

/// The points where a front end may step into a split stream.
///
/// The browser uses them to seed dictionaries from an earlier search and to keep
/// what this one learned; every other caller passes `()`.
pub trait SplitHooks {
    /// Whether to split a query the route would otherwise try whole.
    fn force_split(&self, _query: &str) -> bool {
        false
    }

    /// Called once the occurrence edges are read, before any dictionary query.
    fn before_enrichment(&mut self, _reader: &mut CsvColumnarReader) -> impl Future<Output = ()> {
        std::future::ready(())
    }

    /// Called after the dictionaries are read, before the set is built.
    fn after_enrichment(&mut self, _reader: &mut CsvColumnarReader) -> impl Future<Output = ()> {
        std::future::ready(())
    }
}

impl SplitHooks for () {}

/// Run `op`, and once more after waiting, when it was refused with a short
/// rate-limit hint and `http` can wait.
///
/// # Errors
/// The first error when it is not worth waiting out, else the retry's.
pub async fn retry_rate_limited_in_place<H, T, F, Fut>(http: &H, mut op: F) -> Result<T, FetchError>
where
    H: Http,
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, FetchError>>,
{
    match op().await {
        Err(err) => match in_place_wait(&err) {
            Some(wait) if http.pause(wait + WAIT_MARGIN).await => op().await,
            _ => Err(err),
        },
        ok => ok,
    }
}

/// How long to wait before retrying after `err`, if it is worth waiting: a
/// rate-limit refusal whose own hint is at most [`MAX_IN_PLACE_WAIT`]. A query
/// timeout is never one, whatever its message says.
#[must_use]
pub fn in_place_wait(err: &FetchError) -> Option<Duration> {
    if !err.is_rate_limited() {
        return None;
    }
    err.retry_after().filter(|wait| *wait <= MAX_IN_PLACE_WAIT)
}

/// The `WDQS` service and query that stand in for `QLever` on `query`.
#[must_use]
pub fn fallback_target(query: &str) -> (Service, String) {
    let (service, rewritten) = wdqs_fallback(query);
    let service = match service {
        FallbackService::Scholarly => Service::Scholarly,
        FallbackService::Main => Service::Wdqs,
    };
    (service, rewritten)
}

/// Open `qlever_query` on `QLever`; when `QLever` cannot answer, open
/// `fallback_query` rewritten for `WDQS`.
async fn open_with_fallback<H: Http>(
    http: &H,
    qlever_query: &str,
    fallback_query: &str,
) -> Result<(ChunkedBody, Service), FetchError> {
    let primary = retry_rate_limited_in_place(http, || {
        execute_streaming(
            http,
            Endpoint::new(Service::Qlever),
            qlever_query,
            ResponseFormat::Csv,
        )
    })
    .await;
    match primary {
        Ok(answer) => Ok((answer.chunks, Service::Qlever)),
        Err(err) if err.is_endpoint_unavailable() => {
            let (service, rewritten) = fallback_target(fallback_query);
            let answer = execute_streaming(
                http,
                Endpoint::new(service),
                &rewritten,
                ResponseFormat::Csv,
            )
            .await?;
            Ok((answer.chunks, service))
        }
        Err(err) => Err(err),
    }
}

/// Stream `query` (a 15-column result query) into a columnar set.
///
/// # Errors
/// Returns the transport or parse failure that ended the stream.
pub async fn stream_columnar<H, F, K>(
    http: &H,
    query: &str,
    on_progress: &mut F,
    hooks: &mut K,
) -> Result<StreamedColumnar, FetchError>
where
    H: Http,
    F: FnMut(StreamProgress) + ?Sized,
    K: SplitHooks,
{
    if !(needs_split_occurrences(query) || hooks.force_split(query)) {
        match stream_whole(http, query, on_progress).await {
            Ok(streamed) => return Ok(streamed),
            // Too expensive in one piece: the split asks for less per query.
            Err(err) if err.is_timed_out() || err.is_truncated() => {}
            Err(err) => return Err(err),
        }
    }
    stream_split(http, query, on_progress, hooks).await
}

async fn stream_whole<H, F>(
    http: &H,
    query: &str,
    on_progress: &mut F,
) -> Result<StreamedColumnar, FetchError>
where
    H: Http,
    F: FnMut(StreamProgress) + ?Sized,
{
    let (mut chunks, answered_by) = open_with_fallback(http, query, query).await?;
    let mut reader = CsvColumnarReader::new();
    feed_chunks_reporting(&mut reader, &mut chunks, on_progress).await?;
    let set = reader
        .finish()
        .map_err(|err| FetchError::Parse(err.to_string()))?;
    Ok(StreamedColumnar { set, answered_by })
}

async fn stream_split<H, F, K>(
    http: &H,
    query: &str,
    on_progress: &mut F,
    hooks: &mut K,
) -> Result<StreamedColumnar, FetchError>
where
    H: Http,
    F: FnMut(StreamProgress) + ?Sized,
    K: SplitHooks,
{
    let occurrences = occurrences_query(query);
    let (mut chunks, answered_by) = open_with_fallback(http, &occurrences, query).await?;
    let mut reader = CsvColumnarReader::new();
    feed_chunks_reporting(&mut reader, &mut chunks, on_progress).await?;
    reader
        .flush_stream()
        .map_err(|err| FetchError::Parse(err.to_string()))?;
    // A boundary report with unchanged `bytes`, so the caller can show the exact
    // occurrence count before the dictionaries start.
    on_progress(StreamProgress {
        rows: reader.row_count(),
        bytes: reader.byte_count(),
    });
    hooks.before_enrichment(&mut reader).await;
    enrich_columnar_reader(
        &mut reader,
        |dict_query| async move {
            open_with_fallback(http, &dict_query, &dict_query)
                .await
                .map(|(chunks, _)| chunks)
        },
        &mut |_| {},
    )
    .await?;
    hooks.after_enrichment(&mut reader).await;
    let set = reader
        .finish()
        .map_err(|err| FetchError::Parse(err.to_string()))?;
    Ok(StreamedColumnar { set, answered_by })
}
