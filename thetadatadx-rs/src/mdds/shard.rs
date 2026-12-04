//! Automatic sharding of large history pulls.
//!
//! One logical query becomes N sub-requests along a filter axis (date
//! band, time band, expiration), dispatched concurrently across the
//! channel pool. Date and time bands are cut from the request shape
//! alone, equal wall-clock duration on the time axis and equal day count
//! on the date axis, never from a sizing query. Balance is equal span, not
//! equal rows: a deliberate trade that costs zero extra round-trips and
//! zero per-endpoint tuning, and the concurrency win dominates the
//! residual row imbalance between bands. The one exception is a one-day
//! quoted chain over every expiration: a time band cannot cut its bars,
//! and every time band of its quote ticks still carries the whole chain.
//! It lists the day's contracts first (one request) and fans out one
//! request per expiration (see `resolve_plan`).
//!
//! Time bands overlap. Rows arrive in the order the server received them,
//! their millisecond timestamps can step back in that order, and a quote
//! carries no sequence number, so a seam cut by timestamp alone would put
//! a row received late ahead of rows received before it, and nothing in
//! the rows could put it back. Each band therefore runs
//! [`SEAM_OVERLAP_MS`] past the next band's start, and the rows both
//! bands return anchor the seam (see `stitch_seam`).
//!
//! The buffered `.await` path merges the shard responses back into
//! exactly the rows the single-stream response would have carried: in the
//! exact server order for single-contract / stock / index pulls, and for
//! chains in a deterministic canonical contract order with each
//! contract's rows in server order (see `merge_typed_in_order`). A seam it
//! cannot stitch runs the query again as one request. The chunk-streaming
//! `.stream*` path could stitch a seam only by holding back the whole later
//! band, so it never cuts a single day into time windows. It forwards each
//! band's chunks to the user handler as they arrive, with no merge and no
//! materialize, so chunks from different bands interleave in arrival order
//! while each band's own chunks stay in server order (see
//! `join_streaming_shards`). The server's per-account send rate caps a
//! single stream well below the account's aggregate budget, so the fan-out
//! multiplies bulk throughput without exceeding the pool's
//! concurrent-request budget.
//!
//! # Flow (buffered `.await` path)
//!
//! 1. The generated builder assembles its wire parameters once and
//!    projects them into a `ShardQuery`.
//! 2. `auto_plan` applies the [`BulkFetchPolicy`], the shardable-endpoint
//!    gate, axis selection, and the equal-span band cut: pure
//!    computation, no request issued. Anything that does not clearly
//!    benefit resolves to `None` and runs on today's single stream,
//!    byte-identical. `resolve_plan` then runs the contract list of an
//!    expiration split, the only plan that needs one.
//! 3. Each [`ShardBand`] is applied onto a clone of the original wire
//!    parameters — every shard is a normal terminal-parity query differing
//!    only in its band fields.
//! 4. Shards run as independent top-level requests (each takes its own
//!    request-semaphore permit), parsing each response chunk into typed
//!    rows as it arrives (`collect_stream_typed` in `mdds/stream.rs` —
//!    the proto rows are never buffered), a band the server reports
//!    empty (`NotFound`) contributes zero rows, and `merge_typed_in_order`
//!    reassembles the output (see its order note), stitching the seams of
//!    time bands. A seam it cannot stitch sends the query again as one
//!    request.
//!
//! The streaming `.stream*` path shares steps 1–3, with a plan that never
//! cuts a single day into time windows; step 4 becomes
//! `join_streaming_shards`, which drives the per-band streams concurrently
//! and forwards chunks instead of joining tables.
//!
//! # Band failure — blast radius
//!
//! A transient band failure recovers per band, inside the band's own
//! retry loop, before either join ever sees it: the buffered path
//! re-fetches the failed band from scratch (its partial collection is
//! attempt-local, nothing reached the caller, so the replay is
//! dedup-free), and a streaming band retries the same way while it has
//! not yet delivered a chunk. Only a band that exhausts its budget (or
//! fails non-retryably) is terminal. On the buffered path that fails
//! the whole query — a merged result missing a band cannot be
//! represented. On the streaming path the siblings DRAIN TO COMPLETION
//! instead of being cancelled — cancelling would truncate them at
//! arbitrary chunk boundaries, leaving ragged half-delivered windows,
//! while draining leaves exactly the failed bands' windows as the known
//! gaps — and the call returns [`crate::Error::PartialShardFetch`]
//! naming those windows so the caller can re-pull precisely the missing
//! slices (see `join_streaming_shards`).
//!
//! # Semaphore safety
//!
//! The joining driver never holds a request permit: each shard acquires
//! its own permit inside its spawned task, so a plan of any size makes
//! progress even at `pool_size == 1`: bands beyond the pool simply
//! queue for a permit.

use std::sync::Arc;

use crate::OptionContract;
use crate::auth::SessionToken;
use crate::columns::{Ticks, WireColumns};
use crate::config::{BulkFetchPolicy, RetryPolicy};
use crate::error::{Error, GrpcStatusKind};
use crate::grpc::{ChannelLease, ChannelPool};
use crate::proto;

use super::client::MarketDataClient;
use super::decode;
use super::decode::headers::find_header;

// ─── Date-range split math (shared with the Python binding) ─────────────

/// Failure modes of the date-range split.
#[derive(Debug, thiserror::Error)]
pub enum ChunkError {
    /// A boundary string is not a valid `YYYYMMDD` Gregorian date. The
    /// first field is the offending input, the second a human-readable
    /// reason.
    #[error("invalid YYYYMMDD date '{0}': {1}")]
    InvalidDate(String, String),
    /// The requested range has its end before its start.
    #[error("end date {end} is before start date {start}")]
    EndBeforeStart {
        /// Requested (inclusive) start of the range.
        start: String,
        /// Requested (inclusive) end of the range.
        end: String,
    },
}

/// A single (inclusive) day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Ymd {
    year: u32,
    month: u32,
    day: u32,
}

impl Ymd {
    fn from_yyyymmdd(s: &str) -> Result<Self, ChunkError> {
        if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ChunkError::InvalidDate(
                s.to_string(),
                "must be 8 ASCII digits".into(),
            ));
        }
        let year = s[0..4]
            .parse::<i32>()
            .map_err(|e| ChunkError::InvalidDate(s.to_string(), format!("year: {e}")))?;
        let month = s[4..6]
            .parse::<u32>()
            .map_err(|e| ChunkError::InvalidDate(s.to_string(), format!("month: {e}")))?;
        let day = s[6..8]
            .parse::<u32>()
            .map_err(|e| ChunkError::InvalidDate(s.to_string(), format!("day: {e}")))?;
        if !crate::tdbe::time::is_valid_gregorian_date(year, month, day) {
            return Err(ChunkError::InvalidDate(
                s.to_string(),
                format!("{year:04}-{month:02}-{day:02} is not a valid Gregorian date in 1900-2100"),
            ));
        }
        Ok(Ymd {
            year: year as u32,
            month,
            day,
        })
    }

    fn to_yyyymmdd(self) -> String {
        format!("{:04}{:02}{:02}", self.year, self.month, self.day)
    }

    /// Days since 1970-01-01 (proleptic Gregorian).
    fn to_ord(self) -> i64 {
        crate::tdbe::time::civil_to_epoch_days(self.year as i32, self.month, self.day)
    }

    fn from_ord(z: i64) -> Self {
        // Inverse Rata Die (Howard Hinnant).
        let z = z + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp.wrapping_sub(9) } as u32;
        let y = if m <= 2 { y + 1 } else { y };
        Ymd {
            year: y as u32,
            month: m,
            day: d,
        }
    }
}

/// Maximum span accepted by the server (inclusive). The server caps a
/// single request at 365 days.
const MAX_SPAN_DAYS: i64 = 365;

/// Split `(start, end)` (YYYYMMDD strings, inclusive on both ends) into
/// chunks that each span at most 365 days. The returned chunks are
/// contiguous and cover the full range exactly once.
///
/// The ThetaData server rejects history ranges exceeding 365 calendar days
/// with a raw gRPC `InvalidArgument`; callers can turn an arbitrary
/// multi-year range into a series of server-accepted requests and
/// concatenate the results. Pure date arithmetic — no tokio, no client.
/// Also re-exported to Python as `thetadatadx.split_date_range`.
///
/// # Errors
///
/// Returns [`ChunkError::InvalidDate`] when either boundary is not a
/// valid `YYYYMMDD` Gregorian date, and [`ChunkError::EndBeforeStart`]
/// when `end` precedes `start`.
pub fn split_date_range(start: &str, end: &str) -> Result<Vec<(String, String)>, ChunkError> {
    let start_ord = Ymd::from_yyyymmdd(start)?.to_ord();
    let end_ord = Ymd::from_yyyymmdd(end)?.to_ord();
    if end_ord < start_ord {
        return Err(ChunkError::EndBeforeStart {
            start: start.into(),
            end: end.into(),
        });
    }
    if end_ord - start_ord < MAX_SPAN_DAYS {
        return Ok(vec![(start.to_string(), end.to_string())]);
    }

    let mut chunks = Vec::new();
    let mut cursor = start_ord;
    while cursor <= end_ord {
        let chunk_end = (cursor + MAX_SPAN_DAYS - 1).min(end_ord);
        chunks.push((
            Ymd::from_ord(cursor).to_yyyymmdd(),
            Ymd::from_ord(chunk_end).to_yyyymmdd(),
        ));
        cursor = chunk_end + 1;
    }
    Ok(chunks)
}

// ─── Public plan types ───────────────────────────────────────────────────

/// The filter axis a shard plan cuts along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShardAxis {
    /// Contiguous inclusive `start_date ..= end_date` sub-ranges.
    Date,
    /// Intraday `start_time ..= end_time` bands within one trading day,
    /// each overlapping the next by [`SEAM_OVERLAP_MS`].
    Time,
}

/// One shard's filter override. Applied onto a clone of the original wire
/// parameters; every other parameter is forwarded verbatim, so each shard
/// is a normal terminal-parity query.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShardBand {
    /// Inclusive date sub-range (`YYYYMMDD`, both ends), matching the
    /// server's inclusive `start_date` / `end_date` semantics.
    Date {
        /// Inclusive band start (`YYYYMMDD`).
        start_date: String,
        /// Inclusive band end (`YYYYMMDD`).
        end_date: String,
        /// Contract-side override for an option-chain fan-out, mirroring
        /// [`Self::Time`]'s `right`: `Some("call")` / `Some("put")` restricts
        /// the band to half the chain so the server assembles half the
        /// contracts per band. `None` for every non-chain band, which leaves
        /// the query's own `right` untouched.
        right: Option<String>,
    },
    /// Inclusive intraday window (`HH:MM:SS.mmm`, both ends), matching the
    /// server's inclusive `start_time` / `end_time` semantics at
    /// millisecond resolution. A band cut from a longer window runs a few
    /// seconds past the next band's start, and the rows both bands return
    /// anchor the seam between them.
    Time {
        /// Inclusive band start (`HH:MM:SS.mmm`).
        start_time: String,
        /// Inclusive band end (`HH:MM:SS.mmm`).
        end_time: String,
        /// Contract-side override for an option-chain fan-out: `Some("call")`
        /// / `Some("put")` restricts the band to half the chain so the
        /// server assembles half the contracts per band (the chain's real
        /// cost). `None` for every non-chain band, which leaves the
        /// query's own `right` untouched.
        right: Option<String>,
    },
    /// One expiration of an option chain over the query's whole window.
    /// A one-day quoted chain splits this way: each bar accumulates from
    /// the window start, so a time band would change it, and every time
    /// band of its quote ticks still carries the whole chain.
    Expiration {
        /// The band's expiration (`YYYYMMDD`).
        expiration: String,
        /// `Some("call")` / `Some("put")` restricts the band to one side of
        /// that expiration; `None` leaves the query's own `right` untouched.
        right: Option<String>,
    },
}

/// An equal-span fan-out plan for one logical history query: the
/// per-shard band overrides, in output order.
///
/// The automatic bulk-fetch path applies each band to a clone of the
/// builder call (bands only override the band fields; every other
/// parameter stays as issued). Treat a band that errors `NotFound` as
/// empty: the union of bands can still hold data. Concatenating the
/// per-band responses in band order, with each seam between time bands
/// stitched, reproduces the single-stream rows exactly; chain responses
/// land in a deterministic canonical contract order rather than the
/// server's own enumeration (see the order note on `merge_typed_in_order`
/// in this module's source).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShardPlan {
    /// Exhaustive band overrides in output order. Adjacent time bands of
    /// one right overlap by [`SEAM_OVERLAP_MS`]; every other band is
    /// disjoint from its neighbours.
    pub bands: Vec<ShardBand>,
    /// Set when the chain splits by expiration. The bands then come from
    /// the day's contract list ([`resolve_plan`]), and `bands` is what runs
    /// when the list fails or the chain is too small for the split to pay,
    /// an empty `bands` meaning the single stream.
    pub listing: Option<ChainListing>,
}

/// The contract list an expiration split reads before it fans out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChainListing {
    /// The chain's root.
    pub symbol: String,
    /// The query's day (`YYYYMMDD`).
    pub date: String,
    /// The query's `max_dte`, forwarded so the list names exactly the
    /// expirations the chain returns.
    pub max_dte: Option<i32>,
    /// The query's single right, `'C'` or `'P'`, when it names one.
    pub right: Option<char>,
    /// Whether each expiration splits again into a call and a put band.
    pub split_rights: bool,
    /// Rows one contract returns over the query's window: its bars at a
    /// bar interval, or one quote a second as the estimate for ticks.
    pub rows_per_contract: u64,
}

/// Wire-level view of a history query, as consumed by the shard planner.
///
/// Field values are the normalized wire strings the request carries
/// (`YYYYMMDD` dates, `HH:MM:SS[.mmm]` times, `call`/`put`/`both` rights).
/// The generated builders project their parameters into this shape
/// automatically.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ShardQuery {
    /// Underlying symbol / root.
    pub symbol: Option<String>,
    /// Option expiration (`YYYYMMDD` or `*`), when the query has one.
    pub expiration: Option<String>,
    /// Option strike (wire form, `*` for the chain), when present.
    pub strike: Option<String>,
    /// Option right (`call` / `put` / `both`), when present.
    pub right: Option<String>,
    /// Single trading date (`YYYYMMDD`), when the query names one.
    pub date: Option<String>,
    /// Inclusive range start (`YYYYMMDD`), when the query names a range.
    pub start_date: Option<String>,
    /// Inclusive range end (`YYYYMMDD`), when the query names a range.
    pub end_date: Option<String>,
    /// Intraday window start (`HH:MM:SS[.mmm]` or ms-of-day digits).
    pub start_time: Option<String>,
    /// Intraday window end (`HH:MM:SS[.mmm]` or ms-of-day digits).
    pub end_time: Option<String>,
    /// Bar / snapshot interval as issued (`tick`, `1s`, `1m`, ...).
    pub interval: Option<String>,
    /// Implied-volatility method of a binomial Greeks query, when present.
    pub implied_vol_method: Option<String>,
    /// Days-to-expiration cap of a chain query, when present.
    pub max_dte: Option<i32>,
}

// ─── Wire-field projection helpers (used by the endpoint macros) ─────────

/// Request fields the shard machinery reads or writes come in two proto
/// spellings — `string` and `optional string` — depending on the endpoint.
/// This trait erases that difference for the generated projection macros.
pub(crate) trait WireParam {
    fn opt_str(&self) -> Option<String>;
    fn set_str(&mut self, v: &str);
}

impl WireParam for String {
    fn opt_str(&self) -> Option<String> {
        if self.is_empty() {
            None
        } else {
            Some(self.clone())
        }
    }
    fn set_str(&mut self, v: &str) {
        *self = v.to_string();
    }
}

impl WireParam for Option<String> {
    fn opt_str(&self) -> Option<String> {
        self.as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }
    fn set_str(&mut self, v: &str) {
        *self = Some(v.to_string());
    }
}

/// Multi-symbol snapshot fields. Snapshot endpoints are never shardable,
/// so the projection reads nothing from them.
impl WireParam for Vec<String> {
    fn opt_str(&self) -> Option<String> {
        None
    }
    fn set_str(&mut self, _v: &str) {}
}

/// Read a wire field into its `ShardQuery` slot (macro shim).
pub(crate) fn opt_wire_str<T: WireParam>(v: &T) -> Option<String> {
    v.opt_str()
}

/// Write a band value onto a wire field (macro shim).
pub(crate) fn set_wire_str<T: WireParam>(field: &mut T, v: &str) {
    field.set_str(v);
}

// ─── Shardable endpoints ─────────────────────────────────────────────────

/// Expands the endpoint table into `is_shardable_history_endpoint`: an
/// endpoint may shard when its entry is marked `#[bands]`.
macro_rules! shardable {
    ($( $(#[$attr:ident])* $shape:ident $name:ident { $($body:tt)* } )*) => {
        /// Whether the endpoint method named `endpoint` may shard.
        ///
        /// An endpoint may shard when a fan-out can split its pull: intraday
        /// history (tick / bar / greeks) carrying the `start_time` /
        /// `end_time` window, whose bands split the window, and every
        /// `at_time` family over a date range, whose per-day compute
        /// parallelizes across date bands (measured ~10x on a one-year stock
        /// at_time pull). A concrete single-contract option at_time is sparse
        /// and is declined at runtime in `plan_query`; a `*` chain shards.
        /// Snapshots, lists and the daily-only EOD / open-interest /
        /// greeks-EOD families return bounded responses that a fan-out cannot
        /// help, and always run on the single-stream path.
        ///
        /// `shardable_set_matches_registry_bandable` in this module's tests
        /// ties the marks to that property, so a bandable endpoint added to
        /// the table without `#[bands]` cannot silently never-shard.
        fn is_shardable_history_endpoint(endpoint: &str) -> bool {
            match endpoint {
                $( stringify!($name) => bands!($($attr)*), )*
                _ => false,
            }
        }
    };
}

/// Whether an entry's attributes mark it `#[bands]`.
macro_rules! bands {
    () => {
        false
    };
    (bands) => {
        true
    };
}

crate::__endpoints! { shardable {} }

/// Why a query did not shard. Logged at `debug` by [`auto_plan`] so an
/// operator wondering why a pull ran on a single stream can see the
/// gate that declined it; never surfaced to callers (the planner returns
/// `Option`, with `None` for a query that stays a single stream).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShardDecline {
    /// Endpoint is not marked `#[bands]` in the endpoint table.
    UnlistedEndpoint,
    /// The request shape offers no cut axis (no multi-day range and no
    /// single-day intraday window).
    NoAxis,
    /// Resolved fan-out width `< 2` — nothing to fan out across.
    WidthUnderTwo,
    /// An axis was selected but its window fields do not parse (or the
    /// window is inverted), so no bands can be cut from it.
    MalformedWindow,
    /// Bounded-interval single-contract pull whose bar grid provably
    /// stays under [`SHARD_MIN_GRID_ROWS`].
    SmallGrid,
    /// Window too narrow for two bands of [`MIN_SHARD_BAND_MS`].
    NarrowWindow,
    /// Bounded-interval query on the time axis. Interval bars
    /// accumulate from the request's own window start (cumulative vwap
    /// on OHLC bars, last-tick carry on quote / greeks bars), so any
    /// mid-window band seam re-anchors that accumulation and changes
    /// bar VALUES even when the row count matches; a time-banded pull
    /// cannot reproduce the single stream. Tick pulls carry no bars and
    /// time-shard freely; date bands are unaffected (bars re-anchor at
    /// each day's own window start either way), and a chain still splits
    /// by expiration or right over the whole window.
    IntervalBars,
    /// Single-day tick pull on the streaming path, which never cuts a day
    /// into time windows: chunks are forwarded as they arrive, and a seam
    /// could only be stitched by holding back the whole later window.
    StreamedDay,
    /// Pull issued from inside this client's own streaming delivery
    /// handler: the outer pull holds the request pool until the handler
    /// returns, so extra bands could only queue behind permits that
    /// cannot free while the handler waits on them.
    InsideDeliveryHandler,
}

impl ShardDecline {
    fn as_str(self) -> &'static str {
        match self {
            Self::UnlistedEndpoint => "endpoint is not a shardable history endpoint",
            Self::NoAxis => "request shape has no cut axis",
            Self::WidthUnderTwo => "fan-out width under two",
            Self::MalformedWindow => "band window does not parse",
            Self::SmallGrid => "bar grid provably small",
            Self::NarrowWindow => "window too narrow for two bands",
            Self::IntervalBars => "bounded-interval bars anchor to the window start",
            Self::StreamedDay => "a streamed single day is never cut by time",
            Self::InsideDeliveryHandler => "issued inside the client's streaming delivery handler",
        }
    }
}

// ─── Pure planning math ──────────────────────────────────────────────────

/// Bar-grid ceiling below which a bounded-interval DATE-axis query
/// stays on the single stream. A single-contract (or stock / index)
/// query at a bounded bar interval cannot return more than one row per
/// grid slot; when that provable ceiling is this small, the single
/// stream finishes within about one server prepare interval of a
/// fan-out, so sharding cannot win. Chain cross-products and
/// tick-interval pulls have no such ceiling and band the range on the
/// window alone. (The time axis never gets this far with a bounded
/// interval: it splits a chain by expiration or right over the whole
/// window and declines everything else as [`ShardDecline::IntervalBars`].)
const SHARD_MIN_GRID_ROWS: u64 = 10_000_000;

/// Row estimate below which a listed one-day chain keeps its fallback bands
/// rather than one request per expiration. A chain this small finishes in
/// seconds on a few streams, and the extra round trips of dozens of small
/// requests would add back what the wider fan-out saves.
const EXPIRATION_SPLIT_MIN_ROWS: u64 = 1_000_000;

/// Minimum wall-clock span of one time band (five minutes). The server
/// spends a roughly fixed prepare interval per request before the first
/// byte, so a band much narrower than this pays fan-out overhead without
/// meaningful work to parallelize; a window that cannot yield at least
/// two such bands stays on the single stream.
const MIN_SHARD_BAND_MS: i64 = 5 * 60_000;

/// How far each time band runs past the next band's start. Rows arrive in
/// the order the server received them, and their timestamps step back in
/// that order now and then, by a few milliseconds and never more than
/// about 120 ms observed, so a row received after rows at or past a seam
/// can carry a timestamp before it. The rows both bands return across the
/// overlap anchor the seam, and every other row keeps its place between
/// those anchors as long as no row steps back by more than the overlap
/// (see `stitch_seam`). Five seconds sits far above any step observed,
/// costs a few seconds of rows fetched twice per seam, and stays well
/// under [`MIN_SHARD_BAND_MS`], so no overlap reaches past the next seam.
const SEAM_OVERLAP_MS: i64 = 5_000;
const _: () = assert!(SEAM_OVERLAP_MS < MIN_SHARD_BAND_MS);

/// Regular-session window (09:30–16:00 ET): the per-day bar-grid span
/// the small-pull gate assumes when the query itself carries no
/// parsable window.
const RTH_WINDOW_MS: i64 = 23_400_000;

/// Parse a wire time-of-day (`HH:MM`, `HH:MM:SS`, `HH:MM:SS.mmm`, or bare
/// ms-of-day digits) into milliseconds since midnight ET.
fn parse_ms_of_day(s: &str) -> Option<i64> {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        let ms = s.parse::<i64>().ok()?;
        return (ms < 86_400_000).then_some(ms);
    }
    let mut parts = s.split(':');
    let hours = parts.next()?.parse::<i64>().ok()?;
    let minutes = parts.next()?.parse::<i64>().ok()?;
    let (seconds, millis) = match parts.next() {
        None => (0, 0),
        Some(sec) => match sec.split_once('.') {
            None => (sec.parse::<i64>().ok()?, 0),
            Some((whole, frac)) => {
                let millis = match frac.len() {
                    1 => frac.parse::<i64>().ok()? * 100,
                    2 => frac.parse::<i64>().ok()? * 10,
                    3 => frac.parse::<i64>().ok()?,
                    _ => return None,
                };
                (whole.parse::<i64>().ok()?, millis)
            }
        },
    };
    if parts.next().is_some()
        || !(0..24).contains(&hours)
        || !(0..60).contains(&minutes)
        || !(0..60).contains(&seconds)
        || !(0..1_000).contains(&millis)
    {
        return None;
    }
    Some(((hours * 60 + minutes) * 60 + seconds) * 1_000 + millis)
}

/// Format milliseconds since midnight as the wire-canonical
/// `HH:MM:SS.mmm`.
fn format_hms(ms: i64) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        (ms % 3_600_000) / 60_000,
        (ms % 60_000) / 1_000,
        ms % 1_000
    )
}

/// Interval width in ms. `None` for `tick` (or anything unrecognised,
/// which errs toward treating the pull as unbounded tick density).
fn interval_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("tick") {
        return None;
    }
    if s.bytes().all(|b| b.is_ascii_digit()) {
        // Legacy numeric spelling: interval in milliseconds, forwarded
        // verbatim on the wire.
        return s.parse::<i64>().ok().filter(|&n| n > 0);
    }
    let (digits, unit_ms) = if let Some(p) = s.strip_suffix("ms") {
        (p, 1)
    } else if let Some(p) = s.strip_suffix('s') {
        (p, 1_000)
    } else if let Some(p) = s.strip_suffix('m') {
        (p, 60_000)
    } else {
        (s.strip_suffix('h')?, 3_600_000)
    };
    digits
        .parse::<i64>()
        .ok()
        .filter(|&n| n > 0)
        .and_then(|n| n.checked_mul(unit_ms))
}

/// Inclusive-day span of the query's `start_date ..= end_date` range, when
/// both bounds parse. `None` when the range is absent or malformed.
fn date_span_days(q: &ShardQuery) -> Option<i64> {
    let s = Ymd::from_yyyymmdd(q.start_date.as_deref()?).ok()?.to_ord();
    let e = Ymd::from_yyyymmdd(q.end_date.as_deref()?).ok()?.to_ord();
    (e >= s).then_some(e - s + 1)
}

/// Whether the query spans an a-priori-unbounded contract set (an
/// option-chain cross-product): a wildcard `*` expiration, or a
/// wildcard / absent strike. Only such pulls have an unbounded row
/// count per grid slot; a concrete expiration + strike — at most two
/// known contracts, even with `right = "both"` — and every stock /
/// index query are capped at one row per bar per contract for bounded
/// intervals, which the small-pull gates in `plan_query` exploit.
///
/// `right` deliberately does not participate: a genuine wildcard on
/// expiration or strike is what makes a chain. Were a concrete-strike
/// `right = "both"` request counted as a chain, `splittable_by_right`
/// would rewrite it into a `call` band and a `put` band — two fully
/// concrete single-contract requests, whose responses MDDS sends
/// WITHOUT the identity columns (the parser seeds `right = '\0'` for
/// every row) — and the merged result could no longer tell the call
/// rows from the put rows. The unsharded request keeps
/// `right = "both"` on the wire and receives the identity column; so
/// does every time / date band cut from it.
fn chain_cross_product(q: &ShardQuery) -> bool {
    q.expiration.is_some()
        && (q.expiration.as_deref() == Some("*") || q.strike.as_deref().is_none_or(|s| s == "*"))
}

/// Whether a chain query spans both option rights, so splitting it into a
/// `call` band and a `put` band actually halves the contract set. A chain
/// already pinned to one right (`right = "call"` / `"put"` with a strike
/// wildcard, or a multi-expiration single-right pull) has nothing to split
/// on this axis and takes the time split instead. The `out_of_the_money`
/// implied-volatility method reads each strike's volatility from the other
/// side, so the server refuses it on anything but `right = both`.
fn splittable_by_right(q: &ShardQuery) -> bool {
    chain_cross_product(q)
        && matches!(q.right.as_deref(), None | Some("both"))
        && q.implied_vol_method.as_deref() != Some("out_of_the_money")
}

/// The listing step of a one-day chain over every expiration and strike,
/// `None` for any other shape. `window_ms` is the query's window.
///
/// Only a chain the server serves on one request takes it: quotes at any
/// interval, and Greeks at an interval of a minute or more. The server
/// refuses an every-expiration OHLC chain, and an every-expiration Greeks
/// chain below a minute, and one request per expiration would answer a
/// pull the single stream cannot. Trades are not among them: a trade chain
/// is sparse enough that one request per expiration costs more round trips
/// than the time bands it replaces.
fn chain_listing(endpoint: &str, q: &ShardQuery, window_ms: i64) -> Option<ChainListing> {
    let greeks = endpoint.starts_with("option_history_greeks_")
        || endpoint.starts_with("option_history_binomial_greeks_");
    if !(greeks || endpoint == "option_history_quote")
        || q.expiration.as_deref() != Some("*")
        || q.strike.as_deref().is_some_and(|s| s != "*")
    {
        return None;
    }
    let interval = q.interval.as_deref().and_then(interval_ms);
    if greeks && interval.is_none_or(|ms| ms < 60_000) {
        return None;
    }
    let row_ms = if is_tick_pull(q) { 1_000 } else { interval? };
    let right = match q.right.as_deref() {
        None | Some("both") => None,
        Some("call") => Some('C'),
        Some("put") => Some('P'),
        Some(_) => return None,
    };
    Some(ChainListing {
        symbol: q.symbol.clone()?,
        date: q.date.clone().or_else(|| q.start_date.clone())?,
        max_dte: q.max_dte,
        right,
        split_rights: splittable_by_right(q),
        rows_per_contract: u64::try_from(window_ms / row_ms + 1).ok()?,
    })
}

/// The expiration bands for `listing` over the day's `contracts`, in
/// ascending expiration order, calls before puts. `None` keeps the plan's
/// fallback: a chain under two expirations has nothing to split, and one
/// under [`EXPIRATION_SPLIT_MIN_ROWS`] does not pay for the requests.
fn expiration_bands(
    listing: &ChainListing,
    contracts: &[OptionContract],
) -> Option<Vec<ShardBand>> {
    let in_chain = contracts
        .iter()
        .filter(|c| listing.right.is_none_or(|r| c.right == r));
    let rows = u64::try_from(in_chain.clone().count())
        .unwrap_or(u64::MAX)
        .saturating_mul(listing.rows_per_contract);
    let expirations: std::collections::BTreeSet<i32> = in_chain.map(|c| c.expiration).collect();
    if expirations.len() < 2 || rows < EXPIRATION_SPLIT_MIN_ROWS {
        return None;
    }
    let rights: &[Option<&str>] = if listing.split_rights {
        &[Some("call"), Some("put")]
    } else {
        &[None]
    };
    Some(
        expirations
            .iter()
            .flat_map(|e| {
                rights.iter().map(move |r| ShardBand::Expiration {
                    expiration: e.to_string(),
                    right: r.map(str::to_owned),
                })
            })
            .collect(),
    )
}

/// Whether the query is a tick pull (no bar interval). The server accepts a
/// tick *chain* only one day at a time, so a tick pull's bands must never span
/// more than one day (Auto assembles a multi-day tick chain from single-day
/// bands, which the single stream rejects); a bar interval carries no such
/// limit and bands freely across days.
fn is_tick_pull(q: &ShardQuery) -> bool {
    q.interval.as_deref().is_none_or(|s| {
        let s = s.trim();
        s.is_empty() || s.eq_ignore_ascii_case("tick")
    })
}

/// Pick the shard axis for a query shape, if any.
///
/// Priority mirrors the balance the axes deliver: a multi-day range cuts
/// into date bands; a single trading day with an intraday window cuts into
/// time bands (the headline case: dates cannot split one day).
fn select_axis(q: &ShardQuery) -> Option<ShardAxis> {
    let span = date_span_days(q);
    if q.date.is_none() && span.is_some_and(|d| d >= 2) {
        return Some(ShardAxis::Date);
    }
    // A single trading day, spelled either as `date` or as a degenerate
    // one-day range. A query carrying BOTH a `date` and a range is left
    // unsharded: the server's precedence between the two spellings is its
    // own, and a shard plan must never guess at it.
    let single_day = (q.date.is_some() && q.start_date.is_none() && q.end_date.is_none())
        || (q.date.is_none() && span == Some(1));
    if !single_day {
        return None;
    }
    if q.start_time.is_some() && q.end_time.is_some() {
        return Some(ShardAxis::Time);
    }
    None
}

/// Materialize `n` equal-duration time bands over the inclusive window
/// `[start_ms, end_ms]`. Caller guarantees `1 <= n <= window_ms`.
///
/// Bands are inclusive `[start, end]` wire windows at millisecond
/// resolution. Band `k` nominally ends 1 ms before band `k + 1` starts
/// and runs [`SEAM_OVERLAP_MS`] past that, so the ticks of each seam's
/// first seconds come back in both bands and anchor the stitch. The
/// server treats `start_time` / `end_time` as inclusive at millisecond
/// resolution, verified live: abutting inclusive bands reproduce the
/// single stream's row count exactly on full-day chain pulls. The first
/// band starts at the query's own `start_time` and the last ends at its
/// `end_time`; nominal band durations differ by at most 1 ms.
///
/// Only tick pulls cut the window into more than one band: interval
/// bars accumulate from the request's window start and any mid-window
/// seam would change bar values (see [`ShardDecline::IntervalBars`]),
/// so a bounded-interval chain takes whole-window bands, one per right or
/// per expiration.
fn time_bands(start_ms: i64, end_ms: i64, n: i64, right: Option<&str>) -> Vec<ShardBand> {
    let window = end_ms - start_ms + 1;
    (0..n)
        .map(|k| ShardBand::Time {
            start_time: format_hms(start_ms + window * k / n),
            end_time: format_hms(
                (start_ms + window * (k + 1) / n - 1 + SEAM_OVERLAP_MS).min(end_ms),
            ),
            right: right.map(str::to_owned),
        })
        .collect()
}

/// Materialize `n` equal-day-count date bands over the inclusive day
/// ordinals `[start_ord, end_ord]`. Caller guarantees `1 <= n <= days`.
/// Bands are contiguous inclusive `[start_date, end_date]` sub-ranges
/// covering the query's range exactly once, matching the server's
/// inclusive date semantics; band day counts differ by at most one.
/// `right` restricts every band to one side of an option chain (`Some`)
/// or leaves the query's own `right` untouched (`None`), mirroring
/// [`time_bands`].
fn date_bands(start_ord: i64, end_ord: i64, n: i64, right: Option<&str>) -> Vec<ShardBand> {
    let days = end_ord - start_ord + 1;
    (0..n)
        .map(|k| ShardBand::Date {
            start_date: Ymd::from_ord(start_ord + days * k / n).to_yyyymmdd(),
            end_date: Ymd::from_ord(start_ord + days * (k + 1) / n - 1).to_yyyymmdd(),
            right: right.map(str::to_owned),
        })
        .collect()
}

// ─── Dispatch handle (owned, task-portable) ──────────────────────────────

/// Owned, `'static` snapshot of everything one top-level MDDS dispatch
/// needs: the request semaphore, the shared session token, the channel pool,
/// the retry policy, and the `QueryInfo` template. All handles are
/// `Arc`-backed clones of the client's own — a `ShardDispatch` moved into
/// a spawned shard task dispatches exactly like the client itself.
#[derive(Clone)]
pub(crate) struct ShardDispatch {
    pub(crate) semaphore: Arc<tokio::sync::Semaphore>,
    pub(crate) session: SessionToken,
    channels: ChannelPool,
    pub(crate) retry: RetryPolicy,
    query_info_template: proto::QueryInfo,
}

impl ShardDispatch {
    pub(crate) fn new(
        semaphore: Arc<tokio::sync::Semaphore>,
        session: SessionToken,
        channels: ChannelPool,
        retry: RetryPolicy,
        query_info_template: proto::QueryInfo,
    ) -> Self {
        Self {
            semaphore,
            session,
            channels,
            retry,
            query_info_template,
        }
    }

    /// `QueryInfo` for one attempt, pinned to the attempt's session UUID.
    pub(crate) fn query_info(&self, uuid: String) -> proto::QueryInfo {
        let mut qi = self.query_info_template.clone();
        qi.auth_token = Some(proto::AuthToken { session_uuid: uuid });
        qi
    }

    /// Pick the next pooled channel (same least-loaded lease semantics as
    /// [`MarketDataClient::channel`]).
    pub(crate) fn channel(&self) -> ChannelLease<'_> {
        self.channels.next()
    }
}

// ─── Plan construction ───────────────────────────────────────────────────

/// Resolved shard width: the configured `shard_concurrency` clamped into
/// `[1, pool_size]`. The pool size is the configured
/// `max_concurrent_requests` budget, so a plan can never spread wider
/// than the pool carries.
fn shard_width(config_width: Option<u32>, pool_size: usize) -> usize {
    let pool = pool_size.max(1);
    match config_width {
        Some(n) => usize::try_from(n).unwrap_or(pool).clamp(1, pool),
        None => pool,
    }
}

/// Policy-gated plan for the automatic paths. Any reason not to shard —
/// policy `Off`, an unlisted endpoint, no usable axis, or a provably
/// small or too-narrow pull — resolves to `None`, and the caller runs
/// today's single stream. `cut_window` lets the plan cut a single day into
/// time windows, which only a caller that stitches their seams can take.
pub(crate) fn auto_plan(
    client: &MarketDataClient,
    endpoint: &'static str,
    q: &ShardQuery,
    cut_window: bool,
) -> Option<ShardPlan> {
    if client.config().market_data.bulk_fetch == BulkFetchPolicy::Off {
        return None;
    }
    let width = shard_width(
        client.config().market_data.shard_concurrency,
        client.pool_size(),
    );
    // A pull issued from inside this client's own delivery handler
    // never fans out — its single-stream permit acquire then fails
    // fast instead of waiting (`acquire_request_permit`) whenever the
    // outer pull has the pool committed.
    let planned = if client.in_delivery_handler() {
        Err(ShardDecline::InsideDeliveryHandler)
    } else {
        plan_query(endpoint, q, width, cut_window)
    };
    match planned {
        Ok(p) => {
            let axis = match p.bands.first() {
                Some(ShardBand::Time { .. }) => "time",
                Some(ShardBand::Date { .. }) => "date",
                Some(ShardBand::Expiration { .. }) => "expiration",
                None if p.listing.is_some() => "expiration",
                None => "none",
            };
            tracing::debug!(
                endpoint,
                axis,
                shards = p.bands.len(),
                "bulk fetch sharded across the request pool"
            );
            Some(p)
        }
        Err(decline) => {
            tracing::debug!(
                endpoint,
                reason = decline.as_str(),
                "bulk fetch not sharded — running on a single stream"
            );
            None
        }
    }
}

/// Finish an `auto_plan` result: a plan that carries a listing step lists the
/// day's contracts (one request) and splits the chain into one band per
/// expiration. A list that fails, or a chain too small for the split, keeps
/// the plan's own bands. `None` runs the single stream.
pub(crate) async fn resolve_plan(
    client: &MarketDataClient,
    plan: Option<ShardPlan>,
) -> Option<ShardPlan> {
    let mut plan = plan?;
    if let Some(listing) = plan.listing.take() {
        // Quotes rather than trades: every contract with a bar that day was
        // quoted, so the quote list never misses an expiration the chain
        // returns.
        let mut list = client
            .option_list_contracts("quote", &listing.date)
            .symbol(&listing.symbol);
        if let Some(max_dte) = listing.max_dte {
            list = list.max_dte(max_dte);
        }
        match list.await {
            Ok(contracts) => {
                if let Some(bands) = expiration_bands(&listing, &contracts) {
                    tracing::debug!(
                        contracts = contracts.len(),
                        shards = bands.len(),
                        "chain split by expiration"
                    );
                    plan.bands = bands;
                }
            }
            Err(error) => tracing::debug!(
                %error,
                "contract list failed; the chain is not split by expiration"
            ),
        }
    }
    (!plan.bands.is_empty()).then_some(plan)
}

/// Build the shard plan for `endpoint` and `q` at fan-out width `width`,
/// from the request shape alone — pure computation, no request issued.
///
/// Sharding splits a large history pull into equal wall-clock bands
/// (equal duration along the time axis, equal day count along the date
/// axis) run concurrently; it never issues a sizing query. Balance is
/// equal span, not equal rows: a deliberate trade that costs zero extra
/// round-trips and zero per-endpoint tuning, and the concurrency win
/// dominates the residual row imbalance between bands. A one-day bar
/// chain over every expiration returns a listing step with its fallback
/// bands, which [`resolve_plan`] completes. Without `cut_window` a single
/// day is never cut into time windows: a both-rights chain still splits
/// into one call band and one put band over the whole window.
///
/// Used by [`auto_plan`]. Declines (the query should stay on a single
/// stream) carry the gate that fired ([`ShardDecline`], logged by
/// `auto_plan`):
/// an endpoint outside the shardable set, a shape with no cut axis,
/// `width < 2`, a window too narrow for two bands of
/// [`MIN_SHARD_BAND_MS`], a single-day tick pull without `cut_window`
/// that is neither a both-rights nor an every-expiration chain
/// ([`ShardDecline::StreamedDay`]), a bounded-interval pull on the time
/// axis that is neither (bar values anchor to the window start,
/// [`ShardDecline::IntervalBars`]), or a bounded-interval single-contract
/// date-axis pull whose bar grid provably stays under
/// [`SHARD_MIN_GRID_ROWS`].
fn plan_query(
    endpoint: &str,
    q: &ShardQuery,
    width: usize,
    cut_window: bool,
) -> Result<ShardPlan, ShardDecline> {
    if !is_shardable_history_endpoint(endpoint) {
        return Err(ShardDecline::UnlistedEndpoint);
    }
    // A concrete-contract option at_time is sparse — the contract lives
    // only near expiry, ~1 row/day — so a fan-out never pays; only a `*`
    // chain at_time is dense enough to band. Endpoint-matched so concrete
    // option HISTORY date-sharding stays intact, and stock / index at_time
    // (no expiration) proceed via the grid gate through `chain_cross_product`.
    if matches!(endpoint, "option_at_time_trade" | "option_at_time_quote")
        && !chain_cross_product(q)
    {
        return Err(ShardDecline::SmallGrid);
    }
    let axis = select_axis(q).ok_or(ShardDecline::NoAxis)?;
    if width < 2 {
        return Err(ShardDecline::WidthUnderTwo);
    }
    let width = i64::try_from(width).unwrap_or(i64::MAX);
    // `select_axis` guarantees the axis fields are present; from here a
    // missing or unparsable field is a malformed window, not a missing
    // axis.
    let window = ShardDecline::MalformedWindow;
    match axis {
        ShardAxis::Time => {
            let start_ms = parse_ms_of_day(q.start_time.as_deref().ok_or(window)?).ok_or(window)?;
            let end_ms = parse_ms_of_day(q.end_time.as_deref().ok_or(window)?).ok_or(window)?;
            if end_ms <= start_ms {
                return Err(window);
            }
            // Interval bars accumulate from the request's own window
            // start (cumulative vwap on OHLC bars, last-tick carry on
            // quote / greeks bars), so any mid-window band seam
            // re-anchors that accumulation and changes bar VALUES even
            // when the row count matches: a time-banded pull cannot
            // reproduce the single stream, chains included. Only tick
            // pulls time-shard; anything else (a bounded interval or
            // an unrecognized spelling (the single stream is always
            // correct, and a fan-out is only ever a performance
            // transform)) stays on the single stream. A both-rights
            // chain still splits into a call band and a put band over
            // the whole window: no seam, and each contract's bars are
            // its own.
            //
            // An every-expiration chain goes further: one request per
            // expiration (and right) over the whole window, also seamless.
            // Which expirations exist that day is not in the request, so the
            // plan carries a listing step that reads them first. Its quote
            // ticks split the same way, and the bands below become the
            // fallback.
            let listing = chain_listing(endpoint, q, end_ms - start_ms);
            if !is_tick_pull(q) {
                let mut bands = Vec::new();
                if splittable_by_right(q) {
                    bands = time_bands(start_ms, end_ms, 1, Some("call"));
                    bands.extend(time_bands(start_ms, end_ms, 1, Some("put")));
                }
                if bands.is_empty() && listing.is_none() {
                    return Err(ShardDecline::IntervalBars);
                }
                return Ok(ShardPlan { bands, listing });
            }
            // A chain cross-product's cost is contract assembly, not
            // transfer: splitting the requested window by time makes every
            // band re-enumerate the whole chain. Split it by `right`
            // instead, each band assembling half the contracts (calls or
            // puts), then spend the remaining lanes on time bands
            // per half. Bands are emitted all-calls-then-all-puts, each half
            // in time order, so the ordered merge (which groups by contract,
            // keeps band order within a contract and stitches each seam)
            // restores each contract's single-stream rows.
            if splittable_by_right(q) {
                let time_n = if cut_window {
                    ((end_ms - start_ms + 1) / MIN_SHARD_BAND_MS)
                        .min(width / 2)
                        .max(1)
                } else {
                    1
                };
                let mut bands = time_bands(start_ms, end_ms, time_n, Some("call"));
                bands.extend(time_bands(start_ms, end_ms, time_n, Some("put")));
                return Ok(ShardPlan { bands, listing });
            }
            // Equal-duration bands, capped so each spans at least
            // `MIN_SHARD_BAND_MS`; a window too narrow for two such
            // bands stays on the single stream.
            let n = ((end_ms - start_ms + 1) / MIN_SHARD_BAND_MS).min(width);
            if n < 2 || !cut_window {
                return match listing {
                    Some(_) => Ok(ShardPlan {
                        bands: Vec::new(),
                        listing,
                    }),
                    None if !cut_window => Err(ShardDecline::StreamedDay),
                    None => Err(ShardDecline::NarrowWindow),
                };
            }
            Ok(ShardPlan {
                bands: time_bands(start_ms, end_ms, n, None),
                listing,
            })
        }
        ShardAxis::Date => {
            let start_ord = Ymd::from_yyyymmdd(q.start_date.as_deref().ok_or(window)?)
                .map_err(|_| window)?
                .to_ord();
            let end_ord = Ymd::from_yyyymmdd(q.end_date.as_deref().ok_or(window)?)
                .map_err(|_| window)?
                .to_ord();
            // Small-pull gate, with per-day rows capped by the query's own
            // intraday window (the regular session when it carries none).
            if !chain_cross_product(q)
                && let Some(ivl) = q.interval.as_deref().and_then(interval_ms)
            {
                let window_ms = match (
                    q.start_time.as_deref().and_then(parse_ms_of_day),
                    q.end_time.as_deref().and_then(parse_ms_of_day),
                ) {
                    (Some(s), Some(e)) if e > s => e - s,
                    _ => RTH_WINDOW_MS,
                };
                let days = u64::try_from(end_ord - start_ord + 1).unwrap_or(u64::MAX);
                let per_day = u64::try_from(window_ms / ivl.max(1) + 1).unwrap_or(0);
                if days.saturating_mul(per_day) < SHARD_MIN_GRID_ROWS {
                    return Err(ShardDecline::SmallGrid);
                }
            }
            let days = end_ord - start_ord + 1;
            // A both-rights chain over a short range under-fills the pool
            // with date bands alone (at most one band per day). Split each
            // right into its own date bands, mirroring the time axis, so
            // calls and puts run as separate contract sets and take the idle
            // lanes. The split keeps `strike = *`, so the identity columns
            // survive and the ordered merge groups per contract exactly as
            // the time-axis right split does. Only worth it while the range
            // is shorter than the pool; at or beyond it, date bands already
            // fill every lane and extra bands would only queue.
            //
            // A tick chain is the exception: the server accepts tick only one
            // day at a time, so its bands must stay single-day. The right
            // split halves the band count (`date_n = days.min(width / 2)`),
            // which spans multiple days once `2 * days > width` — bands the
            // server would reject. So right-split a tick chain only while the
            // whole range still fits in single-day bands; past that, fall
            // through to the day-per-band plan a tick chain has always used.
            if splittable_by_right(q) && days < width && (!is_tick_pull(q) || 2 * days <= width) {
                let date_n = days.min(width / 2).max(1);
                let mut bands = date_bands(start_ord, end_ord, date_n, Some("call"));
                bands.extend(date_bands(start_ord, end_ord, date_n, Some("put")));
                return Ok(ShardPlan {
                    bands,
                    listing: None,
                });
            }
            // A tick CHAIN history pull is the single-day case: the server
            // assembles the whole chain per day and accepts a tick chain only
            // one day at a time, so it takes one band per day whatever the pool
            // width (the surplus over `width` simply queues). A stock or
            // single-contract tick pull, an interval-bar pull, and an as-of
            // (`at_time`) chain all band multi-day and cap at the pool width.
            // `at_time` carries no interval (so `is_tick_pull` is true) but is
            // not tick data, hence the explicit endpoint guard. `select_axis`
            // only picks the date axis for `span >= 2`, so with `width >= 2`
            // (checked above) two bands always fit.
            let single_day_tick_chain =
                is_tick_pull(q) && chain_cross_product(q) && !endpoint.contains("at_time");
            let n = if single_day_tick_chain {
                days
            } else {
                days.min(width)
            };
            Ok(ShardPlan {
                bands: date_bands(start_ord, end_ord, n, None),
                listing: None,
            })
        }
    }
}

// ─── Concurrent driver ───────────────────────────────────────────────────

/// `tracing` span for one shard band's work. The endpoint runtime
/// instruments each band future with it, so every event inside the band
/// — the retry-sleep warnings from `sleep_for_retry`, the per-band
/// completion line, chunk-level debug — carries the band's window and
/// concurrent bands stay distinguishable in the log stream.
pub(crate) fn band_span(band: &ShardBand) -> tracing::Span {
    match band {
        ShardBand::Date {
            start_date,
            end_date,
            right,
        } => tracing::debug_span!(
            "shard_band",
            band_start = %start_date,
            band_end = %end_date,
            band_right = ?right,
        ),
        ShardBand::Time {
            start_time,
            end_time,
            right,
        } => tracing::debug_span!(
            "shard_band",
            band_start = %start_time,
            band_end = %end_time,
            band_right = ?right,
        ),
        ShardBand::Expiration { expiration, right } => tracing::debug_span!(
            "shard_band",
            band_expiration = %expiration,
            band_right = ?right,
        ),
    }
}

/// A spawned shard request whose task is aborted when the handle drops.
///
/// The buffered call's deadline works by dropping the in-flight future
/// (`run_with_optional_deadline`); spawned tasks would outlive that drop,
/// so the abort-on-drop guard extends the exact same cancellation contract
/// to every shard: dropping the driver aborts the tasks, each task's
/// semaphore permit releases, and its `ServerStreaming` drops
/// (RST_STREAM).
pub(crate) struct ShardTask<R>(tokio::task::JoinHandle<R>);

impl<R> Drop for ShardTask<R> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Spawn one shard as an independent top-level request. The future must
/// acquire its own request-semaphore permit; the caller (the joining
/// driver) holds none, which is what makes the fan-out deadlock-free
/// against the pool-sized semaphore.
pub(crate) fn spawn_shard<R, F>(fut: F) -> ShardTask<R>
where
    R: Send + 'static,
    F: std::future::Future<Output = R> + Send + 'static,
{
    ShardTask(tokio::spawn(fut))
}

/// One buffered band task's resolution: whether the band parsed any
/// rows across its attempts (the buffered twin of the streaming
/// `delivered` flag), and its outcome. The flag rides beside the
/// `Result` because it matters exactly when the outcome is an error —
/// the attempt-local row buffer is already discarded then.
pub(crate) type BandOutcome<T> = (bool, Result<TypedBand<T>, Error>);

/// Await every shard in band order and return their typed bands in that
/// order, one per shard.
///
/// A band the server holds no rows for comes back as gRPC `NotFound`
/// ("no data"), the same status a single stream returns for an empty
/// query, so a `NotFound` shard folds to an empty band instead
/// of failing the pull: the bands partition the query, and the union can
/// have data even when one band is empty. Only when EVERY shard reports
/// `NotFound` is the first such error propagated, matching what a single
/// stream returns for a genuinely empty query. Only a band that produced
/// NO rows folds: were a band ever to stream rows and then terminate
/// `NotFound`, folding would silently drop the rows it proved exist, so
/// it fails the pull like any other failed band — the same refusal the
/// streaming join applies to a delivered band.
///
/// A band that fails mid-collection recovers transparently BEFORE it
/// reaches this join: each band runs inside its own
/// `run_unary_retry_loop`, whose attempt closure owns the whole band
/// fetch (open + `collect_stream_typed`), so a transient error after
/// partial collection discards the attempt-local buffer and re-fetches
/// the band from scratch, up to `RetryPolicy::max_attempts`. Nothing is
/// surfaced to the caller until the merge, which is what makes the
/// replay dedup-free. Only a band that still fails after its budget (or
/// fails terminally, or panics) fails the whole logical query — the
/// same contract as a single-stream error, since a buffered result
/// missing a band cannot be represented — and dropping the remaining
/// [`ShardTask`] guards aborts their in-flight requests.
pub(crate) async fn join_shards<T>(
    tasks: Vec<ShardTask<BandOutcome<T>>>,
) -> Result<Vec<TypedBand<T>>, Error> {
    let mut bands = Vec::with_capacity(tasks.len());
    let mut first_not_found: Option<Error> = None;
    for mut task in tasks {
        match (&mut task.0).await {
            Ok((_, Ok(band))) => bands.push(band),
            Ok((
                produced,
                Err(
                    err @ Error::Grpc {
                        kind: GrpcStatusKind::NotFound,
                        ..
                    },
                ),
            )) => {
                if produced {
                    // The band parsed rows and the server then said "no
                    // data" — folding would silently drop rows the band
                    // proved exist. Fail the pull instead, like the
                    // streaming join does for a delivered band.
                    tracing::warn!(
                        error = %err,
                        "shard band produced rows then reported NotFound; failing the band instead of folding it to empty"
                    );
                    return Err(err);
                }
                tracing::debug!("empty shard band (NotFound) folded to zero rows");
                first_not_found.get_or_insert(err);
                bands.push(TypedBand {
                    headers: Vec::new(),
                    rows: Vec::new(),
                    root: RootColumn::Unobserved,
                });
            }
            Ok((_, Err(err))) => return Err(err),
            Err(join_err) => {
                return Err(Error::config_internal(format!(
                    "shard task terminated abnormally: {join_err}"
                )));
            }
        }
    }
    match first_not_found {
        // Every band was empty — NotFound-folded, or opened with zero rows —
        // so the whole query is empty and the caller gets the single-stream
        // NotFound status for it, not a spurious empty frame.
        Some(err) if bands.iter().all(|band| band.rows.is_empty()) => Err(err),
        _ => Ok(bands),
    }
}

// ─── Concurrent streaming driver ─────────────────────────────────────────

/// One in-line per-band streaming shard, driven by
/// [`join_streaming_shards`]. Resolves to `(delivered, outcome)`:
/// whether the band handed any non-empty chunk to the shared handler
/// (reported on failure too — the driver needs it to tell a partial
/// fetch from a wholesale one), and the band's terminal outcome.
///
/// Streaming shards are plain futures rather than spawned [`ShardTask`]s
/// because they call the user's chunk handler directly: the `.stream*`
/// handlers are `FnMut + Send` with no `'static` bound (they may borrow
/// the caller's stack), so they cannot move into `tokio::spawn`. Driving
/// the futures in-line preserves the exact cancellation contract anyway —
/// dropping the join future drops every band future, which drops each
/// band's `ServerStreaming` (RST_STREAM) and releases its semaphore
/// permit.
pub(crate) type ShardStreamFuture<'a> =
    std::pin::Pin<Box<dyn std::future::Future<Output = (bool, Result<(), Error>)> + Send + 'a>>;

/// Drive per-band streaming shards concurrently, each to its own
/// terminal state. `shards[i]` must be the future for `bands[i]`.
///
/// All bands are polled on the caller's task, so chunks reach the shared
/// handler in arrival order across bands; the caller
/// (`MarketDataClient::stream_ticks`) holds no request permit while this
/// runs. Each band future acquires its own, which is what keeps the fan-out
/// deadlock-free at any pool size (worst case the bands serialize).
/// Every completion event re-polls the remaining set; the set is bounded
/// by the band count (in-flight requests stay capped by the pool), so the
/// sweep is noise next to a chunk decode.
///
/// Mirrors [`join_shards`]: a band the server holds no rows for errors
/// gRPC `NotFound`, which folds to an empty contribution; only when
/// every band is empty — NotFound-folded or completed without
/// delivering a chunk — is the first `NotFound` propagated, matching
/// what a single stream returns for a genuinely empty query. Only a
/// band that delivered nothing folds: MDDS issues `NotFound` as a
/// pre-stream verdict, and were a band ever to deliver chunks and then
/// terminate `NotFound`, it would surface as a failed band rather than
/// silently folding its delivered rows away.
///
/// # Band failure bounds the blast radius
///
/// A band that fails terminally (its per-band retry budget spent, or a
/// non-retryable error) does NOT cancel its siblings: the remaining
/// bands DRAIN TO COMPLETION, delivering their chunks as normal, and
/// the failure is reported once every band has reached its own terminal
/// state. Draining is deliberate — cancelling siblings would truncate
/// them at arbitrary chunk boundaries, leaving ragged half-delivered
/// windows no caller could reason about, while draining leaves exactly
/// the failed bands' windows as the known gaps. A sibling drains only
/// while its server keeps sending (the silence limit), a call deadline
/// bounds the whole fan-out (`run_with_optional_deadline`), and dropping
/// the join future — the deadline path — still cancels every band at
/// once.
///
/// # Errors
///
/// - Some band failed and any band delivered rows:
///   [`Error::PartialShardFetch`] naming the failed bands' windows (in
///   band order), so the caller can re-pull exactly those slices. Each
///   band's underlying error is logged at `warn` inside its band span.
/// - Some band failed and NO chunk was delivered by any band: the first
///   failed band's error unchanged — the pull failed wholesale, exactly
///   as a single stream would surface it.
/// - No band failed and every band was empty: the first `NotFound`.
pub(crate) async fn join_streaming_shards(
    bands: &[ShardBand],
    shards: Vec<ShardStreamFuture<'_>>,
) -> Result<(), Error> {
    debug_assert_eq!(bands.len(), shards.len());
    let mut shards: Vec<(usize, ShardStreamFuture<'_>)> = shards.into_iter().enumerate().collect();
    let mut first_not_found: Option<Error> = None;
    let mut any_rows = false;
    let mut failed: Vec<usize> = Vec::new();
    let mut first_failure: Option<Error> = None;
    std::future::poll_fn(|cx| {
        let mut i = 0;
        while i < shards.len() {
            let (band_index, fut) = &mut shards[i];
            match fut.as_mut().poll(cx) {
                std::task::Poll::Ready((delivered, outcome)) => {
                    any_rows |= delivered;
                    if let Err(err) = outcome {
                        let not_found = matches!(
                            err,
                            Error::Grpc {
                                kind: GrpcStatusKind::NotFound,
                                ..
                            }
                        );
                        if not_found && !delivered {
                            tracing::debug!("empty shard band (NotFound) folded to zero chunks");
                            first_not_found.get_or_insert(err);
                        } else {
                            tracing::warn!(
                                band = ?bands[*band_index],
                                error = %err,
                                "shard band failed terminally; sibling bands drain to completion"
                            );
                            failed.push(*band_index);
                            first_failure.get_or_insert(err);
                        }
                    }
                    drop(shards.swap_remove(i));
                }
                std::task::Poll::Pending => i += 1,
            }
        }
        if shards.is_empty() {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;
    if let Some(err) = first_failure {
        // Wholesale failure — the handler saw nothing — surfaces the
        // underlying error unchanged, like a single stream; a genuinely
        // partial fetch names the lost windows instead.
        if !any_rows {
            return Err(err);
        }
        failed.sort_unstable();
        return Err(Error::PartialShardFetch {
            failed: failed.into_iter().map(|i| bands[i].clone()).collect(),
        });
    }
    match first_not_found {
        // Every band was empty — NotFound-folded, or completed without a
        // delivered chunk — so the whole query is empty and the caller
        // gets the single-stream NotFound status for it.
        Some(err) if !any_rows => Err(err),
        _ => Ok(()),
    }
}

// ─── Ordered merge ───────────────────────────────────────────────────────

/// One shard band's collected buffered response: rows parsed to the
/// endpoint's typed ticks chunk-by-chunk as they arrived (see
/// `collect_stream_typed` in `mdds/stream.rs`), plus the response schema
/// and the band's `root` (symbol) column summary — everything
/// [`merge_typed_in_order`] needs to reassemble the exact frame the
/// single-stream buffered path emits, without the band ever
/// materializing its proto table.
#[derive(Debug)]
pub(crate) struct TypedBand<T> {
    /// The band's response schema: its first non-empty chunk headers.
    /// Empty when the stream carried none — which, for a band with rows,
    /// fails the parse (every tick schema declares required headers)
    /// before this struct is built.
    pub(crate) headers: Vec<String>,
    /// Typed rows in the band's server order.
    pub(crate) rows: Vec<T>,
    /// The band's `root` (symbol) column cells, folded chunk by chunk.
    pub(crate) root: RootColumn,
}

/// One band's `root` (symbol) column summary, folded chunk by chunk while
/// each chunk is decode-hot.
///
/// The single-stream buffered path classifies the merged table's root
/// column in one pass (`decode::extract::response_symbol`): absent,
/// constant across every row, or per-row varying. The shard path folds
/// the same classification incrementally: the constant column the
/// single-underlying history endpoints broadcast stays one `Uniform`
/// value per band, and per-row values only materialize on the first
/// observed divergence — the uniform prefix expands then — so the final
/// classification and its per-row values match the one-pass result
/// exactly.
#[derive(Debug, Default, PartialEq)]
pub(crate) enum RootColumn {
    /// No cells observed: the band has no rows, or its schema carries no
    /// root column.
    #[default]
    Unobserved,
    /// Every observed row's cell decodes to this value (`None` = a
    /// non-`Text` / null cell, matching `response_symbol`).
    Uniform(Option<Box<str>>),
    /// Per-row cell values, aligned with the band's rows.
    PerRow(Vec<Option<Box<str>>>),
}

impl RootColumn {
    /// Fold one non-empty chunk's root cells. `rows_before` is the number
    /// of band rows accumulated before this chunk — the length the
    /// uniform prefix expands to if this chunk breaks constancy.
    pub(crate) fn observe_chunk<'a, I>(&mut self, rows_before: usize, cells: I)
    where
        I: Iterator<Item = Option<&'a str>> + Clone,
    {
        let Some(first) = cells.clone().next() else {
            return;
        };
        let uniform = cells.clone().all(|cell| cell == first);
        match self {
            Self::Unobserved if uniform && rows_before == 0 => {
                *self = Self::Uniform(first.map(Into::into));
            }
            Self::Uniform(value) if uniform && value.as_deref() == first => {}
            _ => {
                let mut per_row = match std::mem::take(self) {
                    Self::PerRow(cells) => cells,
                    Self::Uniform(value) => vec![value; rows_before],
                    Self::Unobserved => vec![None; rows_before],
                };
                per_row.extend(cells.map(|cell| cell.map(Into::into)));
                *self = Self::PerRow(per_row);
            }
        }
    }

    /// The row's cell value under the final classification (`None` = a
    /// non-`Text` / null cell).
    fn cell(&self, index: usize) -> Option<&str> {
        match self {
            Self::Unobserved => None,
            Self::Uniform(value) => value.as_deref(),
            Self::PerRow(cells) => cells.get(index).and_then(|cell| cell.as_deref()),
        }
    }
}

/// A typed tick's contract-identity merge key, pre-ranked so the derived
/// `Ord` compares exactly like the buffered merge ranks wire key cells:
/// by `expiration`, then `strike`, then `right`, ascending with
/// `call < put`, and the parser's absent-cell seeds ranked LAST within
/// their column — the rank wire-null key cells sort to. The seeds are
/// unambiguous on a successful parse: `0` is not a valid `YYYYMMDD`
/// expiration, `'\0'` is not a decodable right, and a `0.0` strike is
/// not a listable contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ChainKey {
    /// `1` for the absent-cell seed (`expiration == 0`), ranking it last
    /// within the column.
    expiration_seeded: u8,
    expiration: i32,
    /// `1` for the absent-cell seed (`strike == 0.0`), ranking it last
    /// within the column.
    strike_seeded: u8,
    /// The strike under an order-preserving unsigned image of
    /// `f64::total_cmp`, keeping the derived `Ord` total.
    strike_bits: u64,
    /// `0` call, `1` put, `2` the absent-cell seed (`'\0'`) — the wire
    /// ranking `call < put < null`.
    right_rank: u8,
}

impl ChainKey {
    pub(crate) fn new(expiration: i32, strike: f64, right: char) -> Self {
        let bits = strike.to_bits();
        // Sign-magnitude → monotone unsigned: negatives invert (descending
        // magnitude becomes ascending), positives set the bit above every
        // negative. Identical ordering to `f64::total_cmp`.
        let strike_bits = if bits >> 63 == 0 {
            bits | (1 << 63)
        } else {
            !bits
        };
        Self {
            expiration_seeded: u8::from(expiration == 0),
            expiration,
            strike_seeded: u8::from(strike == 0.0),
            strike_bits,
            right_rank: match right {
                'C' => 0,
                'P' => 1,
                _ => 2,
            },
        }
    }
}

/// The contract-identity key a typed tick sorts chain responses by.
///
/// Implemented for every tick type by the tick table's expansion, next to
/// its decoder: `Some` for the chain-capable types (`#[contract_id]`, the
/// injected `expiration` / `strike` / `right` trio), `None` for every other
/// type, whose sharded pulls concatenate in band order.
pub(crate) trait ChainSortKey {
    /// This row's ranked merge key, `None` when the tick type carries no
    /// contract identity.
    fn chain_sort_key(&self) -> Option<ChainKey>;
}

/// The time of day a time band selects a typed tick by, in milliseconds.
///
/// Implemented for every tick type by the tick table's expansion, next to
/// [`ChainSortKey`]: the `ms_of_day` of a type whose primary timestamp is
/// `date` plus `ms_of_day`, `None` for any other type, whose time bands
/// therefore never stitch.
pub(crate) trait WindowTime {
    /// This row's `ms_of_day`, `None` when the tick type carries none.
    fn window_ms(&self) -> Option<i64>;
}

/// One maximal run of equal-key rows within one band. The merge sorts
/// these descriptors — a few per contract per band — never the rows.
struct ChainRun {
    band: usize,
    start: usize,
    len: usize,
    key: Option<ChainKey>,
}

/// Merge per-shard typed bands (in band order) into the output row order,
/// producing the exact `Ticks` frame the single-stream buffered path
/// emits: same rows, same order, same column presence and symbol.
///
/// # NOTE: output order
///
/// * Concrete (single-contract / stock / index) responses: the server
///   sends one day after another, each day's rows in the order it
///   received them (millisecond timestamps can step back in that order,
///   and a quote carries no sequence number, so that order is not
///   recoverable from the rows). Date bands are whole days in ascending
///   date order, and time bands of one day ascend in time with each seam
///   stitched at the rows both bands returned (see [`stitch_seam`]), so
///   the bands in band order ARE the single-stream rows in its order,
///   byte-exact. These rows carry no distinguishing contract key (the
///   tick type has none, `chain_sort_key() == None`, or the injected trio
///   is constant or seeded), so every band folds to runs of one key, the
///   stable descriptor sort is an identity, and the gather is that
///   stitched concatenation.
/// * Bulk chain responses: the server groups rows per contract, rights
///   `C` before `P` within a contract, each `(contract, right)` in its
///   server order, but enumerates the contract groups in an internal
///   order (observed live on a full SPXW chain: strikes 4200, 8400, 7590,
///   7185, ...) that no client-visible key reproduces, so the exact
///   single-stream row order is not recoverable from shard responses. The
///   merge instead produces a DETERMINISTIC canonical order: ascending
///   `(expiration, strike, right)` with `call < put` ([`ChainKey`]), with
///   stability carrying each contract's server order: one contract's rows
///   from band k precede band k+1 (bands ascend in date or time) and stay
///   server-ordered within a band, and each seam between time bands is
///   stitched per contract, so the within-contract order is preserved
///   without ever sorting on a timestamp. The result is row-exact with
///   the single stream (live-verified: `Auto` and `Off` both return
///   1,593,184 rows on a full SPXW quote chain) but canonically reordered;
///   `bulk_fetch = Off` yields the server's own enumeration.
///
/// # Row-order parity with the wire-cell comparator
///
/// This merge replaced a shape that concatenated the raw proto bands,
/// stable-sorted every row with a wire-cell comparator, and parsed the
/// merged table once. Sorting run descriptors of already-typed rows is
/// order-identical because, within one successful parse, each key
/// column's cells decode order-preservingly onto the typed key:
/// `expiration` ISO text and `YYYYMMDD` numbers order the same,
/// same-scale `Price` mantissas (i32, exact in `f64`) order as their
/// `f64`, `right` maps onto `'C'` < `'P'`, and wire-NULL key cells —
/// ranked after real values by the wire comparator — decode to the
/// parser seeds, which [`ChainKey`] also ranks last. A successful parse
/// admits no other cell shape. The divergences a hostile server could
/// manufacture — a key column mixing `Number` and `Text` encodings,
/// within one response or across shard responses (the wire comparator
/// ranked encoding before value), or `Number` strikes beyond `f64`'s
/// 2^53 integer range — do not occur on the wire: MDDS encodes each
/// field with one wire variant fixed by the endpoint schema, so every
/// row of every shard response of one query carries the same variant,
/// and strikes are dollar-scale. (The cross-band header check pins only
/// column names; variant constancy is that per-endpoint encoding, the
/// same property the single-stream path already relies on.) Were a field
/// to mix variants across shards regardless, the typed key would order
/// it by decoded value — chronological for `expiration`, numeric for
/// `strike` — a more meaningful order than the wire comparator's
/// encoding-first grouping, so the fallback is benign, not a regression.
///
/// Peak memory is the typed bands plus the gathered output — the merged
/// proto table (roughly an order of magnitude larger per row) is never
/// materialized, and the sort touches descriptors instead of shuffling
/// ~row-count proto cells.
///
/// `plan` is the bands' plan, `bands[i]` the response to `plan[i]`.
/// Returns `None` when a seam between time bands cannot be stitched; the
/// caller then sends the query as one request.
///
/// # Errors
///
/// Returns a decode error when band headers disagree — the same schema
/// contract `collect_stream` enforces across chunks of one stream.
pub(crate) fn merge_typed_in_order<T>(
    bands: Vec<TypedBand<T>>,
    plan: &[ShardBand],
) -> Result<Option<Ticks<T>>, Error>
where
    T: ChainSortKey + WindowTime + PartialEq + WireColumns + Clone,
{
    // Cross-band schema agreement — the same contract `collect_stream`
    // enforces across chunks of one stream, here across bands of one
    // logical query.
    let mut headers: &[String] = &[];
    for (band_index, band) in bands.iter().enumerate() {
        if headers.is_empty() {
            headers = &band.headers;
        } else if !band.headers.is_empty() && band.headers != headers {
            return Err(decode::DecodeError::ChunkHeaderDrift {
                chunk_index: band_index,
                first: headers.join(","),
                chunk: band.headers.join(","),
            }
            .into());
        }
    }

    // One linear pass per band: maximal runs of rows with equal contract
    // key. A non-chain tick type (`chain_sort_key() == None`, uniform per
    // type) folds each band into one run, so the sort below degenerates
    // to band-order concatenation.
    let total_rows: usize = bands.iter().map(|band| band.rows.len()).sum();
    let mut runs: Vec<ChainRun> = Vec::new();
    for (band_index, band) in bands.iter().enumerate() {
        let Some(first) = band.rows.first() else {
            continue;
        };
        let mut key = first.chain_sort_key();
        if key.is_none() {
            runs.push(ChainRun {
                band: band_index,
                start: 0,
                len: band.rows.len(),
                key: None,
            });
            continue;
        }
        let mut start = 0;
        for (index, row) in band.rows.iter().enumerate().skip(1) {
            let row_key = row.chain_sort_key();
            if row_key != key {
                runs.push(ChainRun {
                    band: band_index,
                    start,
                    len: index - start,
                    key,
                });
                start = index;
                key = row_key;
            }
        }
        runs.push(ChainRun {
            band: band_index,
            start,
            len: band.rows.len() - start,
            key,
        });
    }

    // Stable sort of the descriptors on the ranked key; equal keys keep
    // band order, then server order within a band — the stability carrier
    // for within-contract time order. Keys are uniform per tick type
    // (`Some` for chain-capable, `None` otherwise), so the `None` arm
    // never mixes with `Some`.
    runs.sort_by(|a, b| match (&a.key, &b.key) {
        (Some(x), Some(y)) => x.cmp(y),
        _ => std::cmp::Ordering::Equal,
    });
    let runs = match stitch_runs(&bands, runs, plan) {
        Ok(runs) => runs,
        Err(reason) => {
            tracing::warn!(
                reason,
                "a time band seam cannot be stitched; sending the query again as one request"
            );
            return Ok(None);
        }
    };

    // Gather: one allocation, then run-sized copies in descriptor order.
    let mut rows: Vec<T> = Vec::with_capacity(total_rows);
    for run in &runs {
        rows.extend_from_slice(&bands[run.band].rows[run.start..run.start + run.len]);
    }

    // Column presence + response symbol, exactly as the single-stream
    // path derives them from the merged table. A tick that owns a
    // `symbol` column emits it from its own field; otherwise classify
    // the response root column (constant broadcast / per-row / absent),
    // matching `response_symbol`.
    let header_refs: Vec<&str> = headers.iter().map(String::as_str).collect();
    let mut columns = T::present_columns(&header_refs);
    if !columns.contains("symbol") && find_header(&header_refs, "root").is_some() {
        columns = match fold_root_columns(&bands) {
            RootFold::Empty => columns.with_symbol(""),
            RootFold::Constant(symbol) => columns.with_symbol(symbol),
            RootFold::Absent => columns,
            RootFold::Varying => {
                // One value per row, permuted by the same descriptors as
                // the rows so each row keeps its own cell.
                let mut symbols: Vec<Box<str>> = Vec::with_capacity(total_rows);
                for run in &runs {
                    let root = &bands[run.band].root;
                    symbols.extend(
                        (run.start..run.start + run.len)
                            .map(|index| Box::<str>::from(root.cell(index).unwrap_or(""))),
                    );
                }
                columns.with_symbols(symbols)
            }
        };
    }
    Ok(Some(Ticks::new(rows, columns)))
}

/// Trim each contract's runs to the rows that survive the seams between
/// adjacent time bands of one right, which overlap: every other pair of
/// bands is disjoint and passes through untouched. `runs` are sorted by
/// contract key, each contract's runs in band order. `Err` names why a
/// seam cannot be trusted.
fn stitch_runs<T: WindowTime + PartialEq>(
    bands: &[TypedBand<T>],
    runs: Vec<ChainRun>,
    plan: &[ShardBand],
) -> Result<Vec<ChainRun>, &'static str> {
    // (earlier band, the later band's start, the earlier band's end)
    let mut seams = Vec::new();
    for (index, pair) in plan.windows(2).enumerate() {
        if let [
            ShardBand::Time {
                end_time, right, ..
            },
            ShardBand::Time {
                start_time,
                right: next_right,
                ..
            },
        ] = pair
            && right == next_right
        {
            let parse = |s: &str| parse_ms_of_day(s).ok_or("a band window does not parse");
            seams.push((index, parse(start_time)?, parse(end_time)?));
        }
    }
    if seams.is_empty() {
        return Ok(runs);
    }
    let mut stitched = Vec::with_capacity(runs.len());
    // The surviving `head..tail` of each band's rows of one contract.
    let mut head = vec![0; bands.len()];
    let mut tail = vec![usize::MAX; bands.len()];
    for contract in runs.chunk_by(|a, b| a.key == b.key) {
        head.fill(0);
        tail.fill(usize::MAX);
        let rows = |band: usize| {
            contract
                .iter()
                .filter(move |run| run.band == band)
                .flat_map(move |run| &bands[band].rows[run.start..run.start + run.len])
        };
        for &(earlier, seam, overlap_end) in &seams {
            (tail[earlier], head[earlier + 1]) =
                stitch_seam(rows(earlier), rows(earlier + 1), seam, overlap_end)?;
        }
        // `offset`: the run's first row among its band's rows of this contract.
        let (mut band, mut offset) = (usize::MAX, 0);
        for run in contract {
            if run.band != band {
                (band, offset) = (run.band, 0);
            }
            let from = head[band].max(offset);
            let to = tail[band].min(offset + run.len);
            if from < to {
                stitched.push(ChainRun {
                    band,
                    start: run.start + from - offset,
                    len: to - from,
                    key: run.key,
                });
            }
            offset += run.len;
        }
    }
    Ok(stitched)
}

/// Where one seam joins a contract's rows across two adjacent time bands:
/// the earlier band keeps its first `keep` rows and the later band drops
/// its first `skip`, returned as `(keep, skip)`. `Err` names why the seam
/// cannot be trusted.
///
/// `earlier` and `later` are the contract's rows in each band in the order
/// the server received them. The earlier band runs to `overlap_end` and the
/// later starts at `seam`, so each is the single stream restricted to its
/// own window: the earlier band's rows before `seam` (A) interleaved with
/// the overlap rows (C), and the later band's same C rows, in the same
/// order, interleaved with the rows after `overlap_end` (D). The C rows
/// are anchors, matched by position. Every A and D row stays in the slot
/// between anchors where its own band put it, and within one slot the A
/// rows come first, which holds whenever no row steps back by more than
/// the overlap ([`SEAM_OVERLAP_MS`]). The stitched rows are then the
/// earlier band up to its last A row, followed by the later band after its
/// first `skip` anchors, `skip` being the anchors that precede that A row.
///
/// The assumption is checkable: a D row in an earlier slot than an A row
/// stepped back by more than the overlap. That, or anchors that differ in
/// count or in value, fails the seam. A row outside its own band's window,
/// were the server to select a band by some other time, counts as an
/// anchor on one side only, so it fails the anchor match.
fn stitch_seam<'a, T: WindowTime + PartialEq + 'a>(
    earlier: impl Iterator<Item = &'a T>,
    later: impl Iterator<Item = &'a T>,
    seam: i64,
    overlap_end: i64,
) -> Result<(usize, usize), &'static str> {
    let time = |row: &T| row.window_ms().ok_or("a row carries no time of day");
    let (mut keep, mut skip, mut earlier_anchors) = (0, 0, Vec::new());
    for (index, row) in earlier.enumerate() {
        if time(row)? < seam {
            (keep, skip) = (index + 1, earlier_anchors.len());
        } else {
            earlier_anchors.push(row);
        }
    }
    let (mut first_after, mut later_anchors) = (usize::MAX, Vec::new());
    for (index, row) in later.enumerate() {
        if time(row)? <= overlap_end {
            later_anchors.push(row);
        } else {
            first_after = first_after.min(index);
        }
    }
    if earlier_anchors != later_anchors {
        return Err("the bands' overlap rows differ");
    }
    // The later band's first `skip` rows sit in the slots before the
    // earlier band's last A row, so they must all be anchors.
    if first_after < skip {
        return Err("a row stepped back further than the overlap");
    }
    Ok((keep, skip))
}

/// Merged classification of the bands' root columns — the cross-band
/// fold of [`RootColumn`], mirroring `response_symbol`'s row-level pass
/// over the merged table.
enum RootFold {
    /// Header present, zero rows in every band: `Constant("")`.
    Empty,
    /// Every row's cell is this `Text` value (broadcast).
    Constant(Box<str>),
    /// Every row's cell is non-`Text` / null.
    Absent,
    /// Cells vary across rows, within or across bands.
    Varying,
}

fn fold_root_columns<T>(bands: &[TypedBand<T>]) -> RootFold {
    let mut uniform: Option<Option<&str>> = None;
    for band in bands {
        if band.rows.is_empty() {
            continue;
        }
        let band_value = match &band.root {
            RootColumn::PerRow(_) => return RootFold::Varying,
            RootColumn::Uniform(value) => value.as_deref(),
            // A band with rows always classified its cells (its schema is
            // the shared band schema); `None` keeps the fold total anyway.
            RootColumn::Unobserved => None,
        };
        match uniform {
            None => uniform = Some(band_value),
            Some(seen) if seen == band_value => {}
            Some(_) => return RootFold::Varying,
        }
    }
    match uniform {
        None => RootFold::Empty,
        Some(Some(symbol)) => RootFold::Constant(symbol.into()),
        Some(None) => RootFold::Absent,
    }
}

// ─── Tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── date-range split (lifted from the Python binding, tests intact) ──

    #[test]
    fn single_day_stays_single_chunk() {
        let chunks = split_date_range("20240101", "20240101").unwrap();
        assert_eq!(chunks, vec![("20240101".into(), "20240101".into())]);
    }

    #[test]
    fn span_of_exactly_365_days_is_one_chunk() {
        // 20240101 → 20241230 is 365 days inclusive. Should not split.
        let chunks = split_date_range("20240101", "20241230").unwrap();
        assert_eq!(chunks.len(), 1);
    }

    #[test]
    fn span_of_366_days_splits_into_two_chunks() {
        // 20240101 → 20241231 is 366 days inclusive.
        let chunks = split_date_range("20240101", "20241231").unwrap();
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].0, "20240101");
        assert_eq!(chunks[0].1, "20241230");
        assert_eq!(chunks[1].0, "20241231");
        assert_eq!(chunks[1].1, "20241231");
    }

    #[test]
    fn invalid_yyyymmdd_returns_err() {
        let err = split_date_range("2024-01-01", "20241231").unwrap_err();
        assert!(matches!(err, ChunkError::InvalidDate(_, _)));
    }

    #[test]
    fn end_before_start_returns_err() {
        let err = split_date_range("20241231", "20240101").unwrap_err();
        assert!(matches!(err, ChunkError::EndBeforeStart { .. }));
    }

    #[test]
    fn ymd_round_trip_preserves_date() {
        for s in &["20240101", "19900315", "20261231", "20200229"] {
            let parsed = Ymd::from_yyyymmdd(s).unwrap();
            assert_eq!(&parsed.to_yyyymmdd(), *s, "round-trip failed for {s}");
            let reparsed = Ymd::from_ord(parsed.to_ord());
            assert_eq!(reparsed, parsed, "ordinal round-trip failed for {s}");
        }
    }

    #[test]
    fn impossible_gregorian_dates_are_rejected() {
        // Feb 29 outside a leap year, Feb 31, Apr 31, month 0/13, day 0,
        // century non-leap (1900) — the classic misvalidations.
        for s in [
            "20230229", "20240231", "20240431", "20240001", "20241301", "20240100", "19000229",
        ] {
            assert!(
                Ymd::from_yyyymmdd(s).is_err(),
                "expected {s} to be rejected"
            );
        }
        // 2000 is a quadricentennial leap year.
        assert!(Ymd::from_yyyymmdd("20000229").is_ok());
    }

    #[test]
    fn chunks_cover_exactly_the_requested_range() {
        let (start, end) = ("20200101", "20261231");
        let chunks = split_date_range(start, end).unwrap();
        let s = Ymd::from_yyyymmdd(start).unwrap().to_ord();
        let e = Ymd::from_yyyymmdd(end).unwrap().to_ord();
        let mut covered = 0;
        for (cs, ce) in &chunks {
            let c_start = Ymd::from_yyyymmdd(cs).unwrap().to_ord();
            let c_end = Ymd::from_yyyymmdd(ce).unwrap().to_ord();
            assert!(c_end - c_start < MAX_SPAN_DAYS);
            covered += c_end - c_start + 1;
        }
        assert_eq!(
            covered,
            e - s + 1,
            "chunks must cover the range exactly once"
        );
        assert_eq!(chunks.first().unwrap().0, start);
        assert_eq!(chunks.last().unwrap().1, end);
        for w in chunks.windows(2) {
            let prev_end = Ymd::from_yyyymmdd(&w[0].1).unwrap().to_ord();
            let next_start = Ymd::from_yyyymmdd(&w[1].0).unwrap().to_ord();
            assert_eq!(next_start, prev_end + 1, "chunks must be contiguous");
        }
    }

    // ── plan construction ──

    /// Full-chain single-day tick query over the regular session — the
    /// headline sharding shape.
    fn chain_day_query() -> ShardQuery {
        ShardQuery {
            symbol: Some("SPXW".into()),
            expiration: Some("*".into()),
            strike: Some("*".into()),
            right: Some("both".into()),
            date: Some("20260710".into()),
            start_time: Some("09:30:00".into()),
            end_time: Some("16:00:00".into()),
            interval: Some("tick".into()),
            ..ShardQuery::default()
        }
    }

    /// The `right` override a band carries (`None` for a plain time band).
    fn band_right(b: &ShardBand) -> Option<&str> {
        match b {
            ShardBand::Time { right, .. } | ShardBand::Expiration { right, .. } => right.as_deref(),
            ShardBand::Date { .. } => None,
        }
    }

    #[test]
    fn a_single_day_cuts_overlapping_time_bands_only_when_buffered() {
        // The buffered merge stitches each seam, so a single tick day cuts
        // into equal time bands, each running `SEAM_OVERLAP_MS` past the
        // next band's start, and a chain over both rights splits by right
        // first, then by time within each right. The streaming path hands
        // chunks over as they arrive and cannot stitch, so it never cuts
        // the window: everything but a chain stays one request, and a chain
        // over both rights splits into one call band and one put band.
        let day =
            |expiration: Option<&str>, strike: Option<&str>, right: Option<&str>| ShardQuery {
                symbol: Some("SPXW".into()),
                expiration: expiration.map(Into::into),
                strike: strike.map(Into::into),
                right: right.map(Into::into),
                date: Some("20260710".into()),
                start_time: Some("09:30:00".into()),
                end_time: Some("16:00:00".into()),
                interval: Some("tick".into()),
                ..ShardQuery::default()
            };
        let contract = day(Some("20260717"), Some("6000"), Some("call"));
        let plain = Some(vec![None; 8]);
        let by_right = |n| {
            Some(
                [Some("call"), Some("put")]
                    .into_iter()
                    .flat_map(|right| std::iter::repeat_n(right, n))
                    .collect::<Vec<_>>(),
            )
        };
        for (endpoint, query, buffered, streamed) in [
            (
                "option_history_quote",
                contract.clone(),
                plain.clone(),
                None,
            ),
            // A trade pull carries no interval at all. Eight bands whatever
            // the contract traded: the row count is not in the request shape,
            // so an illiquid contract over-shards rather than a liquid one
            // losing its fan-out.
            (
                "option_history_trade",
                ShardQuery {
                    interval: None,
                    ..contract
                },
                plain.clone(),
                None,
            ),
            // A concrete strike over both rights is two contracts, never
            // right-split: a fully concrete request comes back without the
            // identity columns, so the merged call and put rows could not
            // be told apart. Every band leaves the query's own `both`.
            (
                "option_history_quote",
                day(Some("20260717"), Some("6000"), Some("both")),
                plain.clone(),
                None,
            ),
            // A chain already pinned to one right has nothing to split by
            // right.
            (
                "option_history_quote",
                day(Some("20260717"), Some("*"), Some("call")),
                plain.clone(),
                None,
            ),
            (
                "stock_history_quote",
                ShardQuery {
                    symbol: Some("AAPL".into()),
                    ..day(None, None, None)
                },
                plain,
                None,
            ),
            (
                "option_history_quote",
                day(Some("*"), Some("*"), Some("both")),
                by_right(4),
                by_right(1),
            ),
        ] {
            for (cut_window, expected) in [(true, buffered), (false, streamed)] {
                let plan = plan_query(endpoint, &query, 8, cut_window).ok();
                assert_eq!(
                    plan.as_ref()
                        .map(|plan| plan.bands.iter().map(band_right).collect::<Vec<_>>()),
                    expected,
                    "{endpoint} {query:?} cut_window={cut_window}"
                );
                // Each right's bands span the window in equal nominal spans,
                // each band running `SEAM_OVERLAP_MS` past the next one's
                // start.
                let bands = plan.as_ref().map_or(&[][..], |plan| &plan.bands);
                for right in bands.chunk_by(|a, b| band_right(a) == band_right(b)) {
                    let w: Vec<(i64, i64)> = right.iter().map(band_window_ms).collect();
                    assert_eq!(
                        (w[0].0, w[w.len() - 1].1),
                        (34_200_000, 57_600_000),
                        "{endpoint} cut_window={cut_window}"
                    );
                    let mut spans = vec![w[w.len() - 1].1 - w[w.len() - 1].0 + 1];
                    for pair in w.windows(2) {
                        assert_eq!(pair[0].1, pair[1].0 - 1 + SEAM_OVERLAP_MS, "{endpoint}");
                        spans.push(pair[1].0 - pair[0].0);
                    }
                    let (min, max) = (spans.iter().min().unwrap(), spans.iter().max().unwrap());
                    assert!(max - min <= 1, "{endpoint}: unequal band spans {spans:?}");
                }
            }
        }
    }

    #[test]
    fn a_quote_tick_chain_day_lists_its_contracts() {
        // The call and put time bands of a quote-tick chain over every
        // expiration are the fallback: the chain lists its contracts and
        // splits by expiration, at one quote a second per contract.
        let plan = plan_query("option_history_quote", &chain_day_query(), 8, true)
            .expect("full-day chain must shard");
        let listing = plan
            .listing
            .expect("a quote-tick chain lists its contracts");
        assert!(listing.split_rights);
        assert_eq!(listing.rows_per_contract, 23_401);
        // A trade chain is too sparse for that and a tick Greeks chain is
        // refused over every expiration; both keep the time bands.
        for endpoint in ["option_history_trade", "option_history_greeks_all"] {
            let plan = plan_query(endpoint, &chain_day_query(), 8, true).expect("shards on time");
            assert_eq!((plan.bands.len(), plan.listing), (8, None), "{endpoint}");
        }
    }

    #[test]
    fn narrow_window_declines_concrete_but_still_splits_a_chain_by_right() {
        // A concrete contract too narrow for two time bands stays on the
        // single stream: there is nothing to split.
        let mut concrete = chain_day_query();
        concrete.expiration = Some("20260710".into());
        concrete.strike = Some("6000".into());
        concrete.right = Some("call".into());
        concrete.end_time = Some("09:36:00".into());
        assert_eq!(
            plan_query("option_history_quote", &concrete, 8, true),
            Err(ShardDecline::NarrowWindow)
        );
        // A both-rights chain over the same narrow window still has
        // contracts to divide, so it fans out into one call band and one
        // put band (no time split fits, so one full-window band each).
        let mut chain = chain_day_query();
        chain.end_time = Some("09:36:00".into());
        let plan =
            plan_query("option_history_quote", &chain, 8, true).expect("chain splits by right");
        assert_eq!(plan.bands.len(), 2);
        assert_eq!(
            plan.bands.iter().map(band_right).collect::<Vec<_>>(),
            vec![Some("call"), Some("put")]
        );
    }

    #[test]
    fn chain_band_override_rewrites_contract_spec_right_on_the_wire() {
        // Regression for the seam the plan/merge tests skip: a call/put
        // override must actually reach the wire. `right` lives inside
        // `contract_spec` (the top-level `right` slot is the empty legacy
        // field), so `shard_apply_field!` has to rewrite
        // `contract_spec.right`. An arm keyed on a non-existent top-level
        // `right` field never expands, leaving the call and put bands
        // byte-identical and doubling every row of a both-rights chain.
        use crate::proto;
        fn query() -> proto::OptionHistoryQuoteRequestQuery {
            proto::OptionHistoryQuoteRequestQuery {
                contract_spec: Some(proto::ContractSpec {
                    symbol: "SPXW".into(),
                    expiration: "20260717".into(),
                    strike: Some("*".into()),
                    right: Some("both".into()),
                }),
                start_time: Some("09:30:00.000".into()),
                end_time: Some("16:00:00.000".into()),
                ..Default::default()
            }
        }

        // Bands are applied by reference, exactly as the fan-out does.
        let call_band = ShardBand::Time {
            start_time: "09:30:00.000".into(),
            end_time: "12:44:59.999".into(),
            right: Some("call".into()),
        };
        let plain_band = ShardBand::Time {
            start_time: "12:45:00.000".into(),
            end_time: "16:00:00.000".into(),
            right: None,
        };
        let date_band = ShardBand::Date {
            start_date: "20260101".into(),
            end_date: "20260131".into(),
            right: None,
        };

        // A call-carrying time band rewrites right -> "call" AND the window.
        let mut q = query();
        let band = &call_band;
        shard_apply_field!(q, band, contract_spec);
        shard_apply_field!(q, band, start_time);
        shard_apply_field!(q, band, end_time);
        assert_eq!(
            q.contract_spec.as_ref().unwrap().right.as_deref(),
            Some("call"),
            "call band must rewrite contract_spec.right on the wire"
        );
        assert_eq!(q.start_time.as_deref(), Some("09:30:00.000"));
        assert_eq!(q.end_time.as_deref(), Some("12:44:59.999"));

        // A time band with no right override leaves it as issued.
        let mut q2 = query();
        let band = &plain_band;
        shard_apply_field!(q2, band, contract_spec);
        assert_eq!(
            q2.contract_spec.as_ref().unwrap().right.as_deref(),
            Some("both")
        );

        // A date band with no right override leaves contract_spec as issued.
        let mut q3 = query();
        let band = &date_band;
        shard_apply_field!(q3, band, contract_spec);
        assert_eq!(
            q3.contract_spec.as_ref().unwrap().right.as_deref(),
            Some("both")
        );

        // A right-carrying date band (call/put split of a multi-day both-rights
        // chain) must rewrite contract_spec.right on the wire, like a time band.
        let put_date_band = ShardBand::Date {
            start_date: "20260101".into(),
            end_date: "20260131".into(),
            right: Some("put".into()),
        };
        let mut q4 = query();
        let band = &put_date_band;
        shard_apply_field!(q4, band, contract_spec);
        assert_eq!(
            q4.contract_spec.as_ref().unwrap().right.as_deref(),
            Some("put"),
            "a right-carrying date band must rewrite contract_spec.right on the wire"
        );

        // An expiration band rewrites the expiration and right, and leaves
        // the window as issued.
        let expiration_band = ShardBand::Expiration {
            expiration: "20260724".into(),
            right: Some("call".into()),
        };
        let mut q5 = query();
        let band = &expiration_band;
        shard_apply_field!(q5, band, contract_spec);
        shard_apply_field!(q5, band, start_time);
        shard_apply_field!(q5, band, end_time);
        let spec = q5.contract_spec.as_ref().unwrap();
        assert_eq!(spec.expiration, "20260724");
        assert_eq!(spec.right.as_deref(), Some("call"));
        assert_eq!(q5.start_time.as_deref(), Some("09:30:00.000"));
        assert_eq!(q5.end_time.as_deref(), Some("16:00:00.000"));
    }

    #[test]
    fn width_under_two_declines() {
        assert_eq!(
            plan_query("option_history_quote", &chain_day_query(), 1, true),
            Err(ShardDecline::WidthUnderTwo)
        );
        assert_eq!(
            plan_query("option_history_quote", &chain_day_query(), 0, true),
            Err(ShardDecline::WidthUnderTwo)
        );
    }

    #[test]
    fn unlisted_endpoint_declines() {
        assert_eq!(
            plan_query("option_history_eod", &chain_day_query(), 8, true),
            Err(ShardDecline::UnlistedEndpoint)
        );
        assert_eq!(
            plan_query("stock_snapshot_quote", &chain_day_query(), 8, true),
            Err(ShardDecline::UnlistedEndpoint)
        );
    }

    #[test]
    fn malformed_window_declines() {
        // An axis is selected (both time fields present) but the window
        // does not parse / is inverted: the malformed-window gate names
        // the reason instead of silently reporting "no axis".
        let mut query = chain_day_query();
        query.start_time = Some("garbage".into());
        assert_eq!(
            plan_query("option_history_quote", &query, 8, true),
            Err(ShardDecline::MalformedWindow)
        );
        let mut query = chain_day_query();
        query.start_time = Some("16:00:00".into());
        query.end_time = Some("09:30:00".into());
        assert_eq!(
            plan_query("option_history_quote", &query, 8, true),
            Err(ShardDecline::MalformedWindow)
        );
    }

    #[test]
    fn expiration_bands_cover_every_listed_expiration_once() {
        let contract = |expiration, right| OptionContract {
            symbol: "SPXW".into(),
            expiration,
            strike: 6000.0,
            right,
        };
        // Unsorted, with repeats across strikes and rights.
        let day = [
            contract(20260717, 'P'),
            contract(20260710, 'C'),
            contract(20260717, 'C'),
            contract(20260710, 'P'),
            contract(20260724, 'P'),
        ];
        let band = |expiration: &str, right: Option<&str>| ShardBand::Expiration {
            expiration: expiration.into(),
            right: right.map(str::to_owned),
        };
        let listing = |right, split_rights, rows_per_contract| ChainListing {
            symbol: "SPXW".into(),
            date: "20260710".into(),
            max_dte: None,
            right,
            split_rights,
            rows_per_contract,
        };
        let big = EXPIRATION_SPLIT_MIN_ROWS;
        assert_eq!(
            expiration_bands(&listing(None, true, big), &day),
            Some(vec![
                band("20260710", Some("call")),
                band("20260710", Some("put")),
                band("20260717", Some("call")),
                band("20260717", Some("put")),
                band("20260724", Some("call")),
                band("20260724", Some("put")),
            ])
        );
        // Both rights kept whole per expiration.
        assert_eq!(
            expiration_bands(&listing(None, false, big), &day),
            Some(vec![
                band("20260710", None),
                band("20260717", None),
                band("20260724", None),
            ])
        );
        // A call chain lists only the expirations with calls, and keeps its
        // own right.
        assert_eq!(
            expiration_bands(&listing(Some('C'), false, big), &day),
            Some(vec![band("20260710", None), band("20260717", None)])
        );
        // Under two expirations, or under the row floor (five contracts
        // just below it), the plan keeps its fallback.
        assert_eq!(expiration_bands(&listing(None, true, big), &day[..1]), None);
        let under = (EXPIRATION_SPLIT_MIN_ROWS - 1) / 5;
        assert_eq!(expiration_bands(&listing(None, true, under), &day), None);
        assert!(expiration_bands(&listing(None, true, under + 1), &day).is_some());
    }

    #[test]
    fn bounded_interval_declines_the_time_axis_for_every_shape() {
        // Interval bars accumulate from the request's window start
        // (cumulative vwap, last-tick carry), so a mid-window band seam
        // changes bar VALUES even when the row count matches. No
        // bounded-interval single-day pull may cut its window, concrete
        // or chain alike.
        let mut concrete = chain_day_query();
        concrete.expiration = Some("20260710".into());
        concrete.strike = Some("6000".into());
        concrete.right = Some("call".into());
        concrete.interval = Some("1s".into());
        assert_eq!(
            plan_query("option_history_quote", &concrete, 8, true),
            Err(ShardDecline::IntervalBars)
        );
        // The same contract at tick interval carries no bars and shards.
        concrete.interval = Some("tick".into());
        assert!(plan_query("option_history_quote", &concrete, 8, true).is_ok());
        // A both-rights chain at a bounded interval never cuts its window:
        // every expiration lists first and splits per expiration and right,
        // with one band per right over the whole window as the fallback.
        let mut chain = chain_day_query();
        chain.interval = Some("1s".into());
        let whole_window = |right: &str| ShardBand::Time {
            start_time: "09:30:00.000".into(),
            end_time: "16:00:00.000".into(),
            right: Some(right.into()),
        };
        let listing = |split_rights| ChainListing {
            symbol: "SPXW".into(),
            date: "20260710".into(),
            max_dte: None,
            right: None,
            split_rights,
            rows_per_contract: 23_401,
        };
        assert_eq!(
            plan_query("option_history_quote", &chain, 8, true),
            Ok(ShardPlan {
                bands: vec![whole_window("call"), whole_window("put")],
                listing: Some(listing(true)),
            })
        );
        // The server refuses an every-expiration OHLC chain, so it never
        // lists.
        assert_eq!(
            plan_query("option_history_ohlc", &chain, 8, true),
            Ok(ShardPlan {
                bands: vec![whole_window("call"), whole_window("put")],
                listing: None,
            })
        );
        // One expiration has nothing to list.
        let mut one_expiration = chain.clone();
        one_expiration.expiration = Some("20260710".into());
        assert_eq!(
            plan_query("option_history_quote", &one_expiration, 8, true),
            Ok(ShardPlan {
                bands: vec![whole_window("call"), whole_window("put")],
                listing: None,
            })
        );
        // The server refuses an every-expiration Greeks chain below a
        // minute, so a one-second Greeks chain never lists either.
        assert_eq!(
            plan_query("option_history_greeks_all", &chain, 8, true),
            Ok(ShardPlan {
                bands: vec![whole_window("call"), whole_window("put")],
                listing: None,
            })
        );
        // The `out_of_the_money` volatility method reads the other side, so
        // each expiration keeps both rights and the fallback is one stream.
        let mut otm = chain.clone();
        otm.interval = Some("1m".into());
        otm.implied_vol_method = Some("out_of_the_money".into());
        assert_eq!(
            plan_query("option_history_binomial_greeks_first_order", &otm, 8, true),
            Ok(ShardPlan {
                bands: Vec::new(),
                listing: Some(ChainListing {
                    split_rights: false,
                    rows_per_contract: 391,
                    ..listing(false)
                }),
            })
        );
        one_expiration.implied_vol_method = Some("out_of_the_money".into());
        assert_eq!(
            plan_query(
                "option_history_binomial_greeks_first_order",
                &one_expiration,
                8,
                true
            ),
            Err(ShardDecline::IntervalBars)
        );
        // An unrecognized interval spelling errs toward bars: it may well
        // be a bar interval to the server, so the window stays whole.
        concrete.interval = Some("weird".into());
        assert_eq!(
            plan_query("option_history_quote", &concrete, 8, true),
            Err(ShardDecline::IntervalBars)
        );
        // The tick chain keeps the headline call/put fan-out.
        chain.interval = Some("tick".into());
        assert!(plan_query("option_history_quote", &chain, 8, true).is_ok());
    }

    #[test]
    fn daily_only_families_decline_first_class_over_a_wide_range() {
        // eod / open_interest return <= 1 row/day/contract and carry no
        // intraday window, so they are absent from the allowlist and decline
        // via UnlistedEndpoint before an axis is ever selected — even over a
        // wide, date-shardable-LOOKING one-year range. The allowlist is
        // machine-tied to the registry by
        // `shardable_set_matches_registry_bandable`; this pins the
        // consequence at the plan level.
        let stock_eod = ShardQuery {
            symbol: Some("AAPL".into()),
            start_date: Some("20250101".into()),
            end_date: Some("20251231".into()),
            ..ShardQuery::default()
        };
        assert_eq!(
            plan_query("stock_history_eod", &stock_eod, 8, true),
            Err(ShardDecline::UnlistedEndpoint)
        );
        let open_interest = ShardQuery {
            symbol: Some("SPXW".into()),
            expiration: Some("20260117".into()),
            strike: Some("6000".into()),
            right: Some("call".into()),
            start_date: Some("20250101".into()),
            end_date: Some("20251231".into()),
            ..ShardQuery::default()
        };
        assert_eq!(
            plan_query("option_history_open_interest", &open_interest, 8, true),
            Err(ShardDecline::UnlistedEndpoint)
        );
    }

    #[test]
    fn at_time_shards_by_date_for_whole_market_and_option_chains_not_concrete() {
        // As-of over a date range: the per-day server compute parallelizes
        // across date bands (measured ~10x on a one-year stock pull). No
        // interval, so the date axis bands the range.
        let stock_at_time = ShardQuery {
            symbol: Some("AAPL".into()),
            start_date: Some("20250101".into()),
            end_date: Some("20251231".into()),
            ..ShardQuery::default()
        };
        let plan = plan_query("stock_at_time_trade", &stock_at_time, 8, true)
            .expect("whole-market at_time shards on the date axis");
        assert_eq!(plan.bands.len(), 8);
        // A `*` chain option at_time is dense (every strike, as-of a time,
        // each day) and bands the date range the same way.
        let chain_at_time = ShardQuery {
            symbol: Some("SPXW".into()),
            expiration: Some("*".into()),
            strike: Some("*".into()),
            start_date: Some("20250101".into()),
            end_date: Some("20251231".into()),
            ..ShardQuery::default()
        };
        let plan = plan_query("option_at_time_quote", &chain_at_time, 8, true)
            .expect("a `*` chain at_time shards on the date axis");
        assert_eq!(plan.bands.len(), 8);
        // A concrete single-contract option at_time is sparse over a wide
        // range (the contract lives only near expiry), so it declines and
        // stays on the single stream.
        let concrete_at_time = ShardQuery {
            symbol: Some("SPXW".into()),
            expiration: Some("20260117".into()),
            strike: Some("6000".into()),
            right: Some("call".into()),
            start_date: Some("20250101".into()),
            end_date: Some("20251231".into()),
            ..ShardQuery::default()
        };
        assert_eq!(
            plan_query("option_at_time_trade", &concrete_at_time, 8, true),
            Err(ShardDecline::SmallGrid)
        );
    }

    #[test]
    fn date_axis_bounded_interval_gates_small_grids() {
        // Date-axis twin of the time-axis grid gate: a stock query at a
        // bounded bar interval over a multi-day range is capped at one
        // row per grid slot per day (the regular session when the query
        // carries no window), so a provably-small pull declines.
        let mut query = ShardQuery {
            symbol: Some("AAPL".into()),
            start_date: Some("20240101".into()),
            end_date: Some("20240131".into()),
            interval: Some("1m".into()),
            ..ShardQuery::default()
        };
        assert_eq!(
            plan_query("stock_history_ohlc", &query, 8, true),
            Err(ShardDecline::SmallGrid)
        );
        // The same range at tick interval has no grid ceiling and shards.
        query.interval = Some("tick".into());
        assert!(plan_query("stock_history_ohlc", &query, 8, true).is_ok());
        // A bounded interval fine enough that the day-count × per-day
        // grid clears SHARD_MIN_GRID_ROWS shards too: 60 days × 10ms
        // over the assumed regular session is ~140 M grid slots.
        query.interval = Some("10ms".into());
        query.end_date = Some("20240229".into());
        assert!(plan_query("stock_history_ohlc", &query, 8, true).is_ok());
    }

    #[test]
    fn multi_day_range_splits_into_equal_date_bands() {
        let query = ShardQuery {
            symbol: Some("AAPL".into()),
            start_date: Some("20240101".into()),
            end_date: Some("20240131".into()),
            interval: Some("tick".into()),
            ..ShardQuery::default()
        };
        let plan = plan_query("stock_history_trade", &query, 4, true).expect("31 days must shard");
        assert_eq!(plan.bands.len(), 4);
        // Bands are contiguous, cover the range exactly once, and their
        // day counts differ by at most one.
        let ords: Vec<(i64, i64)> = plan
            .bands
            .iter()
            .map(|b| match b {
                ShardBand::Date {
                    start_date,
                    end_date,
                    ..
                } => (
                    Ymd::from_yyyymmdd(start_date).unwrap().to_ord(),
                    Ymd::from_yyyymmdd(end_date).unwrap().to_ord(),
                ),
                other => panic!("expected date bands, got {other:?}"),
            })
            .collect();
        assert_eq!(ords[0].0, Ymd::from_yyyymmdd("20240101").unwrap().to_ord());
        assert_eq!(
            ords.last().unwrap().1,
            Ymd::from_yyyymmdd("20240131").unwrap().to_ord()
        );
        for w in ords.windows(2) {
            assert_eq!(w[1].0, w[0].1 + 1, "date bands must be contiguous");
        }
        let days: Vec<i64> = ords.iter().map(|(s, e)| e - s + 1).collect();
        let (min, max) = (days.iter().min().unwrap(), days.iter().max().unwrap());
        assert!(max - min <= 1, "unequal band day counts: {days:?}");
        assert_eq!(days.iter().sum::<i64>(), 31);
    }

    #[test]
    fn date_bands_cap_at_one_band_per_day() {
        let query = ShardQuery {
            symbol: Some("AAPL".into()),
            start_date: Some("20240101".into()),
            end_date: Some("20240102".into()),
            interval: Some("tick".into()),
            ..ShardQuery::default()
        };
        let plan = plan_query("stock_history_trade", &query, 8, true).expect("two days shard");
        assert_eq!(plan.bands.len(), 2);
    }

    // ── axis selection ──

    fn q() -> ShardQuery {
        ShardQuery::default()
    }

    #[test]
    fn multi_day_range_selects_date_axis() {
        let mut query = q();
        query.start_date = Some("20240101".into());
        query.end_date = Some("20240301".into());
        assert_eq!(select_axis(&query), Some(ShardAxis::Date));
    }

    #[test]
    fn single_day_with_window_selects_time_axis() {
        let mut query = q();
        query.date = Some("20260710".into());
        query.start_time = Some("09:30:00".into());
        query.end_time = Some("16:00:00".into());
        assert_eq!(select_axis(&query), Some(ShardAxis::Time));
    }

    #[test]
    fn degenerate_one_day_range_selects_time_axis() {
        let mut query = q();
        query.start_date = Some("20260710".into());
        query.end_date = Some("20260710".into());
        query.start_time = Some("09:30:00".into());
        query.end_time = Some("16:00:00".into());
        assert_eq!(select_axis(&query), Some(ShardAxis::Time));
    }

    #[test]
    fn single_day_chain_without_window_is_not_sharded() {
        // A single-day option query with no intraday window has no usable
        // cut axis (dates cannot split one day, and no time window exists
        // to band), so it stays on the single stream.
        let mut query = q();
        query.date = Some("20260710".into());
        query.expiration = Some("20260710".into());
        query.right = Some("both".into());
        assert_eq!(select_axis(&query), None);
    }

    #[test]
    fn ambiguous_date_plus_range_is_not_sharded() {
        // Both a single `date` and a range: server precedence is its own;
        // never guess.
        let mut query = q();
        query.date = Some("20260710".into());
        query.start_date = Some("20260701".into());
        query.end_date = Some("20260731".into());
        query.start_time = Some("09:30:00".into());
        query.end_time = Some("16:00:00".into());
        assert_eq!(select_axis(&query), None);
    }

    #[test]
    fn no_axis_fields_is_not_sharded() {
        assert_eq!(select_axis(&q()), None);
    }

    // ── band construction ──

    /// Parsed inclusive `[start_ms, end_ms]` window of a time band.
    fn band_window_ms(b: &ShardBand) -> (i64, i64) {
        match b {
            ShardBand::Time {
                start_time,
                end_time,
                ..
            } => (
                parse_ms_of_day(start_time).unwrap(),
                parse_ms_of_day(end_time).unwrap(),
            ),
            other => panic!("expected time bands, got {other:?}"),
        }
    }

    #[test]
    fn time_bands_format_wire_canonical_times() {
        let start = parse_ms_of_day("09:30:00").unwrap();
        let end = parse_ms_of_day("16:00:00").unwrap();
        let bands = time_bands(start, end, 2, None);
        // The first band runs five seconds past the second band's start.
        assert_eq!(
            bands,
            vec![
                ShardBand::Time {
                    start_time: "09:30:00.000".into(),
                    end_time: "12:45:04.999".into(),
                    right: None,
                },
                ShardBand::Time {
                    start_time: "12:45:00.000".into(),
                    end_time: "16:00:00.000".into(),
                    right: None,
                },
            ]
        );
    }

    #[test]
    fn date_bands_partition_the_range_exactly() {
        let s = Ymd::from_yyyymmdd("20240101").unwrap().to_ord();
        let e = Ymd::from_yyyymmdd("20240131").unwrap().to_ord();
        let bands = date_bands(s, e, 3, None);
        assert_eq!(
            bands,
            vec![
                ShardBand::Date {
                    start_date: "20240101".into(),
                    end_date: "20240110".into(),
                    right: None,
                },
                ShardBand::Date {
                    start_date: "20240111".into(),
                    end_date: "20240120".into(),
                    right: None,
                },
                ShardBand::Date {
                    start_date: "20240121".into(),
                    end_date: "20240131".into(),
                    right: None,
                },
            ]
        );
    }

    #[test]
    fn short_range_both_rights_chain_splits_date_bands_by_right() {
        // A 2-day both-rights chain at pool width 8: date bands alone give
        // two bands and idle six lanes, so the plan right-splits into call
        // and put date bands (two each) to take more of the pool. `strike`
        // stays `*`, so the ordered merge still groups per contract.
        let q = ShardQuery {
            symbol: Some("SPXW".into()),
            expiration: Some("*".into()),
            strike: Some("*".into()),
            right: Some("both".into()),
            start_date: Some("20240102".into()),
            end_date: Some("20240103".into()),
            interval: Some("tick".into()),
            ..Default::default()
        };
        let plan = plan_query("option_history_quote", &q, 8, true).expect("chain should shard");
        assert_eq!(
            plan.bands,
            vec![
                ShardBand::Date {
                    start_date: "20240102".into(),
                    end_date: "20240102".into(),
                    right: Some("call".into()),
                },
                ShardBand::Date {
                    start_date: "20240103".into(),
                    end_date: "20240103".into(),
                    right: Some("call".into()),
                },
                ShardBand::Date {
                    start_date: "20240102".into(),
                    end_date: "20240102".into(),
                    right: Some("put".into()),
                },
                ShardBand::Date {
                    start_date: "20240103".into(),
                    end_date: "20240103".into(),
                    right: Some("put".into()),
                },
            ]
        );
        // The server refuses `out_of_the_money` on one right, so that
        // chain keeps both rights in every band.
        let q = ShardQuery {
            implied_vol_method: Some("out_of_the_money".into()),
            ..q
        };
        let plan = plan_query("option_history_binomial_greeks_first_order", &q, 8, true)
            .expect("chain should still date-shard");
        assert!(
            plan.bands
                .iter()
                .all(|b| matches!(b, ShardBand::Date { right: None, .. }))
        );
    }

    #[test]
    fn tick_chain_over_short_range_stays_single_day_not_right_split() {
        // The server accepts a tick chain only one day at a time, so a
        // multi-day tick chain must fan out into single-day bands. A 6-day
        // tick both-rights chain at width 8 must NOT right-split: the halved
        // band count would span two days per band, which the server rejects.
        // It falls through to one band per day (the plan a tick chain has
        // always used), no right override.
        let q = ShardQuery {
            symbol: Some("SPXW".into()),
            expiration: Some("*".into()),
            strike: Some("*".into()),
            right: Some("both".into()),
            start_date: Some("20240102".into()),
            end_date: Some("20240107".into()), // 6 days
            interval: Some("tick".into()),
            ..Default::default()
        };
        let plan = plan_query("option_history_quote", &q, 8, true).expect("chain should shard");
        assert_eq!(plan.bands.len(), 6, "one band per day");
        for band in &plan.bands {
            match band {
                ShardBand::Date {
                    start_date,
                    end_date,
                    right,
                } => {
                    assert_eq!(start_date, end_date, "each tick band must be a single day");
                    assert_eq!(
                        right.as_deref(),
                        None,
                        "no right split for a multi-day tick chain"
                    );
                }
                other => panic!("expected date bands, got {other:?}"),
            }
        }
    }

    #[test]
    fn tick_chain_over_wide_range_stays_single_day_per_band() {
        // Regression: a tick chain longer than the pool width must still take
        // one band per day, not `width` bands that each span several days (the
        // server rejects a tick band wider than a day). A 12-day chain at
        // width 8 caps every OTHER family at 8 bands; tick takes all 12.
        let q = ShardQuery {
            symbol: Some("SPXW".into()),
            expiration: Some("*".into()),
            strike: Some("*".into()),
            right: Some("both".into()),
            start_date: Some("20240102".into()),
            end_date: Some("20240113".into()), // 12 days > width 8
            interval: Some("tick".into()),
            ..Default::default()
        };
        let plan = plan_query("option_history_quote", &q, 8, true).expect("chain should shard");
        assert_eq!(
            plan.bands.len(),
            12,
            "one band per day even past the pool width"
        );
        for band in &plan.bands {
            match band {
                ShardBand::Date {
                    start_date,
                    end_date,
                    ..
                } => assert_eq!(start_date, end_date, "each tick band must be a single day"),
                other => panic!("expected date bands, got {other:?}"),
            }
        }
    }

    // ── time / interval parsing ──

    #[test]
    fn parse_ms_of_day_accepts_wire_forms() {
        assert_eq!(parse_ms_of_day("09:30:00"), Some(34_200_000));
        assert_eq!(parse_ms_of_day("09:30"), Some(34_200_000));
        assert_eq!(parse_ms_of_day("16:00:00.000"), Some(57_600_000));
        assert_eq!(parse_ms_of_day("09:30:00.5"), Some(34_200_500));
        assert_eq!(parse_ms_of_day("34200000"), Some(34_200_000));
        assert_eq!(parse_ms_of_day("86400000"), None);
        assert_eq!(parse_ms_of_day("09:61"), None);
        assert_eq!(parse_ms_of_day("garbage"), None);
        // Negative components are rejected (keeps the range guard a total order).
        assert_eq!(parse_ms_of_day("-1:30:00"), None);
        assert_eq!(parse_ms_of_day("09:-5:00"), None);
    }

    #[test]
    fn chain_key_ranks_match_the_wire_comparator() {
        let key = ChainKey::new;
        // Column precedence: expiration, then strike, then right; call
        // before put.
        assert!(key(20260709, 999.0, 'P') < key(20260710, 1.0, 'C'));
        assert!(key(20260710, 50.0, 'P') < key(20260710, 100.0, 'C'));
        assert!(key(20260710, 100.0, 'C') < key(20260710, 100.0, 'P'));
        // The parser's absent-cell seeds rank LAST within their column —
        // the rank wire-null key cells sorted to.
        assert!(key(20991231, 1.0, 'C') < key(0, 1.0, 'C'));
        assert!(key(20260710, 100.0, 'P') < key(20260710, 0.0, 'C'));
        assert!(key(20260710, 100.0, 'P') < key(20260710, 100.0, '\0'));
        // Strikes order numerically across sign and fraction (total order
        // via the f64 bit map).
        assert!(key(20260710, -1.5, 'C') < key(20260710, 1.5, 'C'));
        assert!(key(20260710, 1.25, 'C') < key(20260710, 1.5, 'C'));
        // Equality is exact per column — run detection folds only rows of
        // one contract.
        assert_eq!(key(20260710, 100.0, 'C'), key(20260710, 100.0, 'C'));
        assert_ne!(key(20260710, 100.0, 'C'), key(20260710, 100.5, 'C'));
        assert_ne!(key(20260710, 100.0, 'C'), key(20260710, 100.0, 'P'));
    }

    #[test]
    fn interval_ms_understands_wire_spellings() {
        assert_eq!(interval_ms("tick"), None);
        assert_eq!(interval_ms("1s"), Some(1_000));
        assert_eq!(interval_ms("5m"), Some(300_000));
        assert_eq!(interval_ms("1h"), Some(3_600_000));
        assert_eq!(interval_ms("100ms"), Some(100));
        assert_eq!(interval_ms("60000"), Some(60_000));
        assert_eq!(interval_ms("weird"), None);
        // Oversized value overflows i64 * unit: must be None, never a panic.
        assert_eq!(interval_ms("9223372036854775h"), None);
    }

    // ── plan gates ──

    #[test]
    fn chain_detection_separates_wildcards_from_concrete_contracts() {
        // Full chain: wildcard strike + both rights.
        let mut chain = q();
        chain.expiration = Some("20260710".into());
        chain.strike = Some("*".into());
        chain.right = Some("both".into());
        assert!(chain_cross_product(&chain));
        // Wildcard expiration alone widens the universe.
        let mut exp_wild = q();
        exp_wild.expiration = Some("*".into());
        exp_wild.strike = Some("6000".into());
        exp_wild.right = Some("call".into());
        assert!(chain_cross_product(&exp_wild));
        // A fully concrete contract is not a chain.
        let mut concrete = q();
        concrete.expiration = Some("20260710".into());
        concrete.strike = Some("6000".into());
        concrete.right = Some("put".into());
        assert!(!chain_cross_product(&concrete));
        // A concrete expiration + strike with both rights is two known
        // contracts, never a cross-product: `right` alone cannot make a
        // chain (right-splitting it would erase the response's identity
        // columns — see `chain_cross_product`).
        concrete.right = Some("both".into());
        assert!(!chain_cross_product(&concrete));
        concrete.right = None;
        assert!(!chain_cross_product(&concrete));
        // An absent strike is a wildcard: the pull spans every strike.
        let mut no_strike = q();
        no_strike.expiration = Some("20260710".into());
        no_strike.right = Some("call".into());
        assert!(chain_cross_product(&no_strike));
        // Stock / index queries carry no expiration and are never chains.
        let mut stock = q();
        stock.symbol = Some("AAPL".into());
        assert!(!chain_cross_product(&stock));
    }

    #[test]
    fn shard_width_clamps_into_pool() {
        assert_eq!(shard_width(None, 8), 8);
        assert_eq!(shard_width(Some(4), 8), 4);
        assert_eq!(shard_width(Some(99), 8), 8);
        assert_eq!(shard_width(Some(1), 8), 1);
        assert_eq!(shard_width(Some(0), 8), 1); // validate floors this too
        assert_eq!(shard_width(None, 0), 1);
    }

    /// Machine tie between the `#[bands]` marks of the endpoint table and
    /// the endpoint registry: an endpoint may shard exactly when the
    /// registry shows it bandable. Two families qualify:
    /// - intraday `history*` endpoints carrying a `start_time` /
    ///   `end_time` window: bands split the window;
    /// - `at_time` endpoints over a date range: bands split the range (a
    ///   concrete single-contract option at_time is admitted here and
    ///   declined at runtime).
    ///
    /// Excluded: the bounded-per-day EOD / open-interest / greeks-EOD
    /// families (a date range but no intraday window, <= 1 row/day) and
    /// snapshots / lists. A bandable endpoint added to the table without
    /// the mark fails this test, so it can never silently never-shard; a
    /// stale mark fails it from the other direction.
    ///
    /// Gated on `__internal` because the registry only exists under that
    /// feature; the CI test job enables it (via `__test-helpers`), so the
    /// tie is enforced on every CI run.
    #[cfg(feature = "__internal")]
    #[test]
    fn shardable_set_matches_registry_bandable() {
        for e in crate::mdds::registry::ENDPOINTS {
            let bandable = (e.subcategory.starts_with("history")
                && e.params.iter().any(|p| p.name == "start_time")
                && e.params.iter().any(|p| p.name == "end_time"))
                || e.subcategory == "at_time";
            assert_eq!(
                is_shardable_history_endpoint(e.name),
                bandable,
                "`{}`: `#[bands]` must mark exactly the registry's bandable \
                 set (intraday `history*` with start_time/end_time, plus \
                 every `at_time` family over a date range)",
                e.name
            );
        }
    }

    #[test]
    fn shardable_endpoints_cover_history_families_only() {
        assert!(is_shardable_history_endpoint("option_history_quote"));
        assert!(is_shardable_history_endpoint("stock_history_trade"));
        assert!(is_shardable_history_endpoint("index_history_price"));
        // Daily-only history (EOD / open interest / greeks-EOD) is
        // bounded at one row per day, so it is not shardable and
        // stays on the single stream, like snapshots and lists.
        assert!(!is_shardable_history_endpoint("option_history_eod"));
        assert!(!is_shardable_history_endpoint(
            "option_history_open_interest"
        ));
        assert!(!is_shardable_history_endpoint("stock_history_eod"));
        assert!(!is_shardable_history_endpoint("index_history_eod"));
        assert!(!is_shardable_history_endpoint("stock_snapshot_quote"));
        assert!(!is_shardable_history_endpoint("option_list_contracts"));
        // Every at_time family bands its date range. A concrete option
        // at_time is admitted here and declined at runtime in `plan_query`
        // (sparse); a `*` chain option at_time shards.
        assert!(is_shardable_history_endpoint("stock_at_time_trade"));
        assert!(is_shardable_history_endpoint("index_at_time_price"));
        assert!(is_shardable_history_endpoint("option_at_time_trade"));
        assert!(is_shardable_history_endpoint("option_at_time_quote"));
    }

    // ── ordered merge ──

    use crate::columns::{ColumnPresence, WireColumns, present_columns_from};

    /// Typed stand-in for a chain-capable tick (`contract_id = true`):
    /// the injected identity trio plus a payload column that pins row
    /// identity and time order in the assertions.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct ChainTestTick {
        expiration: i32,
        strike: f64,
        right: char,
        ms_of_day: i64,
    }

    impl ChainSortKey for ChainTestTick {
        fn chain_sort_key(&self) -> Option<ChainKey> {
            Some(ChainKey::new(self.expiration, self.strike, self.right))
        }
    }

    impl WindowTime for ChainTestTick {
        fn window_ms(&self) -> Option<i64> {
            Some(self.ms_of_day)
        }
    }

    impl WireColumns for ChainTestTick {
        fn present_columns(headers: &[&str]) -> ColumnPresence {
            present_columns_from(headers, &[("ms_of_day", "ms_of_day")], true)
        }
        fn all_columns() -> ColumnPresence {
            ColumnPresence::from_names(["ms_of_day", "expiration", "strike", "right"])
        }
    }

    /// Typed stand-in for a non-chain tick (the stock / index shapes,
    /// `chain_sort_key() == None`).
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct FlatTestTick {
        ms_of_day: i64,
    }

    impl ChainSortKey for FlatTestTick {
        fn chain_sort_key(&self) -> Option<ChainKey> {
            None
        }
    }

    impl WindowTime for FlatTestTick {
        fn window_ms(&self) -> Option<i64> {
            Some(self.ms_of_day)
        }
    }

    impl WireColumns for FlatTestTick {
        fn present_columns(headers: &[&str]) -> ColumnPresence {
            present_columns_from(headers, &[("ms_of_day", "ms_of_day")], false)
        }
        fn all_columns() -> ColumnPresence {
            ColumnPresence::from_names(["ms_of_day"])
        }
    }

    fn tick(exp: i32, strike: f64, right: char, ms: i64) -> ChainTestTick {
        ChainTestTick {
            expiration: exp,
            strike,
            right,
            ms_of_day: ms,
        }
    }

    fn chain_headers() -> Vec<String> {
        ["expiration", "strike", "right", "ms_of_day"]
            .map(String::from)
            .to_vec()
    }

    fn chain_band(rows: Vec<ChainTestTick>) -> TypedBand<ChainTestTick> {
        TypedBand {
            headers: chain_headers(),
            rows,
            root: RootColumn::Unobserved,
        }
    }

    /// Band whose schema also carries the broadcast `root` column, with
    /// the given per-band fold state.
    fn rooted_band(rows: Vec<ChainTestTick>, root: RootColumn) -> TypedBand<ChainTestTick> {
        let mut headers = chain_headers();
        headers.push("root".to_string());
        TypedBand {
            headers,
            rows,
            root,
        }
    }

    #[test]
    fn merge_restores_contract_grouped_order_across_date_bands() {
        // Canonical order for two contracts A(=strike 100) and B(=strike
        // 200): all of A in band order, then all of B. Date bands slice
        // ACROSS contracts; each band arrives contract-grouped within
        // itself. The merge must reassemble the canonical whole.
        let band1 = chain_band(vec![
            tick(20260710, 100.0, 'C', 1000),
            tick(20260710, 100.0, 'C', 2000),
            tick(20260710, 200.0, 'P', 1500),
        ]);
        let band2 = chain_band(vec![
            tick(20260710, 100.0, 'C', 5000),
            tick(20260710, 200.0, 'P', 4000),
            tick(20260710, 200.0, 'P', 6000),
        ]);
        let merged = merge_typed_in_order(vec![band1, band2], &[])
            .unwrap()
            .unwrap();
        let expected = [
            tick(20260710, 100.0, 'C', 1000),
            tick(20260710, 100.0, 'C', 2000),
            tick(20260710, 100.0, 'C', 5000),
            tick(20260710, 200.0, 'P', 1500),
            tick(20260710, 200.0, 'P', 4000),
            tick(20260710, 200.0, 'P', 6000),
        ];
        assert_eq!(merged.as_slice(), expected.as_slice());
    }

    #[test]
    fn merge_orders_call_before_put_within_a_strike() {
        // Rights interleave WITHIN (expiration, strike): C before P for
        // each pair, not all Cs before all Ps.
        let band1 = chain_band(vec![
            tick(20260710, 100.0, 'P', 1000),
            tick(20260710, 200.0, 'C', 1000),
        ]);
        let band2 = chain_band(vec![
            tick(20260710, 100.0, 'C', 4000),
            tick(20260710, 200.0, 'P', 4000),
        ]);
        let merged = merge_typed_in_order(vec![band1, band2], &[])
            .unwrap()
            .unwrap();
        let expected = [
            tick(20260710, 100.0, 'C', 4000),
            tick(20260710, 100.0, 'P', 1000),
            tick(20260710, 200.0, 'C', 1000),
            tick(20260710, 200.0, 'P', 4000),
        ];
        assert_eq!(merged.as_slice(), expected.as_slice());
    }

    #[test]
    fn merge_restores_canonical_order_from_call_put_date_bands() {
        // A short-range chain fan-out emits all-calls-then-all-puts, each
        // right sliced into date bands. With two strikes and two date bands
        // per right, the merge must interleave C before P within each
        // strike and keep band order within each contract: the canonical
        // order, independent of the right x date band split.
        let call_t1 = chain_band(vec![
            tick(20260710, 100.0, 'C', 1000),
            tick(20260710, 200.0, 'C', 1200),
        ]);
        let call_t2 = chain_band(vec![
            tick(20260710, 100.0, 'C', 5000),
            tick(20260710, 200.0, 'C', 5200),
        ]);
        let put_t1 = chain_band(vec![
            tick(20260710, 100.0, 'P', 1100),
            tick(20260710, 200.0, 'P', 1300),
        ]);
        let put_t2 = chain_band(vec![
            tick(20260710, 100.0, 'P', 5100),
            tick(20260710, 200.0, 'P', 5300),
        ]);
        let merged = merge_typed_in_order(vec![call_t1, call_t2, put_t1, put_t2], &[])
            .unwrap()
            .unwrap();
        let expected = [
            tick(20260710, 100.0, 'C', 1000),
            tick(20260710, 100.0, 'C', 5000),
            tick(20260710, 100.0, 'P', 1100),
            tick(20260710, 100.0, 'P', 5100),
            tick(20260710, 200.0, 'C', 1200),
            tick(20260710, 200.0, 'C', 5200),
            tick(20260710, 200.0, 'P', 1300),
            tick(20260710, 200.0, 'P', 5300),
        ];
        assert_eq!(merged.as_slice(), expected.as_slice());
    }

    #[test]
    fn merge_stitches_each_contract_across_overlapping_time_bands() {
        // Three time bands of one day, each running 500 ms past the next
        // one's start, so the middle band is trimmed at both ends. Each case
        // lists each contract's rows in the order the server received
        // them, and each band returns them restricted to its own window,
        // as the server does, unless the case tampers with the second band.
        // The merge must return every contract's rows exactly as received,
        // or `None`, sending the query as one request, when the seam cannot
        // be trusted.
        let plan = [
            ShardBand::Time {
                start_time: format_hms(0),
                end_time: format_hms(1_499),
                right: None,
            },
            ShardBand::Time {
                start_time: format_hms(1_000),
                end_time: format_hms(2_499),
                right: None,
            },
            ShardBand::Time {
                start_time: format_hms(2_000),
                end_time: format_hms(3_000),
                right: None,
            },
        ];
        let a = |ms| tick(20260717, 100.0, 'C', ms);
        let b = |ms| tick(20260717, 200.0, 'C', ms);
        type Tamper = fn(&mut Vec<ChainTestTick>);
        let untouched: Tamper = |_| {};
        let cases: [(&str, Vec<Vec<ChainTestTick>>, Tamper, bool); 8] = [
            (
                "no step-back",
                vec![vec![
                    a(400),
                    a(900),
                    a(1_000),
                    a(1_200),
                    a(1_499),
                    a(1_500),
                    a(2_000),
                ]],
                untouched,
                true,
            ),
            (
                "a row just before a seam received after overlap rows",
                vec![vec![
                    a(900),
                    a(1_000),
                    a(1_100),
                    a(999),
                    a(1_600),
                    a(2_000),
                    a(2_100),
                    a(1_999),
                    a(2_600),
                ]],
                untouched,
                true,
            ),
            (
                "a row past the overlap received between overlap rows",
                vec![vec![a(900), a(1_000), a(1_501), a(1_100), a(1_600)]],
                untouched,
                true,
            ),
            (
                "identical rows in the overlap, matched by position",
                vec![vec![a(900), a(1_200), a(1_200), a(950), a(1_200), a(1_600)]],
                untouched,
                true,
            ),
            (
                "no row in the overlap",
                vec![vec![a(900), a(950), a(1_600), a(1_700)]],
                untouched,
                true,
            ),
            (
                // The server lists B before A; the merge returns A first.
                "two contracts in one window",
                vec![
                    vec![a(900), a(1_000), a(999), a(1_600)],
                    vec![b(1_100), b(1_050), b(980), b(2_000)],
                ],
                untouched,
                true,
            ),
            (
                "the second band lacks an overlap row",
                vec![vec![a(900), a(1_200), a(1_600)]],
                |rows| rows.retain(|row| row.ms_of_day != 1_200),
                false,
            ),
            (
                // 1_600 to 950 steps back further than the 500 ms overlap,
                // and the overlap row 1_200 between them shows it.
                "a step-back beyond the overlap",
                vec![vec![a(900), a(1_600), a(1_200), a(950)]],
                untouched,
                false,
            ),
        ];
        for (case, contracts, tamper, stitches) in cases {
            let mut bands: Vec<_> = plan
                .iter()
                .map(|band| {
                    let (start, end) = band_window_ms(band);
                    chain_band(
                        contracts
                            .iter()
                            .rev()
                            .flatten()
                            .filter(|row| (start..=end).contains(&row.ms_of_day))
                            .copied()
                            .collect(),
                    )
                })
                .collect();
            tamper(&mut bands[1].rows);
            let merged = merge_typed_in_order(bands, &plan).unwrap();
            assert_eq!(
                merged.as_ref().map(|ticks| ticks.as_slice()),
                stitches.then(|| contracts.concat()).as_deref(),
                "{case}"
            );
        }
    }

    #[test]
    fn merge_orders_expirations_before_strikes() {
        // Expiration is the leading key column: a lower expiration's
        // high strike precedes a higher expiration's low strike.
        let band1 = chain_band(vec![tick(20260724, 100.0, 'C', 1)]);
        let band2 = chain_band(vec![
            tick(20260710, 200.0, 'C', 2),
            tick(20260724, 50.0, 'C', 3),
        ]);
        let merged = merge_typed_in_order(vec![band1, band2], &[])
            .unwrap()
            .unwrap();
        let expected = [
            tick(20260710, 200.0, 'C', 2),
            tick(20260724, 50.0, 'C', 3),
            tick(20260724, 100.0, 'C', 1),
        ];
        assert_eq!(merged.as_slice(), expected.as_slice());
    }

    #[test]
    fn merge_is_stable_within_a_contract() {
        // Equal keys must keep band order (band k precedes band k+1), and
        // server order within a band: this is what carries each contract's
        // server order without comparing timestamps.
        let band1 = chain_band(vec![
            tick(20260710, 100.0, 'C', 1),
            tick(20260710, 100.0, 'C', 2),
        ]);
        let band2 = chain_band(vec![
            tick(20260710, 100.0, 'C', 3),
            tick(20260710, 100.0, 'C', 4),
        ]);
        let merged = merge_typed_in_order(vec![band1, band2], &[])
            .unwrap()
            .unwrap();
        let ms: Vec<i64> = merged.iter().map(|t| t.ms_of_day).collect();
        assert_eq!(ms, vec![1, 2, 3, 4]);
    }

    #[test]
    fn merge_ranks_seeded_null_keys_last() {
        // Wire-null key cells decode to the parser seeds (0 / 0.0 /
        // '\0'); the merge must rank them where the wire comparator
        // ranked the null cells — after every real value in that column —
        // with band order preserved among equal seeded keys.
        let band1 = chain_band(vec![
            tick(20260710, 100.0, '\0', 3), // C: null right, real exp+strike
            tick(0, 100.0, 'C', 5),         // E: null expiration
        ]);
        let band2 = chain_band(vec![
            tick(20260710, 0.0, 'C', 4),   // D: null strike
            tick(20260710, 100.0, 'C', 1), // A
            tick(20260710, 100.0, 'P', 2), // B
            tick(0, 100.0, 'C', 6),        // F: equal seeded key as E, later band
        ]);
        let merged = merge_typed_in_order(vec![band1, band2], &[])
            .unwrap()
            .unwrap();
        let ms: Vec<i64> = merged.iter().map(|t| t.ms_of_day).collect();
        assert_eq!(ms, vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn merge_without_contract_key_concatenates_in_band_order() {
        // Non-chain tick types (stock / index responses): no contract
        // key, bands already partition trading time — concatenation IS
        // canonical.
        let make = |ms: &[i64]| TypedBand {
            headers: vec!["ms_of_day".to_string(), "price".to_string()],
            rows: ms.iter().map(|&m| FlatTestTick { ms_of_day: m }).collect(),
            root: RootColumn::Unobserved,
        };
        let merged = merge_typed_in_order(vec![make(&[1, 2, 3]), make(&[4, 5])], &[])
            .unwrap()
            .unwrap();
        let ms: Vec<i64> = merged.iter().map(|t| t.ms_of_day).collect();
        assert_eq!(ms, vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn merge_with_constant_key_concatenates_in_band_order() {
        // A single-contract chain-typed pull: the injected trio is
        // constant, so every band is one run and band order (trading
        // time) is the output order — the wire comparator's stable-sort
        // fixpoint.
        let band1 = chain_band(vec![
            tick(20260710, 100.0, 'C', 1),
            tick(20260710, 100.0, 'C', 2),
        ]);
        let band2 = chain_band(vec![tick(20260710, 100.0, 'C', 3)]);
        let merged = merge_typed_in_order(vec![band1, band2], &[])
            .unwrap()
            .unwrap();
        let ms: Vec<i64> = merged.iter().map(|t| t.ms_of_day).collect();
        assert_eq!(ms, vec![1, 2, 3]);
    }

    #[test]
    fn merge_tolerates_empty_bands_and_takes_first_headers() {
        let empty = TypedBand {
            headers: Vec::new(),
            rows: Vec::new(),
            root: RootColumn::Unobserved,
        };
        let band2 = chain_band(vec![tick(20260710, 100.0, 'C', 1)]);
        let merged = merge_typed_in_order(vec![empty, band2], &[])
            .unwrap()
            .unwrap();
        assert_eq!(merged.len(), 1);
        // Presence comes from the first non-empty band schema, exactly
        // as the single-stream path derives it from the merged headers.
        assert!(merged.columns().contains("ms_of_day"));
        assert!(merged.columns().contains("expiration"));
        assert!(merged.columns().contains("strike"));
        assert!(merged.columns().contains("right"));
    }

    #[test]
    fn merge_rejects_band_header_drift() {
        let band1 = chain_band(vec![tick(20260710, 100.0, 'C', 1)]);
        let band2 = TypedBand {
            headers: vec!["something".to_string(), "else".to_string()],
            rows: vec![tick(20260710, 100.0, 'C', 2)],
            root: RootColumn::Unobserved,
        };
        let err = merge_typed_in_order(vec![band1, band2], &[]).unwrap_err();
        assert!(
            matches!(err, Error::Decode { .. }),
            "expected a decode-class schema error, got {err:?}"
        );
    }

    #[test]
    fn merge_broadcasts_the_constant_root_symbol() {
        // Every shardable history endpoint sends one constant root; the
        // merged frame must carry it exactly as the single-stream
        // `response_symbol` pass does.
        let band1 = rooted_band(
            vec![tick(20260710, 100.0, 'C', 1)],
            RootColumn::Uniform(Some("SPXW".into())),
        );
        let band2 = rooted_band(
            vec![tick(20260710, 200.0, 'C', 2)],
            RootColumn::Uniform(Some("SPXW".into())),
        );
        let merged = merge_typed_in_order(vec![band1, band2], &[])
            .unwrap()
            .unwrap();
        assert_eq!(merged.columns().symbol(), Some("SPXW"));
        assert_eq!(merged.columns().symbols(), None);
    }

    #[test]
    fn merge_gathers_varying_root_symbols_in_merged_row_order() {
        // Divergent root cells fall back to per-row symbols — permuted by
        // the same run descriptors as the rows, so each row keeps its own
        // value. Band 2's row sorts FIRST (lower strike), so its symbol
        // must lead.
        let band1 = rooted_band(
            vec![tick(20260710, 200.0, 'C', 1)],
            RootColumn::Uniform(Some("AAA".into())),
        );
        let band2 = rooted_band(
            vec![tick(20260710, 100.0, 'C', 2)],
            RootColumn::Uniform(Some("BBB".into())),
        );
        let merged = merge_typed_in_order(vec![band1, band2], &[])
            .unwrap()
            .unwrap();
        assert_eq!(merged.columns().symbol(), None);
        let symbols: Vec<&str> = merged
            .columns()
            .symbols()
            .expect("varying root must attach per-row symbols")
            .iter()
            .map(AsRef::as_ref)
            .collect();
        assert_eq!(symbols, vec!["BBB", "AAA"]);
    }

    #[test]
    fn merge_fills_empty_string_for_non_text_root_cells_when_varying() {
        // A per-row fold carries `None` for non-Text/null cells; the
        // emitted per-row symbol is "" for those rows, matching
        // `response_symbol`.
        let band = rooted_band(
            vec![tick(20260710, 100.0, 'C', 1), tick(20260710, 100.0, 'C', 2)],
            RootColumn::PerRow(vec![Some("SPXW".into()), None]),
        );
        let merged = merge_typed_in_order(vec![band], &[]).unwrap().unwrap();
        let symbols: Vec<&str> = merged
            .columns()
            .symbols()
            .expect("per-row root must attach per-row symbols")
            .iter()
            .map(AsRef::as_ref)
            .collect();
        assert_eq!(symbols, vec!["SPXW", ""]);
    }

    #[test]
    fn merge_root_classification_edge_shapes_match_response_symbol() {
        // All-null root cells → no symbol (Absent).
        let band = rooted_band(
            vec![tick(20260710, 100.0, 'C', 1)],
            RootColumn::Uniform(None),
        );
        let merged = merge_typed_in_order(vec![band], &[]).unwrap().unwrap();
        assert_eq!(merged.columns().symbol(), None);
        assert_eq!(merged.columns().symbols(), None);

        // Root header present but zero rows in every band → Constant("")
        // so the column set stays keyed on the header.
        let merged = merge_typed_in_order(vec![rooted_band(vec![], RootColumn::Unobserved)], &[])
            .unwrap()
            .unwrap();
        assert_eq!(merged.columns().symbol(), Some(""));

        // No root header at all → Absent, whatever the fold says.
        let band = chain_band(vec![tick(20260710, 100.0, 'C', 1)]);
        let merged = merge_typed_in_order(vec![band], &[]).unwrap().unwrap();
        assert_eq!(merged.columns().symbol(), None);
    }

    #[test]
    fn root_column_fold_materializes_per_row_only_on_divergence() {
        // Uniform chunks fold to one value...
        let mut root = RootColumn::Unobserved;
        root.observe_chunk(0, [Some("SPXW"), Some("SPXW")].into_iter());
        root.observe_chunk(2, [Some("SPXW")].into_iter());
        assert_eq!(root, RootColumn::Uniform(Some("SPXW".into())));

        // ...and the first divergent chunk expands the uniform prefix so
        // per-row values stay row-aligned.
        root.observe_chunk(3, [Some("QQQ"), None].into_iter());
        assert_eq!(
            root,
            RootColumn::PerRow(vec![
                Some("SPXW".into()),
                Some("SPXW".into()),
                Some("SPXW".into()),
                Some("QQQ".into()),
                None,
            ])
        );

        // An internally-varying first chunk materializes immediately.
        let mut root = RootColumn::Unobserved;
        root.observe_chunk(0, [Some("A"), Some("B")].into_iter());
        assert_eq!(
            root,
            RootColumn::PerRow(vec![Some("A".into()), Some("B".into())])
        );

        // Non-Text cells fold as `None` without breaking constancy.
        let mut root = RootColumn::Unobserved;
        root.observe_chunk(0, [None, None].into_iter());
        root.observe_chunk(2, [None].into_iter());
        assert_eq!(root, RootColumn::Uniform(None));
    }

    #[test]
    fn generated_chain_sort_key_covers_contract_id_types() {
        // Pin the codegen: a `contract_id = true` tick yields the ranked
        // key of its injected trio; a non-chain tick yields `None` (the
        // concat path).
        let trade = crate::TradeTick {
            ms_of_day: 1,
            sequence: 0,
            ext_condition1: 0,
            has_ext_condition1: true,
            ext_condition2: 0,
            has_ext_condition2: true,
            ext_condition3: 0,
            has_ext_condition3: true,
            ext_condition4: 0,
            has_ext_condition4: true,
            condition: 0,
            has_condition: true,
            size: 0,
            exchange: 0,
            has_exchange: true,
            price: 0.0,
            condition_flags: 0,
            price_flags: 0,
            volume_type: 0,
            records_back: 0,
            date: 20260710,
            expiration: 20260717,
            strike: 6000.0,
            right: 'P',
        };
        assert_eq!(
            trade.chain_sort_key(),
            Some(ChainKey::new(20260717, 6000.0, 'P'))
        );
        let day = crate::tdbe::types::tick::CalendarDay {
            date: 20260710,
            open_time: 0,
            close_time: 0,
            status: crate::tdbe::CalendarStatus::Open,
        };
        assert_eq!(day.chain_sort_key(), None);
    }

    // ── shard join: empty-band (NotFound) folding ──

    fn not_found() -> Error {
        Error::Grpc {
            kind: GrpcStatusKind::NotFound,
            message: "No data found for your request".into(),
            retry_after: None,
            http_status_code: None,
        }
    }

    #[tokio::test]
    async fn join_folds_not_found_shard_to_empty() {
        // Bands partition the query; one band can be empty (the server
        // answers NotFound) while the union has data. The empty band
        // must contribute zero rows, not fail the pull.
        let with_data = chain_band(vec![tick(20260710, 100.0, 'C', 1)]);
        let tasks = vec![
            spawn_shard(async move { (true, Ok(with_data)) }),
            spawn_shard(async move { (false, Err::<TypedBand<ChainTestTick>, _>(not_found())) }),
        ];
        let bands = join_shards(tasks).await.expect("sibling band has data");
        // The empty band keeps its place, so each band still lines up with
        // its plan band, which the seam stitch pairs bands by.
        assert_eq!(bands.len(), 2);
        let merged = merge_typed_in_order(bands, &[]).unwrap().unwrap();
        assert_eq!(merged.as_slice(), &[tick(20260710, 100.0, 'C', 1)]);
    }

    #[tokio::test]
    async fn join_propagates_not_found_when_every_shard_is_empty() {
        // All bands empty means the whole query is empty: surface the
        // same NotFound a single stream returns for it.
        let tasks = vec![
            spawn_shard(async move { (false, Err::<TypedBand<ChainTestTick>, _>(not_found())) }),
            spawn_shard(async move { (false, Err::<TypedBand<ChainTestTick>, _>(not_found())) }),
        ];
        let err = join_shards(tasks).await.unwrap_err();
        assert!(
            matches!(
                err,
                Error::Grpc {
                    kind: GrpcStatusKind::NotFound,
                    ..
                }
            ),
            "expected NotFound, got {err:?}"
        );
    }

    #[tokio::test]
    async fn join_all_empty_including_zero_row_shard_is_not_found() {
        // A NotFound band folds to empty; a sibling that opens but yields
        // zero rows is also empty. The union is empty, so surface NotFound
        // rather than a spurious empty frame.
        let empty = chain_band(vec![]);
        let tasks = vec![
            spawn_shard(async move { (false, Err::<TypedBand<ChainTestTick>, _>(not_found())) }),
            spawn_shard(async move { (false, Ok(empty)) }),
        ];
        let err = join_shards(tasks).await.unwrap_err();
        assert!(
            matches!(
                err,
                Error::Grpc {
                    kind: GrpcStatusKind::NotFound,
                    ..
                }
            ),
            "expected NotFound, got {err:?}"
        );
    }

    #[tokio::test]
    async fn join_propagates_real_errors_unchanged() {
        // Only the empty-band status folds; any other error fails the
        // pull even when a sibling shard has data.
        let with_data = chain_band(vec![tick(20260710, 100.0, 'C', 1)]);
        let tasks = vec![
            spawn_shard(async move { (true, Ok(with_data)) }),
            spawn_shard(async move {
                (
                    false,
                    Err::<TypedBand<ChainTestTick>, _>(Error::Grpc {
                        kind: GrpcStatusKind::PermissionDenied,
                        message: String::new(),
                        retry_after: None,
                        http_status_code: None,
                    }),
                )
            }),
        ];
        let err = join_shards(tasks).await.unwrap_err();
        assert!(
            matches!(
                err,
                Error::Grpc {
                    kind: GrpcStatusKind::PermissionDenied,
                    ..
                }
            ),
            "expected PermissionDenied, got {err:?}"
        );
    }

    #[tokio::test]
    async fn join_refuses_to_fold_a_band_that_produced_rows_then_not_found() {
        // A band that parsed rows and then terminated NotFound proved
        // data exists in its window; folding it to empty would silently
        // drop those rows from the merged result. It must fail the pull
        // like any other failed band — the same refusal the streaming
        // join applies to a delivered band.
        let with_data = chain_band(vec![tick(20260710, 100.0, 'C', 1)]);
        let tasks = vec![
            spawn_shard(async move { (true, Ok(with_data)) }),
            spawn_shard(async move { (true, Err::<TypedBand<ChainTestTick>, _>(not_found())) }),
        ];
        let err = join_shards(tasks).await.unwrap_err();
        assert!(
            matches!(
                err,
                Error::Grpc {
                    kind: GrpcStatusKind::NotFound,
                    ..
                }
            ),
            "the produced band's NotFound must surface as a failure, got {err:?}"
        );
    }

    // ── streaming shard join: concurrent forward, abort, NotFound ──

    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Sets its flag on drop — stands in for the in-flight state a band
    /// future owns (`ServerStreaming`, semaphore permit): if the join
    /// drops the future, the "stream" was aborted.
    struct AbortFlag(Arc<AtomicBool>);

    impl Drop for AbortFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    /// A band future that never completes until dropped.
    fn pending_band(aborted: Arc<AtomicBool>) -> ShardStreamFuture<'static> {
        Box::pin(async move {
            let _guard = AbortFlag(aborted);
            std::future::pending::<(bool, Result<(), Error>)>().await
        })
    }

    /// Positional stand-in bands for the driver tests: `bands[i]` is the
    /// window of `shards[i]`, one synthetic day per band.
    fn test_bands(n: usize) -> Vec<ShardBand> {
        (0..n)
            .map(|i| ShardBand::Date {
                start_date: format!("2024010{}", i + 1),
                end_date: format!("2024010{}", i + 1),
                right: None,
            })
            .collect()
    }

    /// A band future that resolves an error after yielding once.
    fn failing_band(err: Error) -> ShardStreamFuture<'static> {
        failing_band_delivered(err, false)
    }

    /// [`failing_band`] with an explicit delivered flag — a band that
    /// handed chunks to the handler before failing.
    fn failing_band_delivered(err: Error, delivered: bool) -> ShardStreamFuture<'static> {
        Box::pin(async move {
            tokio::task::yield_now().await;
            (delivered, Err(err))
        })
    }

    /// A band future shaped like the macro's shard body: acquire an own
    /// permit, then hand each chunk to the shared handler under its lock,
    /// yielding between chunks so sibling bands interleave.
    fn chunk_band(
        semaphore: Arc<tokio::sync::Semaphore>,
        handler: Arc<Mutex<Vec<u32>>>,
        chunks: Vec<Vec<u32>>,
    ) -> ShardStreamFuture<'static> {
        Box::pin(async move {
            let _permit = match semaphore.acquire().await {
                Ok(permit) => permit,
                Err(_) => {
                    return (
                        false,
                        Err(Error::config_internal("request semaphore closed")),
                    );
                }
            };
            let mut delivered = false;
            for chunk in chunks {
                tokio::task::yield_now().await;
                let mut h = handler.lock().unwrap();
                delivered |= !chunk.is_empty();
                h.extend(chunk);
            }
            (delivered, Ok(()))
        })
    }

    #[tokio::test]
    async fn streaming_join_delivers_every_chunk_exactly_once() {
        // Three bands partition the logical stream; the union of their
        // chunks must equal the single-stream row set — every row once,
        // arrival order across bands unconstrained.
        let semaphore = Arc::new(tokio::sync::Semaphore::new(4));
        let handler = Arc::new(Mutex::new(Vec::new()));
        let shards = vec![
            chunk_band(
                Arc::clone(&semaphore),
                Arc::clone(&handler),
                vec![vec![1, 2], vec![3]],
            ),
            chunk_band(Arc::clone(&semaphore), Arc::clone(&handler), vec![vec![4]]),
            chunk_band(
                Arc::clone(&semaphore),
                Arc::clone(&handler),
                vec![vec![5], vec![6, 7]],
            ),
        ];
        join_streaming_shards(&test_bands(3), shards)
            .await
            .expect("all bands ok");
        let mut rows = std::mem::take(&mut *handler.lock().unwrap());
        rows.sort_unstable();
        assert_eq!(rows, vec![1, 2, 3, 4, 5, 6, 7]);
    }

    #[tokio::test]
    async fn streaming_join_serializes_through_a_one_permit_pool() {
        // The joining driver holds no permit; each band takes its own.
        // At pool size 1 the bands must serialize and complete rather
        // than deadlock.
        let semaphore = Arc::new(tokio::sync::Semaphore::new(1));
        let handler = Arc::new(Mutex::new(Vec::new()));
        let shards = (0..3u32)
            .map(|band| {
                chunk_band(
                    Arc::clone(&semaphore),
                    Arc::clone(&handler),
                    vec![vec![band]],
                )
            })
            .collect();
        join_streaming_shards(&test_bands(3), shards)
            .await
            .expect("bands serialize");
        assert_eq!(handler.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn streaming_join_band_failure_drains_siblings_then_reports_partial() {
        // A terminal band failure must NOT cancel the siblings: they
        // drain to completion (every one of their chunks reaches the
        // handler), and the error then names exactly the failed band's
        // window so the caller can re-pull that slice.
        let semaphore = Arc::new(tokio::sync::Semaphore::new(4));
        let handler = Arc::new(Mutex::new(Vec::new()));
        let bands = test_bands(2);
        let shards = vec![
            chunk_band(
                Arc::clone(&semaphore),
                Arc::clone(&handler),
                vec![vec![1, 2], vec![3], vec![4, 5]],
            ),
            failing_band(Error::Grpc {
                kind: GrpcStatusKind::PermissionDenied,
                message: String::new(),
                retry_after: None,
                http_status_code: None,
            }),
        ];
        let err = join_streaming_shards(&bands, shards).await.unwrap_err();
        let Error::PartialShardFetch { failed } = err else {
            panic!("expected PartialShardFetch, got {err:?}");
        };
        assert_eq!(failed, vec![bands[1].clone()], "failed window named");
        let mut rows = std::mem::take(&mut *handler.lock().unwrap());
        rows.sort_unstable();
        assert_eq!(
            rows,
            vec![1, 2, 3, 4, 5],
            "the surviving band must drain every chunk despite the sibling failure"
        );
    }

    #[tokio::test]
    async fn streaming_join_wholesale_failure_surfaces_underlying_error() {
        // When NO chunk reached the handler, the pull failed wholesale:
        // surface the failed band's own error unchanged (like a single
        // stream), not a "partial" fetch that delivered nothing.
        let bands = test_bands(2);
        let shards = vec![
            Box::pin(async move { (false, Ok(())) }) as ShardStreamFuture<'static>,
            failing_band(Error::Grpc {
                kind: GrpcStatusKind::PermissionDenied,
                message: String::new(),
                retry_after: None,
                http_status_code: None,
            }),
        ];
        let err = join_streaming_shards(&bands, shards).await.unwrap_err();
        assert!(
            matches!(
                err,
                Error::Grpc {
                    kind: GrpcStatusKind::PermissionDenied,
                    ..
                }
            ),
            "expected the underlying PermissionDenied, got {err:?}"
        );
    }

    #[tokio::test]
    async fn streaming_join_partial_counts_the_failed_bands_own_delivery() {
        // A band that delivered a chunk prefix and then failed is itself
        // the proof the fetch was partial: even with every sibling
        // empty, the caller holds rows and must learn the failed
        // window rather than receive a bare error.
        let bands = test_bands(2);
        let shards = vec![
            Box::pin(async move { (false, Ok(())) }) as ShardStreamFuture<'static>,
            failing_band_delivered(
                Error::Grpc {
                    kind: GrpcStatusKind::Unavailable,
                    message: String::new(),
                    retry_after: None,
                    http_status_code: None,
                },
                true,
            ),
        ];
        let err = join_streaming_shards(&bands, shards).await.unwrap_err();
        let Error::PartialShardFetch { failed } = err else {
            panic!("expected PartialShardFetch, got {err:?}");
        };
        assert_eq!(failed, vec![bands[1].clone()]);
    }

    #[tokio::test]
    async fn streaming_join_names_every_failed_band_in_band_order() {
        // Multiple failed bands: all their windows are listed, in band
        // order regardless of completion order.
        let semaphore = Arc::new(tokio::sync::Semaphore::new(4));
        let handler = Arc::new(Mutex::new(Vec::new()));
        let bands = test_bands(3);
        let unavailable = || Error::Grpc {
            kind: GrpcStatusKind::Unavailable,
            message: String::new(),
            retry_after: None,
            http_status_code: None,
        };
        let shards = vec![
            failing_band(unavailable()),
            chunk_band(
                Arc::clone(&semaphore),
                Arc::clone(&handler),
                vec![vec![1], vec![2]],
            ),
            failing_band(unavailable()),
        ];
        let err = join_streaming_shards(&bands, shards).await.unwrap_err();
        let Error::PartialShardFetch { failed } = err else {
            panic!("expected PartialShardFetch, got {err:?}");
        };
        assert_eq!(failed, vec![bands[0].clone(), bands[2].clone()]);
    }

    #[tokio::test]
    async fn streaming_join_folds_not_found_band_to_zero_chunks() {
        // Bands partition the query; one band can be empty (NotFound)
        // while the union has data. The empty band contributes nothing
        // and must not fail the pull.
        let semaphore = Arc::new(tokio::sync::Semaphore::new(4));
        let handler = Arc::new(Mutex::new(Vec::new()));
        let shards = vec![
            chunk_band(
                Arc::clone(&semaphore),
                Arc::clone(&handler),
                vec![vec![1, 2]],
            ),
            Box::pin(async move { (false, Err(not_found())) }) as ShardStreamFuture<'static>,
        ];
        join_streaming_shards(&test_bands(2), shards)
            .await
            .expect("sibling band has data");
        assert_eq!(*handler.lock().unwrap(), vec![1, 2]);
    }

    #[tokio::test]
    async fn streaming_join_all_empty_bands_propagate_not_found() {
        // All bands empty — NotFound-folded, or completed without
        // delivering a chunk — means the whole query is empty: surface
        // the same NotFound a single stream returns for it.
        let shards = vec![
            Box::pin(async move { (false, Err(not_found())) }) as ShardStreamFuture<'static>,
            Box::pin(async move { (false, Ok(())) }) as ShardStreamFuture<'static>,
        ];
        let err = join_streaming_shards(&test_bands(2), shards)
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::Grpc {
                    kind: GrpcStatusKind::NotFound,
                    ..
                }
            ),
            "expected NotFound, got {err:?}"
        );
    }

    #[tokio::test]
    async fn dropping_the_streaming_join_aborts_in_flight_bands() {
        // The deadline contract: `run_with_optional_deadline` cancels by
        // dropping the in-flight future, so dropping the join future must
        // drop (abort) every band stream. This is also what bounds the
        // sibling drain after a band failure — the deadline still cuts
        // everything off at once.
        let aborted = Arc::new(AtomicBool::new(false));
        let bands = test_bands(1);
        let mut fut = Box::pin(join_streaming_shards(
            &bands,
            vec![pending_band(Arc::clone(&aborted))],
        ));
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        assert!(std::future::Future::poll(fut.as_mut(), &mut cx).is_pending());
        assert!(!aborted.load(Ordering::Relaxed), "band is in flight");
        drop(fut);
        assert!(
            aborted.load(Ordering::Relaxed),
            "dropping the join must abort the in-flight band"
        );
    }

    // ── wire-field projection ──

    #[test]
    fn wire_param_projection_covers_both_proto_spellings() {
        let plain = "20240101".to_string();
        assert_eq!(opt_wire_str(&plain), Some("20240101".to_string()));
        assert_eq!(opt_wire_str(&String::new()), None);
        let optional: Option<String> = Some("09:30:00".into());
        assert_eq!(opt_wire_str(&optional), Some("09:30:00".to_string()));
        assert_eq!(opt_wire_str(&Option::<String>::None), None);
        let multi = vec!["AAPL".to_string(), "MSFT".to_string()];
        assert_eq!(opt_wire_str(&multi), None);

        let mut plain_dst = String::new();
        set_wire_str(&mut plain_dst, "20240102");
        assert_eq!(plain_dst, "20240102");
        let mut opt_dst: Option<String> = None;
        set_wire_str(&mut opt_dst, "10:00:00.000");
        assert_eq!(opt_dst.as_deref(), Some("10:00:00.000"));
    }
}
