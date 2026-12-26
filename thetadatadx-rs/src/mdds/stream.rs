//! gRPC response-stream helpers on [`MarketDataClient`].
//!
//! MDDS RPCs are server-streaming: each call yields a
//! [`crate::grpc::ServerStreaming`] of `ResponseData` messages whose
//! payloads are zstd-compressed `DataTable` chunks. The typed calls,
//! buffered and streamed, read their rows from each chunk's bytes. Two
//! helpers build the `DataTable` itself:
//!
//! - [`collect_stream`](MarketDataClient::collect_stream) (crate-private) — drains
//!   the stream into a single merged `DataTable`. Used by the buffered list
//!   requests, where the caller expects a finite result.
//! - [`for_each_chunk`](MarketDataClient::for_each_chunk) (public) — streams each
//!   chunk's table into a caller-supplied closure without materializing
//!   every row.

use std::future::Future;
use std::ops::ControlFlow;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::util::stream_ext::StreamNextExt;

use crate::columns::{Ticks, WireColumns};
use crate::decode;
use crate::decode::headers::find_header;
use crate::decode::rows::{DecodeRow, decode_chunk as decode_rows};
use crate::decode::wire::WireTable;
use crate::error::{Error, GrpcStatusKind};
use crate::grpc::{Channel, ChannelError, ServerStreaming};
use crate::proto;

use super::client::MarketDataClient;
use super::macros::{
    request_limits, run_streaming_retry_loop, run_unary_retry_loop, run_with_optional_deadline,
    warn_buffered_response_size,
};
use super::shard::{ChainSortKey, ShardBand, ShardPlan, ShardStreamFuture};

/// The wire query of one generated endpoint, with what the endpoint runtime
/// needs to send it.
///
/// Every builder hands its proto query to the runtime as this trait object,
/// so the request, retry, fan-out and delivery code below is compiled once
/// per tick type rather than once per endpoint. The macros implement it for
/// each endpoint's query type.
pub(crate) trait EndpointQuery: Send + Sync {
    /// The bulk-fetch plan for this query, `None` to send it on one stream.
    fn plan(&self, client: &MarketDataClient) -> Option<ShardPlan>;

    /// This query narrowed to one band of its plan; every other parameter
    /// is forwarded as issued.
    fn band(&self, band: &ShardBand) -> Box<dyn EndpointQuery>;

    /// Open this query's server stream on `channel` for one attempt.
    fn open<'c>(&self, channel: &'c Channel, query_info: proto::QueryInfo) -> OpenStream<'c>;
}

/// The open phase of one attempt, as [`EndpointQuery::open`] returns it.
pub(crate) type OpenStream<'c> = Pin<
    Box<
        dyn Future<Output = Result<ServerStreaming<proto::ResponseData>, ChannelError>> + Send + 'c,
    >,
>;

/// How long a flat-file download waits for the service's next message. A
/// download that is making progress sends chunks far more often, so a longer
/// silence means the server has stopped sending on a live connection, which
/// the connection's keepalive never notices.
const FLAT_FILE_IDLE: Duration = Duration::from_secs(60);

/// Await `next`, failing once `idle` passes without it: the stall guard of
/// every flat-file download and of every market-data request without its own
/// deadline. The failure is a `DeadlineExceeded` status, as a gRPC client
/// reports its own deadline, so the retry loop treats the stall as transient
/// and reconnects.
async fn within_idle<T>(idle: Option<Duration>, next: impl Future<Output = T>) -> Result<T, Error> {
    let Some(idle) = idle else {
        return Ok(next.await);
    };
    tokio::time::timeout(idle, next)
        .await
        .map_err(|_| Error::Grpc {
            kind: GrpcStatusKind::DeadlineExceeded,
            message: format!("the stream sent nothing for {} s", idle.as_secs()),
            retry_after: None,
            http_status_code: None,
        })
}

/// The chunk callback of a streamed call: the builder's handler, taking each
/// chunk by value and returning whether to go on. A synchronous handler
/// returns a ready future.
pub(crate) type ChunkCallback<'h, T> =
    dyn FnMut(Ticks<T>) -> Pin<Box<dyn Future<Output = ControlFlow<()>> + Send + 'h>> + Send + 'h;

/// The columns one chunk's wire carried, and the root each row belongs to:
/// `roots` holds the rows' text in column `root`, as [`decode_rows`] returns
/// it.
pub(crate) fn chunk_columns<T: WireColumns>(
    headers: &[&str],
    root: Option<usize>,
    roots: &[Option<&str>],
) -> crate::columns::ColumnPresence {
    let columns = T::present_columns(headers);
    if columns.contains("symbol") || root.is_none() {
        return columns;
    }
    match super::decode::extract::root_symbol(roots.iter().copied()) {
        super::decode::extract::ResponseSymbol::Constant(symbol) => columns.with_symbol(symbol),
        super::decode::extract::ResponseSymbol::PerRow(symbols) => columns.with_symbols(symbols),
        super::decode::extract::ResponseSymbol::Absent => columns,
    }
}

impl MarketDataClient {
    /// Collect all streamed `ResponseData` chunks into a single `DataTable`.
    ///
    /// MDDS returns server-streaming responses where each chunk is a zstd-
    /// compressed `DataTable`. This helper decompresses, decodes, and merges
    /// all chunks into one contiguous table.
    ///
    /// Pre-allocates the row buffer based on the `original_size` hint from the
    /// first response, reducing reallocations for large responses.
    ///
    /// For truly large responses (millions of rows), prefer [`for_each_chunk`]
    /// which processes each chunk without materializing all rows in memory.
    ///
    /// [`for_each_chunk`]: Self::for_each_chunk
    ///
    /// # Errors
    ///
    /// Returns [`Error`] when a chunk fails to decompress or decode, when a
    /// chunk exceeds the channel's `max_message_size` ceiling, or when
    /// mid-stream headers drift from the first chunk's schema
    /// (`decode::DecodeError::ChunkHeaderDrift`).
    pub(crate) async fn collect_stream(
        &self,
        stream: ServerStreaming<proto::ResponseData>,
        idle: Option<Duration>,
    ) -> Result<proto::DataTable, Error> {
        collect_stream_table(stream, idle).await
    }

    /// Process streamed responses chunk-by-chunk without materializing all rows.
    ///
    /// Each gRPC `ResponseData` message is decoded independently and passed to
    /// the callback as `(headers, rows)`. This keeps peak memory proportional to
    /// a single chunk rather than the entire result set — critical for endpoints
    /// that return millions of rows (e.g. full-day trade history).
    ///
    /// # Example
    ///
    /// ```rust,ignore
    /// // `ignore` here because the example needs a live authenticated
    /// // `MarketDataClient` to open a server-streaming gRPC channel — no
    /// // in-process fixture can stand in.
    /// let request = /* build your gRPC request */;
    /// // Bind the channel lease so its pre-dispatch reservation
    /// // stays committed across the `.await`. Deref coercion from
    /// // `&ChannelLease` to `&Channel` satisfies the stub signature.
    /// let lease = client.channel();
    /// let stream = crate::proto::beta_theta_terminal::get_stock_history_trade(
    ///     &lease,
    ///     request,
    /// )
    /// .await?;
    ///
    /// let mut count = 0usize;
    /// client.for_each_chunk(stream, |_headers, rows| {
    ///     count += rows.len();
    /// }).await?;
    /// println!("processed {count} rows without buffering them all");
    /// ```
    /// # Errors
    ///
    /// Returns an error on network, authentication, or parsing failure.
    pub async fn for_each_chunk<F>(
        &self,
        mut stream: ServerStreaming<proto::ResponseData>,
        mut f: F,
    ) -> Result<(), Error>
    where
        F: FnMut(&[String], &[proto::DataValueList]),
    {
        // Preserve first-chunk headers across all chunks, matching
        // collect_stream behavior. Reject any mid-stream chunk whose
        // non-empty headers disagree with the first-chunk schema:
        // accepting them silently would let the callback read columns
        // under the wrong names.
        let mut saved_headers: Option<Vec<String>> = None;
        let mut chunk_index: usize = 0;
        let max_message_size = stream.max_message_size();
        while let Some(response) = stream.next().await {
            let response = response?;
            let table =
                decode_chunk_checked(response, max_message_size, &mut saved_headers, chunk_index)?;
            let headers = if table.headers.is_empty() {
                saved_headers.as_deref().unwrap_or(&[])
            } else {
                &table.headers
            };
            f(headers, &table.data_table);
            chunk_index += 1;
        }
        Ok(())
    }

    /// Async twin of [`for_each_chunk`](Self::for_each_chunk): identical
    /// decode, header-drift guard, and first-chunk-header preservation,
    /// but the per-chunk callback returns a future that is awaited
    /// before the next chunk is fetched.
    ///
    /// Unlike the sync path, the callback receives the chunk by value
    /// (`Vec<String>` headers, `Vec<proto::DataValueList>` rows). The
    /// buffer is freed after each callback either way, so moving it in
    /// keeps the caller's future free of any borrow held across its
    /// `.await` — the reason the sync path can lend a slice is that its
    /// callback returns before the next chunk is fetched, which an async
    /// callback cannot promise.
    ///
    /// Awaiting the callback in-line keeps delivery once-per-chunk and
    /// in order, and preserves the same backpressure as the sync path:
    /// the current chunk is dropped and no further chunk is pulled off
    /// the wire until the callback future resolves. Used by the Python
    /// SDK's `*_stream_async` terminals, where the callback offloads the
    /// GIL-bound user handler onto tokio's blocking pool so the async
    /// workers stay free.
    ///
    /// # Errors
    ///
    /// Returns an error on network, authentication, or parsing failure
    /// (including `decode::DecodeError::ChunkHeaderDrift`).
    pub async fn for_each_chunk_async<F, Fut>(
        &self,
        stream: ServerStreaming<proto::ResponseData>,
        mut f: F,
    ) -> Result<(), Error>
    where
        F: FnMut(Vec<String>, Vec<proto::DataValueList>) -> Fut,
        Fut: Future<Output = ()>,
    {
        self.for_each_chunk_async_control(stream, None, |headers, rows| {
            let fut = f(headers, rows);
            async move {
                fut.await;
                ControlFlow::Continue(())
            }
        })
        .await
    }

    /// `idle`, when set, bounds the wait for each chunk; see [`within_idle`].
    pub(crate) async fn for_each_chunk_async_control<F, Fut>(
        &self,
        mut stream: ServerStreaming<proto::ResponseData>,
        idle: Option<Duration>,
        mut f: F,
    ) -> Result<(), Error>
    where
        F: FnMut(Vec<String>, Vec<proto::DataValueList>) -> Fut,
        Fut: Future<Output = ControlFlow<()>>,
    {
        let mut saved_headers: Option<Vec<String>> = None;
        let mut chunk_index: usize = 0;
        let max_message_size = stream.max_message_size();
        while let Some(response) = within_idle(idle, stream.next()).await? {
            let response = response?;
            let proto::DataTable {
                headers,
                data_table,
            } = decode_chunk_checked(response, max_message_size, &mut saved_headers, chunk_index)?;
            // Backfill the preserved first-chunk schema onto a
            // headers-only chunk so the callback always sees the schema
            // its rows belong to, matching the sync path.
            let headers = if headers.is_empty() {
                saved_headers.clone().unwrap_or_default()
            } else {
                headers
            };
            if f(headers, data_table).await.is_break() {
                break;
            }
            chunk_index += 1;
        }
        Ok(())
    }

    /// Stream one v3 flat file as the vendor sends it: each chunk's column
    /// headers and its cells, unconverted, so a caller can write the file
    /// exactly as the terminal does (the vendor sends flat-file prices as
    /// decimal text, and the text is the value).
    ///
    /// `endpoint` is the registry name, such as `stock_flat_file_quote`. A
    /// whole-universe file takes as long as it takes, so there is no
    /// deadline; a `Break` from `handler` ends the download. A service that
    /// sends nothing for 60 s fails the attempt as a stall. Transient
    /// failures, stalls included, are retried only until the first rows
    /// reach `handler`.
    ///
    /// # Errors
    ///
    /// Returns an error for an endpoint that is not a flat file, and on
    /// network, authentication or decode failure.
    pub(crate) async fn flat_file_chunks<F, Fut>(
        &self,
        endpoint: &str,
        date: &str,
        handler: F,
    ) -> Result<(), Error>
    where
        F: FnMut(Vec<String>, Vec<proto::DataValueList>) -> Fut,
        Fut: Future<Output = ControlFlow<()>>,
    {
        macro_rules! request {
            ($snap:ident, $grpc:ident, $req:ident, $query:ident) => {{
                let request = proto::$req {
                    query_info: Some(self.build_query_info($snap.uuid.clone())),
                    params: Some(proto::$query {
                        date: super::wire_semantics::normalize_date(date),
                    }),
                };
                let lease = self.channel();
                within_idle(
                    Some(FLAT_FILE_IDLE),
                    crate::proto::beta_theta_terminal::$grpc(&lease, request),
                )
                .await?
            }};
        }
        let _permit = self.acquire_request_permit().await?;
        let handler = tokio::sync::Mutex::new(handler);
        let delivered = std::sync::atomic::AtomicBool::new(false);
        let (handler, delivered) = (&handler, &delivered);
        super::macros::run_streaming_retry_loop(
            self.session(),
            &self.config().retry,
            "stream_flat_file",
            delivered,
            |snap| async move {
                let stream = match endpoint {
                    "option_flat_file_eod" => request!(
                        snap,
                        get_option_flat_file_eod,
                        OptionFlatFileEodRequest,
                        OptionFlatFileEodRequestQuery
                    ),
                    "option_flat_file_trade_quote" => request!(
                        snap,
                        get_option_flat_file_trade_quote,
                        OptionFlatFileTradeQuoteRequest,
                        OptionFlatFileTradeQuoteRequestQuery
                    ),
                    "option_flat_file_open_interest" => request!(
                        snap,
                        get_option_flat_file_open_interest,
                        OptionFlatFileOpenInterestRequest,
                        OptionFlatFileOpenInterestRequestQuery
                    ),
                    "option_flat_file_quote" => request!(
                        snap,
                        get_option_flat_file_quote,
                        OptionFlatFileQuoteRequest,
                        OptionFlatFileQuoteRequestQuery
                    ),
                    "stock_flat_file_eod" => request!(
                        snap,
                        get_stock_flat_file_eod,
                        StockFlatFileEodRequest,
                        StockFlatFileEodRequestQuery
                    ),
                    "stock_flat_file_trade_quote" => request!(
                        snap,
                        get_stock_flat_file_trade_quote,
                        StockFlatFileTradeQuoteRequest,
                        StockFlatFileTradeQuoteRequestQuery
                    ),
                    "stock_flat_file_quote" => request!(
                        snap,
                        get_stock_flat_file_quote,
                        StockFlatFileQuoteRequest,
                        StockFlatFileQuoteRequestQuery
                    ),
                    "index_flat_file_eod" => request!(
                        snap,
                        get_index_flat_file_eod,
                        IndexFlatFileEodRequest,
                        IndexFlatFileEodRequestQuery
                    ),
                    other => {
                        return Err(Error::config_internal(format!(
                            "{other} is not a flat-file endpoint"
                        )));
                    }
                }
                .map_err(|e| -> Error { e.into() })?;
                self.for_each_chunk_async_control(
                    stream,
                    Some(FLAT_FILE_IDLE),
                    |headers, rows| async move {
                        if !rows.is_empty() {
                            delivered.store(true, std::sync::atomic::Ordering::Release);
                        }
                        (handler.lock().await)(headers, rows).await
                    },
                )
                .await
            },
        )
        .await
    }

    /// The body of every list endpoint: send `query` and return the text of
    /// its `column`, in the server's row order.
    ///
    /// `deadline` is the call's own, `None` for the configured default.
    ///
    /// # Errors
    ///
    /// Returns an error on network, authentication or parsing failure, and
    /// [`Error::Timeout`] when the deadline elapses first.
    pub(crate) async fn fetch_list(
        &self,
        endpoint: &'static str,
        deadline: Option<std::time::Duration>,
        query: &dyn EndpointQuery,
        column: &str,
    ) -> Result<Vec<String>, Error> {
        let (deadline, idle) =
            request_limits(deadline, self.config().market_data.request_timeout_secs);
        run_with_optional_deadline(deadline, async move {
            tracing::debug!(endpoint, "gRPC request");
            metrics::counter!("thetadatadx.grpc.requests", "endpoint" => endpoint).increment(1);
            let started = std::time::Instant::now();
            let _permit = self.acquire_request_permit().await?;
            let table = run_unary_retry_loop(
                self.session(),
                &self.config().retry,
                endpoint,
                |snap| async move {
                    // The lease lives across the open, so the pool's picker
                    // counts the pending open on its channel.
                    let lease = self.channel();
                    let stream =
                        within_idle(idle, query.open(&lease, self.build_query_info(snap.uuid)))
                            .await?
                            .map_err(Error::from)?;
                    self.collect_stream(stream, idle).await
                },
            )
            .await?;
            metrics::histogram!("thetadatadx.grpc.latency_ms", "endpoint" => endpoint)
                .record(started.elapsed().as_secs_f64() * 1_000.0);
            // The server's row order is the contract, as on the terminal.
            Ok(decode::extract_text_column(&table, column)
                .into_iter()
                .flatten()
                .collect())
        })
        .await
    }

    /// The buffered `.await` of every tick builder: send `query` and parse
    /// the whole response into one [`Ticks`].
    ///
    /// `deadline` is the builder's own, `None` for the configured default.
    /// A `query` the builder could not build is reported once the request
    /// has been counted. Under a bulk-fetch plan every band is its own
    /// top-level request, and the typed bands merge into the single
    /// stream's row order (see `mdds/shard.rs`).
    ///
    /// # Errors
    ///
    /// Returns an error on network, authentication or parsing failure, and
    /// [`Error::Timeout`] when the deadline elapses first.
    pub(crate) async fn fetch_ticks<T>(
        &self,
        endpoint: &'static str,
        deadline: Option<std::time::Duration>,
        query: Result<Box<dyn EndpointQuery>, Error>,
    ) -> Result<Ticks<T>, Error>
    where
        T: DecodeRow + WireColumns + ChainSortKey + Clone + Send + 'static,
    {
        let (deadline, idle) =
            request_limits(deadline, self.config().market_data.request_timeout_secs);
        run_with_optional_deadline(deadline, async move {
            tracing::debug!(endpoint, "gRPC request");
            metrics::counter!("thetadatadx.grpc.requests", "endpoint" => endpoint).increment(1);
            let started = std::time::Instant::now();
            let query = query?;
            let ticks = match super::shard::resolve_plan(self, query.plan(self)).await {
                Some(plan) => {
                    // One independent top-level request per band. Each
                    // spawned task acquires its OWN request permit; this
                    // driver holds none while awaiting them, so the fan-out
                    // can never deadlock the pool-sized semaphore (worst case
                    // the bands serialize through it).
                    let mut tasks = Vec::with_capacity(plan.bands.len());
                    for band in &plan.bands {
                        let query = query.band(band);
                        let dispatch = self.shard_dispatch();
                        // The span tags every event of the band's task, the
                        // retry-sleep warnings included, with its window.
                        let band_span = super::shard::band_span(band);
                        tasks.push(super::shard::spawn_shard(tracing::Instrument::instrument(
                            async move {
                                let band_started = std::time::Instant::now();
                                // Set as soon as any chunk parses to rows and
                                // kept across attempts, so the join can refuse
                                // to fold a rows-then-NotFound band to empty.
                                let band_produced = AtomicBool::new(false);
                                let outcome = async {
                                    // Plain wait, not `acquire_request_permit`:
                                    // `auto_plan` declines any pull issued inside
                                    // a delivery handler, so a band only ever
                                    // waits on permits whose holders make
                                    // independent progress.
                                    let _permit =
                                        dispatch.semaphore.acquire().await.map_err(|_| {
                                            Error::config_internal("request semaphore closed")
                                        })?;
                                    let (dispatch, query, band_produced) =
                                        (&dispatch, &*query, &band_produced);
                                    run_unary_retry_loop(
                                        &dispatch.session,
                                        &dispatch.retry,
                                        endpoint,
                                        |snap| async move {
                                            let lease = dispatch.channel();
                                            let stream = within_idle(
                                                idle,
                                                query.open(&lease, dispatch.query_info(snap.uuid)),
                                            )
                                            .await?
                                            .map_err(Error::from)?;
                                            // The rows accumulate inside the
                                            // attempt, so a band re-fetched after
                                            // a mid-collect transient starts
                                            // empty and the replay cannot
                                            // duplicate rows.
                                            collect_stream_typed(stream, Some(band_produced), idle)
                                                .await
                                        },
                                    )
                                    .await
                                }
                                .await;
                                if let Ok(typed_band) = &outcome {
                                    tracing::debug!(
                                        rows = typed_band.rows.len(),
                                        elapsed_ms = band_started.elapsed().as_millis() as u64,
                                        "shard band finished"
                                    );
                                }
                                (band_produced.load(Ordering::Relaxed), outcome)
                            },
                            band_span,
                        )));
                    }
                    // Join in band order (an empty band folds to zero rows),
                    // then merge the typed bands into the output row order.
                    // Any other band error fails the whole query, as a single
                    // stream's error would.
                    let ticks = super::shard::merge_typed_in_order(
                        super::shard::join_shards(tasks).await?,
                    )?;
                    metrics::histogram!("thetadatadx.grpc.latency_ms", "endpoint" => endpoint)
                        .record(started.elapsed().as_secs_f64() * 1_000.0);
                    ticks
                }
                None => {
                    // Each chunk decodes as it lands, so the response never
                    // exists as a whole table. Strict decode: a type
                    // mismatch in any cell fails the call.
                    let band = {
                        let _permit = self.acquire_request_permit().await?;
                        let query = &*query;
                        run_unary_retry_loop(
                            self.session(),
                            &self.config().retry,
                            endpoint,
                            |snap| async move {
                                let lease = self.channel();
                                let stream = within_idle(
                                    idle,
                                    query.open(&lease, self.build_query_info(snap.uuid)),
                                )
                                .await?
                                .map_err(Error::from)?;
                                collect_stream_typed(stream, None, idle).await
                            },
                        )
                        .await?
                    };
                    metrics::histogram!("thetadatadx.grpc.latency_ms", "endpoint" => endpoint)
                        .record(started.elapsed().as_secs_f64() * 1_000.0);
                    // The columns this response's wire carried and the root
                    // each row belongs to, so the frame projects to the
                    // terminal's exact column set.
                    super::shard::band_ticks(band)
                }
            };
            // The wrong-API-for-this-workload signal, once per request, after
            // the rows materialized.
            warn_buffered_response_size(
                endpoint,
                ticks.len(),
                std::mem::size_of::<T>(),
                self.config().market_data.warn_on_buffered_threshold_bytes,
            );
            Ok(ticks)
        })
        .await
    }

    /// The streamed body of every tick builder (`stream`, `stream_async` and
    /// their binding terminals) and of every raw stream: send `query` and
    /// hand each chunk, parsed, to `callback`.
    ///
    /// `deadline` and `query` are as in [`Self::fetch_ticks`]. The callback
    /// runs one chunk at a time, and a `Break` from it ends the whole call,
    /// every band of a fan-out included. Under a bulk-fetch plan the bands
    /// stream concurrently, each its own top-level request, and their chunks
    /// reach the callback in arrival order (see `mdds/shard.rs`).
    ///
    /// # Errors
    ///
    /// Returns an error on network, authentication or parsing failure,
    /// [`Error::PartialShardFetch`] when some bands of a fan-out failed after
    /// others delivered, and [`Error::Timeout`] when the deadline elapses
    /// first.
    pub(crate) async fn stream_ticks<T>(
        &self,
        endpoint: &'static str,
        deadline: Option<std::time::Duration>,
        query: Result<Box<dyn EndpointQuery>, Error>,
        callback: &mut ChunkCallback<'_, T>,
    ) -> Result<(), Error>
    where
        T: DecodeRow + WireColumns + Send,
    {
        let (deadline, idle) =
            request_limits(deadline, self.config().market_data.request_timeout_secs);
        run_with_optional_deadline(deadline, async move {
            tracing::debug!(endpoint, "gRPC streaming request");
            metrics::counter!("thetadatadx.grpc.requests", "endpoint" => endpoint).increment(1);
            let started = std::time::Instant::now();
            let query = query?;
            // Every band of a fan-out delivers through this one lock.
            // `Mutex<C>` where `C: Send` keeps the future Send (the Python
            // SDK's `spawn_awaitable` requires this).
            let callback = tokio::sync::Mutex::new(callback);
            let stopped = AtomicBool::new(false);
            let (callback, stopped) = (&callback, &stopped);
            match super::shard::resolve_plan(self, query.plan(self)).await {
                Some(plan) => {
                    let policy = &self.config().retry;
                    let mut bands: Vec<ShardStreamFuture<'_>> =
                        Vec::with_capacity(plan.bands.len());
                    for band in &plan.bands {
                        let query = query.band(band);
                        bands.push(Box::pin(tracing::Instrument::instrument(
                            async move {
                                let band_started = std::time::Instant::now();
                                // Per-band no-resume guard: a band that has
                                // handed rows to the callback must not replay
                                // from chunk zero, while a sibling's delivery
                                // leaves this band's retry budget intact.
                                let delivered = AtomicBool::new(false);
                                let outcome = async {
                                    // Each band takes its OWN permit; the
                                    // joining driver holds none.
                                    let _permit = self.acquire_request_permit().await?;
                                    run_streaming_retry_loop(
                                        self.session(),
                                        policy,
                                        endpoint,
                                        &delivered,
                                        |snap| {
                                            self.deliver_ticks(
                                                &*query, snap.uuid, idle, callback, &delivered,
                                                stopped,
                                            )
                                        },
                                    )
                                    .await
                                }
                                .await;
                                let delivered = delivered.load(Ordering::Relaxed);
                                tracing::debug!(
                                    delivered,
                                    ok = outcome.is_ok(),
                                    elapsed_ms = band_started.elapsed().as_millis() as u64,
                                    "shard band finished"
                                );
                                (delivered, outcome)
                            },
                            super::shard::band_span(band),
                        )));
                    }
                    super::shard::join_streaming_shards(&plan.bands, bands).await?;
                }
                None => {
                    let _permit = self.acquire_request_permit().await?;
                    let delivered = AtomicBool::new(false);
                    run_streaming_retry_loop(
                        self.session(),
                        &self.config().retry,
                        endpoint,
                        &delivered,
                        |snap| {
                            self.deliver_ticks(
                                &*query, snap.uuid, idle, callback, &delivered, stopped,
                            )
                        },
                    )
                    .await?;
                }
            }
            metrics::histogram!("thetadatadx.grpc.latency_ms", "endpoint" => endpoint)
                .record(started.elapsed().as_secs_f64() * 1_000.0);
            Ok(())
        })
        .await
    }

    /// One attempt of a streamed call: open `query`'s server stream, parse
    /// each chunk with `parse`, pair its rows with the columns its wire
    /// carried, each row's root included, and hand the [`Ticks`] to
    /// `callback` under its lock, marking `delivered` once a chunk with rows
    /// has reached it (the no-resume guard read by
    /// [`run_streaming_retry_loop`]).
    ///
    /// The lock is held across the callback's await, so concurrent bands of
    /// a fan-out never overlap callback runs. A `Break` from the callback
    /// stops this drain, and `stopped`, shared by every band of the call,
    /// keeps any band from opening a request or calling the callback again.
    /// The flag is read and set under the lock, so no call slips in after
    /// the one that returned `Break`. The first parse failure is terminal:
    /// it breaks the drain and surfaces after the stream is released.
    ///
    /// # Errors
    ///
    /// Propagates open, stream and decode errors, or the first parse failure.
    async fn deliver_ticks<T>(
        &self,
        query: &dyn EndpointQuery,
        uuid: String,
        idle: Option<Duration>,
        callback: &tokio::sync::Mutex<&mut ChunkCallback<'_, T>>,
        delivered: &AtomicBool,
        stopped: &AtomicBool,
    ) -> Result<(), Error>
    where
        T: DecodeRow + WireColumns + Send,
    {
        // The callback ended the call: a band still waiting to start opens
        // no request.
        if stopped.load(Ordering::Relaxed) {
            return Ok(());
        }
        let lease = self.channel();
        let mut stream = within_idle(idle, query.open(&lease, self.build_query_info(uuid)))
            .await?
            .map_err(Error::from)?;
        let max_message_size = stream.max_message_size();
        let mut schema = ChunkSchema::default();
        // Marks the callback's await as this client's delivery scope, so a
        // same-client request awaited inside the handler fails fast instead
        // of waiting on permits this pull holds (see
        // `acquire_request_permit`).
        let sem_addr = std::sync::Arc::as_ptr(&self.request_semaphore) as usize;
        while let Some(response) = within_idle(idle, stream.next()).await? {
            let mut response = response?;
            let ticks = {
                let bytes = decode::transport::decompress_chunk(&mut response, max_message_size)?;
                let table = WireTable::parse(&bytes)?;
                let headers = schema.headers(&table)?;
                let root = find_header(&headers, "root");
                let mut rows = Vec::new();
                let roots = decode_rows::<T>(&table, &headers, root, &mut rows)?;
                Ticks::new(rows, chunk_columns::<T>(&headers, root, &roots))
            };
            // Only a chunk with rows marks the stream delivered: an empty
            // chunk hands the callback nothing a replay could duplicate.
            let delivered_nonempty = !ticks.is_empty();
            let mut callback = callback.lock().await;
            if stopped.load(Ordering::Relaxed) {
                return Ok(());
            }
            let callback_fut = (*callback)(ticks);
            if delivered_nonempty {
                delivered.store(true, Ordering::Relaxed);
            }
            if super::client::in_delivery_scope(sem_addr, callback_fut)
                .await
                .is_break()
            {
                stopped.store(true, Ordering::Relaxed);
                return Ok(());
            }
        }
        Ok(())
    }

    /// Send one generated endpoint's query and hand each chunk's column
    /// headers and cells to `handler` as the vendor sends them, unconverted:
    /// the body of every builder's `stream_tables`.
    ///
    /// The request goes upstream once as built, never split into bands, so
    /// the rows keep the vendor's order. `deadline` resolves as on every
    /// other call, and a `Break` from `handler` ends the call. Transient
    /// failures are retried only until the first rows reach `handler`.
    #[cfg(feature = "__internal")]
    pub(crate) async fn stream_tables<F, Fut>(
        &self,
        endpoint: &'static str,
        deadline: Option<std::time::Duration>,
        query: &dyn EndpointQuery,
        handler: F,
    ) -> Result<(), Error>
    where
        F: FnMut(Vec<String>, Vec<proto::DataValueList>) -> Fut,
        Fut: Future<Output = ControlFlow<()>>,
    {
        let (deadline, idle) =
            request_limits(deadline, self.config().market_data.request_timeout_secs);
        run_with_optional_deadline(deadline, async {
            tracing::debug!(endpoint, "gRPC streaming request");
            metrics::counter!("thetadatadx.grpc.requests", "endpoint" => endpoint).increment(1);
            let started = std::time::Instant::now();
            let _permit = self.acquire_request_permit().await?;
            let handler = tokio::sync::Mutex::new(handler);
            let delivered = AtomicBool::new(false);
            let (handler, delivered) = (&handler, &delivered);
            run_streaming_retry_loop(
                self.session(),
                &self.config().retry,
                endpoint,
                delivered,
                |snap| async move {
                    let stream = {
                        let lease = self.channel();
                        within_idle(idle, query.open(&lease, self.build_query_info(snap.uuid)))
                            .await?
                            .map_err(Error::from)?
                    };
                    self.for_each_chunk_async_control(stream, idle, |headers, rows| async move {
                        if !rows.is_empty() {
                            delivered.store(true, Ordering::Release);
                        }
                        (handler.lock().await)(headers, rows).await
                    })
                    .await
                },
            )
            .await?;
            metrics::histogram!("thetadatadx.grpc.latency_ms", "endpoint" => endpoint)
                .record(started.elapsed().as_secs_f64() * 1_000.0);
            Ok(())
        })
        .await
    }
}

/// Free-function body of [`MarketDataClient::collect_stream`]: drain all
/// streamed `ResponseData` chunks into one merged `DataTable`.
///
/// A free function because the receiver contributes nothing — every
/// input lives on the stream. Semantics are exactly the method's:
/// first-chunk header capture, mid-stream header-drift rejection,
/// `original_size`-capped pre-allocation, and "empty stream is a valid
/// empty table". The bulk-fetch shard driver collects its spawned
/// per-shard streams through [`collect_stream_typed`] instead, which
/// shares this chunk contract but parses each chunk as it lands.
///
/// # Errors
///
/// Same conditions as [`MarketDataClient::collect_stream`].
pub(crate) async fn collect_stream_table(
    mut stream: ServerStreaming<proto::ResponseData>,
    idle: Option<Duration>,
) -> Result<proto::DataTable, Error> {
    let mut all_rows = Vec::new();
    let mut headers: Vec<String> = Vec::new();
    let mut chunk_index: usize = 0;

    let max_message_size = stream.max_message_size();

    while let Some(response) = within_idle(idle, stream.next()).await? {
        let response = response?;

        // Use original_size as a rough pre-allocation hint on the first chunk.
        // Each DataValueList row is ~64 bytes on average (header-dependent),
        // so original_size / 64 gives a reasonable row-count estimate.
        //
        // Cap the hint at `max_message_size` so a hostile
        // `original_size = i32::MAX` cannot inflate `all_rows`'
        // capacity past the channel's configured ceiling before the
        // decompression layer rejects the payload.
        if all_rows.is_empty() && response.original_size > 0 {
            let hint = usize::try_from(response.original_size).unwrap_or(0);
            all_rows.reserve(hint.min(max_message_size) / 64);
        }

        let table = decode_chunk(response, max_message_size)?;
        if headers.is_empty() {
            headers = table.headers;
        } else if !table.headers.is_empty() && table.headers != headers {
            // Mid-stream schema drift: surface the mismatch so
            // downstream decoders do not read columns under the wrong
            // names. Silently keeping the first chunk's headers and
            // piling later rows under them would mislabel the data.
            return Err(decode::DecodeError::ChunkHeaderDrift {
                chunk_index,
                first: headers.join(","),
                chunk: table.headers.join(","),
            }
            .into());
        }
        all_rows.extend(table.data_table);
        chunk_index += 1;
    }

    // An empty stream is valid (e.g. no trades on a holiday) — return an
    // empty DataTable. Callers that need to
    // distinguish "no data" can check `table.data_table.is_empty()`.
    Ok(proto::DataTable {
        headers,
        data_table: all_rows,
    })
}

/// Typed twin of [`collect_stream_table`], behind every buffered typed
/// request: drain one response stream, decoding each chunk in place as it
/// lands, and accumulate the typed rows. Neither the response nor a chunk
/// is ever built as a proto table, so a multi-million-row pull costs one
/// chunk's bytes at a time plus its typed rows.
///
/// Chunk semantics are [`collect_stream_table`]'s: first-chunk header
/// capture, mid-stream header-drift rejection, first-chunk-header backfill
/// for a chunk that carries none, and "empty stream is a valid empty band".
/// A chunk's rows decode under the headers known when it lands, so rows
/// that arrive before any chunk carried headers fail as a missing header
/// rather than taking a later chunk's, as the sharded and streamed paths
/// always did. On top of those it folds the `root` (symbol) column
/// chunk by chunk ([`super::shard::RootColumn`]), so the frame's presence
/// and symbol come out identical to a whole-table `root_symbol` pass
/// without a second pass over the rows.
///
/// Runs inside one `run_unary_retry_loop` attempt; all accumulation state
/// is local to the call, so a replayed attempt starts empty. `produced`,
/// a shard band's cross-attempt row flag (the buffered twin of the
/// streaming `delivered` guard), is set as soon as any chunk decodes to
/// rows: on an error the attempt-local rows are discarded, and the flag
/// is what lets `join_shards` refuse to fold a rows-then-`NotFound` band
/// to empty.
///
/// # Errors
///
/// Same conditions as [`collect_stream_table`], plus the first typed
/// decode error, which is terminal for the attempt.
pub(crate) async fn collect_stream_typed<T: DecodeRow>(
    mut stream: ServerStreaming<proto::ResponseData>,
    produced: Option<&AtomicBool>,
    idle: Option<Duration>,
) -> Result<super::shard::TypedBand<T>, Error> {
    let mut collect = TypedCollect::default();
    let max_message_size = stream.max_message_size();
    while let Some(response) = within_idle(idle, stream.next()).await? {
        collect.fold_response(response?, max_message_size)?;
        if let Some(produced) = produced
            && !collect.rows.is_empty()
        {
            produced.store(true, Ordering::Relaxed);
        }
    }
    Ok(collect.into_band())
}

/// Decode a recorded response's chunks into the rows and columns a buffered
/// request returns for them, exactly as the request decodes them: the
/// request path without its transport, for the bindings' and benchmarks'
/// offline decode.
///
/// # Errors
///
/// Same conditions as a buffered request's decode, under the crate's default
/// per-chunk ceiling.
#[cfg(feature = "__internal")]
pub fn decode_response<T: DecodeRow + WireColumns>(
    chunks: Vec<proto::ResponseData>,
) -> Result<Ticks<T>, Error> {
    let mut collect = TypedCollect::default();
    for chunk in chunks {
        collect.fold_response(chunk, decode::transport::DEFAULT_MAX_MESSAGE_SIZE)?;
    }
    Ok(super::shard::band_ticks(collect.into_band()))
}

/// A response's schema across its chunks: the first chunk's headers, which
/// every later chunk must repeat or leave out.
#[derive(Default)]
struct ChunkSchema {
    headers: Vec<String>,
    chunk_index: usize,
}

impl ChunkSchema {
    /// The headers the next chunk, `table`, decodes under: its own, kept as
    /// the schema when they are the first, or the schema when it carries
    /// none.
    ///
    /// # Errors
    ///
    /// [`decode::DecodeError::ChunkHeaderDrift`] when the chunk carries
    /// headers other than the schema's, so its rows are never read under the
    /// wrong names; a protobuf error instead when that chunk also holds a
    /// malformed row.
    fn headers(&mut self, table: &WireTable<'_>) -> Result<Vec<&str>, Error> {
        let chunk_index = self.chunk_index;
        self.chunk_index += 1;
        if self.headers.is_empty() {
            self.headers = table.headers.iter().map(|h| (*h).to_owned()).collect();
        } else if !table.headers.is_empty()
            && !table
                .headers
                .iter()
                .copied()
                .eq(self.headers.iter().map(String::as_str))
        {
            // A malformed row fails the chunk as protobuf first, as when the
            // chunk was decoded whole before its headers were compared.
            if let Some(err) = table.malformed_row(0) {
                return Err(err);
            }
            return Err(decode::DecodeError::ChunkHeaderDrift {
                chunk_index,
                first: self.headers.join(","),
                chunk: table.headers.join(","),
            }
            .into());
        }
        Ok(self.headers.iter().map(String::as_str).collect())
    }
}

/// Accumulator behind [`collect_stream_typed`]: one response's typed rows,
/// schema, and root-column fold.
///
/// The per-chunk step lives on this struct rather than inline in the
/// drain loop so the chunk contract — header capture / drift rejection,
/// decode under the response schema, root constancy fold, row append — is
/// unit-testable with synthetic chunks (`ServerStreaming` has no
/// in-memory constructor; see `streaming_decode_contract`).
struct TypedCollect<T> {
    schema: ChunkSchema,
    root: super::shard::RootColumn,
    rows: Vec<T>,
}

impl<T> Default for TypedCollect<T> {
    fn default() -> Self {
        Self {
            schema: ChunkSchema::default(),
            root: super::shard::RootColumn::default(),
            rows: Vec::new(),
        }
    }
}

impl<T: DecodeRow> TypedCollect<T> {
    /// Decompress one chunk as it arrived and fold it.
    fn fold_response(
        &mut self,
        mut response: proto::ResponseData,
        max_message_size: usize,
    ) -> Result<(), Error> {
        let bytes = decode::transport::decompress_chunk(&mut response, max_message_size)?;
        self.fold_chunk(&WireTable::parse(&bytes)?)
    }

    /// Fold one chunk: enforce the first-chunk header contract, decode its
    /// rows onto the response's under the response schema, and fold their
    /// root cells.
    fn fold_chunk(&mut self, table: &WireTable<'_>) -> Result<(), Error> {
        let headers = self.schema.headers(table)?;
        let root = find_header(&headers, "root");
        let rows_before = self.rows.len();
        let roots = decode_rows(table, &headers, root, &mut self.rows)?;
        self.root.observe_chunk(rows_before, roots.iter().copied());
        Ok(())
    }

    fn into_band(self) -> super::shard::TypedBand<T> {
        super::shard::TypedBand {
            headers: self.schema.headers,
            rows: self.rows,
            root: self.root,
        }
    }
}

/// Decode one streamed `ResponseData` and apply the first-chunk header
/// contract shared by [`MarketDataClient::for_each_chunk`] and
/// [`MarketDataClient::for_each_chunk_async`]: record the first non-empty
/// header row into `saved_headers`, and reject a later chunk whose
/// non-empty headers drift from it
/// (`decode::DecodeError::ChunkHeaderDrift`). The caller resolves which
/// header slice to hand the callback (the chunk's own or the preserved
/// first-chunk schema) since that borrow cannot outlive this helper.
fn decode_chunk_checked(
    response: proto::ResponseData,
    max_message_size: usize,
    saved_headers: &mut Option<Vec<String>>,
    chunk_index: usize,
) -> Result<proto::DataTable, Error> {
    let table = decode_chunk(response, max_message_size)?;
    if saved_headers.is_none() && !table.headers.is_empty() {
        *saved_headers = Some(table.headers.clone());
    } else if let Some(first) = saved_headers.as_deref()
        && !table.headers.is_empty()
        && table.headers.as_slice() != first
    {
        return Err(decode::DecodeError::ChunkHeaderDrift {
            chunk_index,
            first: first.join(","),
            chunk: table.headers.join(","),
        }
        .into());
    }
    Ok(table)
}

/// Decode a single `ResponseData` chunk (zstd decompress + `DataTable`
/// decode) inline on the caller's task, keeping the chunk on its
/// producing connection and avoiding cross-thread hand-off at every
/// production-reachable concurrency, including multi-chunk streams.
fn decode_chunk(
    response: proto::ResponseData,
    max_message_size: usize,
) -> Result<proto::DataTable, Error> {
    let mut response = response;
    decode::decode_data_table_with_max(&mut response, max_message_size)
}

#[cfg(test)]
mod streaming_decode_contract {
    //! Contract pin: the chunk-by-chunk decode primitive behind
    //! `for_each_chunk` and the local server's responses must surface
    //! chunks ONE AT A TIME and never carry a per-chunk
    //! `proto::DataTable` past its handler invocation.
    //!
    //! The contract these tests pin is the structural property that
    //! distinguishes the streaming variant from the buffered
    //! `IntoFuture` path: the buffered path's `collect_stream` accumulates
    //! `Vec<DataValueList>` across every chunk (~64 bytes × row-count
    //! resident peak); the streaming primitive `for_each_chunk` keeps
    //! exactly one chunk live at a time, then drops it before fetching
    //! the next. A regression that re-introduced the row accumulator
    //! inside `for_each_chunk` would be invisible to the existing tick
    //! parsers (which are per-table pure) but would re-open the 6×
    //! memory amplification reported on `option_history_quote(QQQ, 1DTE,
    //! interval=tick, strike_range=5)`.
    //!
    //! These tests construct synthetic `proto::ResponseData` chunks
    //! and route them through the same `decode_chunk` primitive both
    //! `collect_stream` and `for_each_chunk` use, asserting:
    //!
    //! 1. Each chunk decodes to its own row set in isolation.
    //! 2. The total ticks observed across N chunks equals the sum of
    //!    per-chunk row counts (no double-counting from the retry shell).
    //! 3. The `max_message_size` ceiling is enforced on every chunk —
    //!    a hostile `original_size` cannot bypass the bound by riding
    //!    inside a streaming response.

    use super::*;
    use crate::error::DecompressErrorKind;
    use crate::proto;

    /// Build a `proto::ResponseData` carrying a `DataTable` of two-column
    /// rows (`symbol`, `count`) — schema-agnostic shape that the
    /// `extract_text_column` decoder can read back without going through
    /// the per-tick parsers (which require the v3-canonical column
    /// names).
    fn make_chunk(rows: &[(&str, i64)]) -> proto::ResponseData {
        let table = proto::DataTable {
            headers: vec!["symbol".to_string(), "count".to_string()],
            data_table: rows
                .iter()
                .map(|(sym, count)| proto::DataValueList {
                    values: vec![
                        proto::DataValue {
                            data_type: Some(proto::data_value::DataType::Text(sym.to_string())),
                        },
                        proto::DataValue {
                            data_type: Some(proto::data_value::DataType::Number(*count)),
                        },
                    ],
                })
                .collect(),
        };
        let encoded = prost::Message::encode_to_vec(&table);
        proto::ResponseData {
            compression_description: Some(proto::CompressionDescription {
                algo: proto::CompressionAlgo::None as i32,
                level: 0,
            }),
            original_size: 0,
            compressed_data: encoded,
        }
    }

    #[test]
    fn decode_chunk_decodes_each_chunk_in_isolation() {
        // Each chunk's owned `ResponseData` is consumed by value, the
        // working buffer is freed before the next chunk is fetched,
        // and the returned `DataTable` carries exactly the rows the
        // chunk encoded. Pins the per-chunk decode primitive — the
        // higher-level `for_each_chunk` peak-memory contract is
        // exercised by the integration tests in `tests/`.
        let chunks = vec![
            make_chunk(&[("AAPL", 1), ("MSFT", 2)]),
            make_chunk(&[("GOOG", 3)]),
            make_chunk(&[("NVDA", 4), ("AMD", 5), ("INTC", 6)]),
        ];
        let mut per_chunk_row_counts = Vec::new();
        let mut total_rows = 0_usize;
        let max = 4 * 1024 * 1024;
        for chunk in chunks {
            let table = decode_chunk(chunk, max).expect("inline decode");
            per_chunk_row_counts.push(table.data_table.len());
            total_rows += table.data_table.len();
        }
        assert_eq!(per_chunk_row_counts, vec![2, 1, 3]);
        assert_eq!(total_rows, 6);
    }

    #[test]
    fn decode_chunk_checked_preserves_first_headers_and_guards_drift() {
        // The header contract shared by `for_each_chunk` and
        // `for_each_chunk_async`: the first non-empty header row is
        // preserved, a later chunk with matching headers passes, and a
        // later chunk whose non-empty headers disagree is rejected as
        // `ChunkHeaderDrift`.
        let max = 4 * 1024 * 1024;
        let mut saved: Option<Vec<String>> = None;

        let first = decode_chunk_checked(make_chunk(&[("AAPL", 1)]), max, &mut saved, 0)
            .expect("first chunk decodes");
        assert_eq!(first.headers, vec!["symbol", "count"]);
        assert_eq!(saved, Some(vec!["symbol".to_string(), "count".to_string()]));

        // A matching-header chunk is accepted and leaves the saved
        // schema untouched.
        decode_chunk_checked(make_chunk(&[("MSFT", 2)]), max, &mut saved, 1)
            .expect("matching headers accepted");

        // A drifting-header chunk is rejected before the callback runs.
        let drift = proto::DataTable {
            headers: vec!["ticker".to_string(), "n".to_string()],
            data_table: vec![],
        };
        let encoded = prost::Message::encode_to_vec(&drift);
        let drift_chunk = proto::ResponseData {
            compression_description: Some(proto::CompressionDescription {
                algo: proto::CompressionAlgo::None as i32,
                level: 0,
            }),
            original_size: 0,
            compressed_data: encoded,
        };
        let err = decode_chunk_checked(drift_chunk, max, &mut saved, 2)
            .expect_err("drifting headers must be rejected");
        let Error::Decode {
            source: Some(src), ..
        } = &err
        else {
            panic!("drift must surface as Error::Decode, got {err:?}");
        };
        assert!(
            matches!(
                src.downcast_ref::<decode::DecodeError>(),
                Some(decode::DecodeError::ChunkHeaderDrift { chunk_index: 2, .. })
            ),
            "drift source must be ChunkHeaderDrift at chunk_index 2, got {src:?}"
        );
    }

    #[test]
    fn chunk_columns_project_wire_columns_and_symbol() {
        let table = proto::DataTable {
            headers: vec![
                "symbol".to_string(),
                "ms_of_day".to_string(),
                "sequence".to_string(),
                "price".to_string(),
                "date".to_string(),
            ],
            data_table: vec![proto::DataValueList {
                values: vec![
                    proto::DataValue {
                        data_type: Some(proto::data_value::DataType::Text("SPY".into())),
                    },
                    proto::DataValue {
                        data_type: Some(proto::data_value::DataType::Number(34_200_000)),
                    },
                    proto::DataValue {
                        data_type: Some(proto::data_value::DataType::Number(1)),
                    },
                    proto::DataValue {
                        data_type: Some(proto::data_value::DataType::Number(50_125)),
                    },
                    proto::DataValue {
                        data_type: Some(proto::data_value::DataType::Number(20_260_701)),
                    },
                ],
            }],
        };
        let bytes = prost::Message::encode_to_vec(&table);
        let table = WireTable::parse(&bytes).expect("chunk reads");
        let root = find_header(&table.headers, "root");
        let mut rows = Vec::<crate::TradeTick>::new();
        let roots = decode_rows(&table, &table.headers, root, &mut rows).expect("rows decode");
        let columns = chunk_columns::<crate::TradeTick>(&table.headers, root, &roots);
        assert!(columns.contains("ms_of_day"));
        assert!(columns.contains("sequence"));
        assert!(columns.contains("price"));
        assert!(columns.contains("date"));
        assert!(!columns.contains("expiration"));
        assert!(!columns.contains("strike"));
        assert!(!columns.contains("right"));
        assert_eq!(columns.symbol(), Some("SPY"));
    }

    #[tokio::test]
    async fn for_each_chunk_async_awaits_each_chunk_once_in_order() {
        // Mirrors `decode_chunk_decodes_each_chunk_in_isolation` for the
        // async driver: each chunk's future is awaited to completion
        // before the next chunk is decoded (in-order, once-per-chunk,
        // chunk-freed-before-next backpressure). `ServerStreaming` has no
        // in-memory constructor, so we drive the same `decode_chunk_checked`
        // + await-per-chunk loop `for_each_chunk_async` runs.
        let chunks = vec![
            make_chunk(&[("AAPL", 1), ("MSFT", 2)]),
            make_chunk(&[("GOOG", 3)]),
            make_chunk(&[("NVDA", 4), ("AMD", 5), ("INTC", 6)]),
        ];
        let max = 4 * 1024 * 1024;
        let mut saved: Option<Vec<String>> = None;
        let mut order = Vec::new();
        // A shared counter the callback future bumps on entry and clears
        // on exit: if two chunks were ever in flight at once it would read
        // 2 and trip the assert. Sequential await-before-next keeps it at 1.
        let active = std::rc::Rc::new(std::cell::Cell::new(0u32));

        let f = |_headers: Vec<String>, rows: Vec<proto::DataValueList>| {
            let active = active.clone();
            let count = rows.len();
            async move {
                active.set(active.get() + 1);
                assert_eq!(active.get(), 1, "at most one chunk future in flight");
                active.set(active.get() - 1);
                count
            }
        };

        for (chunk_index, chunk) in chunks.into_iter().enumerate() {
            let proto::DataTable {
                headers,
                data_table,
            } = decode_chunk_checked(chunk, max, &mut saved, chunk_index).expect("decode");
            order.push(f(headers, data_table).await);
        }
        assert_eq!(order, vec![2, 1, 3]);
    }

    /// Fold one built chunk into `collect` as a request folds it: from the
    /// chunk's encoded bytes.
    fn fold_table<T: DecodeRow>(
        collect: &mut TypedCollect<T>,
        table: &proto::DataTable,
    ) -> Result<(), Error> {
        let bytes = prost::Message::encode_to_vec(table);
        collect.fold_chunk(&WireTable::parse(&bytes)?)
    }

    /// [`fold_table`] for rows of one text and one number.
    fn fold<T: DecodeRow>(
        collect: &mut TypedCollect<T>,
        headers: &[&str],
        rows: &[(&str, i64)],
    ) -> Result<(), Error> {
        let table = proto::DataTable {
            headers: headers.iter().map(|s| (*s).to_string()).collect(),
            data_table: rows
                .iter()
                .map(|(sym, count)| proto::DataValueList {
                    values: vec![
                        proto::DataValue {
                            data_type: Some(proto::data_value::DataType::Text(sym.to_string())),
                        },
                        proto::DataValue {
                            data_type: Some(proto::data_value::DataType::Number(*count)),
                        },
                    ],
                })
                .collect(),
        };
        fold_table(collect, &table)
    }

    /// A symbol cell without text reads as no symbol: it neither takes the
    /// symbol of the row above nor becomes an empty one.
    #[test]
    fn typed_collect_reads_a_symbol_cell_without_text_as_none() {
        use crate::mdds::shard::RootColumn;
        use proto::data_value::DataType;
        let fold = |cells: [Option<DataType>; 2]| {
            let table = proto::DataTable {
                headers: vec!["symbol".into()],
                data_table: cells
                    .map(|data_type| proto::DataValueList {
                        values: vec![proto::DataValue { data_type }],
                    })
                    .to_vec(),
            };
            let mut collect = TypedCollect::<Count>::default();
            fold_table(&mut collect, &table).expect("chunk folds");
            collect.into_band().root
        };
        assert_eq!(
            fold([Some(DataType::Number(1)), Some(DataType::NullValue(0))]),
            RootColumn::Uniform(None)
        );
        assert_eq!(
            fold([Some(DataType::Text("SPY".into())), None]),
            RootColumn::PerRow(vec![Some("SPY".into()), None])
        );
    }

    /// Test row: each wire row's `count` cell, whatever the headers.
    #[derive(Debug, PartialEq)]
    struct Count(i64);

    impl DecodeRow for Count {
        type Layout = ();

        fn layout(_: &[&str], _: usize) -> Result<(), decode::DecodeError> {
            Ok(())
        }

        fn decode_row(
            cells: &[decode::wire::Cell<'_>],
            (): &(),
            _: usize,
        ) -> Result<Self, decode::DecodeError> {
            Ok(Self(match cells.get(1) {
                Some(decode::wire::Cell::Number(n)) => *n,
                _ => -1,
            }))
        }
    }

    #[test]
    fn typed_collect_decodes_per_chunk_and_folds_root_constancy() {
        // The buffered collector must decode chunk at a time (rows decoded
        // and appended per chunk, never a whole-response proto table) and
        // fold the root column's constancy the way the streaming path's
        // `chunk_columns` reads it per chunk.
        let mut collect = TypedCollect::<Count>::default();
        fold(
            &mut collect,
            &["symbol", "count"],
            &[("SPY", 1), ("SPY", 2)],
        )
        .expect("first chunk folds");
        // A chunk that carries no headers decodes under the preserved
        // first-chunk schema — the same backfill the streaming delivery
        // paths apply per chunk.
        fold(&mut collect, &[], &[("SPY", 3)])
            .expect("headerless chunk folds under the saved schema");
        let band = collect.into_band();
        assert_eq!(band.rows, vec![Count(1), Count(2), Count(3)]);
        assert_eq!(band.headers, vec!["symbol", "count"]);
        // The wire root column ("symbol" resolves via the shared header
        // alias) was constant: one broadcast value, no per-row
        // materialization.
        assert_eq!(
            band.root,
            crate::mdds::shard::RootColumn::Uniform(Some("SPY".into()))
        );
    }

    #[test]
    fn typed_collect_materializes_per_row_root_on_divergence() {
        let mut collect = TypedCollect::<Count>::default();
        fold(
            &mut collect,
            &["symbol", "count"],
            &[("SPY", 1), ("SPY", 2)],
        )
        .expect("first chunk folds");
        fold(&mut collect, &["symbol", "count"], &[("QQQ", 3)]).expect("divergent chunk folds");
        let band = collect.into_band();
        // The uniform prefix expanded, so per-row values stay aligned
        // with the typed rows — exactly what the whole-table
        // `root_symbol` pass would have produced.
        assert_eq!(
            band.root,
            crate::mdds::shard::RootColumn::PerRow(vec![
                Some("SPY".into()),
                Some("SPY".into()),
                Some("QQQ".into()),
            ])
        );
    }

    #[test]
    fn typed_collect_without_root_header_stays_unobserved() {
        let mut collect = TypedCollect::<Count>::default();
        fold(&mut collect, &["ms", "count"], &[("x", 1)]).expect("chunk folds");
        assert_eq!(
            collect.into_band().root,
            crate::mdds::shard::RootColumn::Unobserved
        );
    }

    #[test]
    fn typed_collect_rejects_mid_stream_header_drift() {
        // Same rejection as `collect_stream_table` / the streaming
        // paths: a later chunk whose non-empty headers disagree with the
        // response schema fails before its rows are decoded.
        let mut collect = TypedCollect::<Count>::default();
        fold(&mut collect, &["symbol", "count"], &[("SPY", 1)]).expect("first chunk folds");
        let err = fold(&mut collect, &["ticker", "n"], &[("SPY", 2)])
            .expect_err("drifting headers must be rejected");
        let Error::Decode {
            source: Some(src), ..
        } = &err
        else {
            panic!("drift must surface as Error::Decode, got {err:?}");
        };
        assert!(
            matches!(
                src.downcast_ref::<decode::DecodeError>(),
                Some(decode::DecodeError::ChunkHeaderDrift { chunk_index: 1, .. })
            ),
            "drift source must be ChunkHeaderDrift at chunk_index 1, got {src:?}"
        );

        // A drifting chunk that also holds a malformed row fails as
        // protobuf, as it did when the chunk was decoded whole before its
        // headers were compared.
        let mut bytes = prost::Message::encode_to_vec(&proto::DataTable {
            headers: vec!["ticker".into(), "n".into()],
            data_table: vec![],
        });
        // A row whose one cell claims five bytes the row does not hold.
        bytes.extend_from_slice(&[0x12, 0x02, 0x0a, 0x05]);
        let err = collect
            .fold_chunk(&WireTable::parse(&bytes).expect("the top level reads"))
            .expect_err("a malformed row must fail the chunk");
        assert!(
            matches!(
                err,
                Error::Decode {
                    kind: crate::error::DecodeErrorKind::Protobuf(_),
                    ..
                }
            ),
            "{err:?}"
        );
    }

    #[test]
    fn typed_collect_surfaces_the_first_decode_failure() {
        let mut collect = TypedCollect::<crate::TradeTick>::default();
        let err = fold(&mut collect, &["symbol", "count"], &[("SPY", 1)])
            .expect_err("a missing required column is terminal for the chunk");
        let Error::Decode {
            source: Some(src), ..
        } = &err
        else {
            panic!("expected a decode-class error, got {err:?}");
        };
        assert!(
            matches!(
                src.downcast_ref::<decode::DecodeError>(),
                Some(decode::DecodeError::MissingRequiredHeader { .. })
            ),
            "got {src:?}"
        );

        // The row a failure names counts from the start of the response.
        use proto::data_value::DataType;
        let chunk = |times: Vec<DataType>| proto::DataTable {
            headers: vec!["ms_of_day".into(), "price".into()],
            data_table: times
                .into_iter()
                .map(|time| proto::DataValueList {
                    values: [time, DataType::Number(100)]
                        .map(|cell| proto::DataValue {
                            data_type: Some(cell),
                        })
                        .to_vec(),
                })
                .collect(),
        };
        let mut collect = TypedCollect::<crate::TradeTick>::default();
        let good = chunk(vec![DataType::Number(1), DataType::Number(2)]);
        fold_table(&mut collect, &good).expect("two rows fold");
        let bad = chunk(vec![DataType::Text("x".into())]);
        let Err(Error::Decode {
            source: Some(src), ..
        }) = fold_table(&mut collect, &bad)
        else {
            panic!("a text time must fail the chunk");
        };
        assert!(
            matches!(
                src.downcast_ref::<decode::DecodeError>(),
                Some(decode::DecodeError::ColumnTypeMismatch { row: 2, .. })
            ),
            "got {src:?}"
        );
    }

    #[test]
    fn max_message_size_ceiling_enforced_per_chunk() {
        // A hostile peer that sets `original_size = i32::MAX` on a
        // single chunk inside a streaming response cannot bypass the
        // ceiling: the per-chunk decompression rejects it before
        // allocating, for raw tables and for buffered typed rows.
        let hostile = proto::ResponseData {
            compression_description: Some(proto::CompressionDescription {
                algo: proto::CompressionAlgo::Zstd as i32,
                level: 0,
            }),
            original_size: i32::MAX,
            compressed_data: vec![],
        };
        let max = 4 * 1024 * 1024;
        let typed = TypedCollect::<Count>::default().fold_response(hostile.clone(), max);
        for result in [decode_chunk(hostile, max).map(drop), typed] {
            assert!(matches!(
                result.expect_err("hostile original_size must be rejected before alloc"),
                Error::Decompress {
                    kind: DecompressErrorKind::MessageTooLarge { .. },
                    ..
                }
            ));
        }
    }
}
