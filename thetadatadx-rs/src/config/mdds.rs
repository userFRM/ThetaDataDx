//! Market-data (gRPC) sub-configuration.
//!
//! Holds the per-channel gRPC tuning for the market-data transport:
//! message-size ceiling, keepalive cadence, HTTP/2 flow-control
//! windows, connect/request deadlines, the buffered-response warn
//! threshold, and the concurrent-request pool size
//! ([`MarketDataConfig::max_concurrent_requests`]). The server enforces
//! the account's real concurrent-request allowance; the pool size only
//! decides how many requests this client keeps in flight.
//!
//! See `docs-site/docs/configuration.md` for the per-binding setter
//! samples.

/// Default market-data silence limit in seconds (45 min).
///
/// The floor the request-limit resolver applies when the configured
/// `request_timeout_secs` is `0`: a `0` there would disable the gRPC hang
/// guard for every request without its own deadline, so a live-but-silent
/// server could hang the client forever. The per-call
/// `with_deadline(Duration::ZERO)` opt-out is a separate, explicit path and is
/// unaffected by this floor.
pub(crate) const DEFAULT_REQUEST_TIMEOUT_SECS: u64 = 2700;

/// Policy for automatic sharding of large history pulls — the buffered
/// `.await` on a history builder and the chunk-streaming `.stream*`
/// calls alike.
///
/// The fan-out is opt-in: `Off` is the default, and `Auto` turns it on.
/// How a pull can be split depends on what the server accepts, so a
/// server change can break a split before this SDK can follow it.
///
/// Under `Auto` the SDK splits a large history pull into sub-requests
/// and runs them across the channel pool: equal date bands of whole days,
/// or, on the buffered path, equal time bands of one day of ticks, both
/// cut from the request's own shape, or, for a one-day bar or quote-tick
/// chain over every expiration, one request per expiration after a list
/// of the day's contracts. A one-day option chain over both rights splits
/// into its calls and its puts first.
///
/// The buffered path merges the results into exactly the rows the
/// single stream would have returned. Time bands overlap by a few
/// seconds: rows arrive in the order the server received them, their
/// millisecond timestamps can step back in that order, and a quote
/// carries no sequence number, so the rows both neighbouring bands return
/// anchor each seam, and a seam that does not check out sends the query
/// again as one request. Row order: single-contract, stock, and index
/// pulls keep the exact single-stream order; option-chain pulls come back
/// grouped by `(expiration, strike, right)` ascending, calls before puts,
/// each contract's rows in the server's order: a deterministic canonical
/// order, because the server enumerates chain contracts in an internal
/// order no client can reproduce.
///
/// The streaming path forwards each band's chunks to the handler as
/// they arrive, with no merge and no materialize, so it reaches the full
/// fan-out throughput, and for the same reason never cuts a day by time:
/// it has no later band to stitch a seam against. Every chunk is
/// delivered exactly once, but chunks from different bands interleave in
/// arrival order rather than the single stream's order; each band's own
/// chunks stay in the server's order. Use the buffered path (which
/// merges) or `Off` when a single-stream order matters.
///
/// Small pulls and non-history endpoints are never sharded, so `Auto`
/// leaves them byte-identical to `Off`.
///
/// `Off` disables the fan-out entirely: every query runs as today's
/// single stream, in the server's own row and chunk order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum BulkFetchPolicy {
    /// Shard large history pulls across the concurrent-request budget.
    Auto,
    /// Always issue a single stream per query (default).
    #[default]
    Off,
}

impl BulkFetchPolicy {
    /// Canonical lowercase string for this policy, matching the
    /// cross-binding encoding.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Off => "off",
        }
    }

    /// Parse the cross-binding string encoding (case-insensitive).
    /// Returns `None` for unrecognised input.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "off" => Some(Self::Off),
            _ => None,
        }
    }
}

/// Market-data client tuning.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct MarketDataConfig {
    /// Market-data hostname (v3 path).
    ///
    /// Set through [`DirectConfig::set_market_data_host`] so the write is
    /// recorded as an explicit override that survives environment
    /// selection; read through [`DirectConfig::market_data_host`]. The field
    /// is crate-private so the only way to point the market-data channel at a
    /// host is the tracked setter — there is no untracked direct-write path
    /// for environment selection to second-guess.
    ///
    /// [`DirectConfig::set_market_data_host`]: crate::config::DirectConfig::set_market_data_host
    /// [`DirectConfig::market_data_host`]: crate::config::DirectConfig::market_data_host
    pub(crate) host: String,

    /// Market-data port (443 for TLS in production).
    pub port: u16,

    /// Whether to use TLS for the market-data connection.
    /// Always `true` in production (standard gRPC-over-TLS on port 443).
    pub tls: bool,

    /// Max inbound gRPC message size, in bytes.
    ///
    /// Caps the size of a single inbound gRPC message. Default
    /// `4 * 1024 * 1024` (4 MiB); validation bounds it to `[1 B, 64 MiB]`.
    pub max_message_size: usize,

    /// gRPC keepalive interval in seconds (`keepAliveTime(30, SECONDS)`).
    ///
    /// Sets the HTTP/2 keepalive PING cadence on every market-data channel.
    pub keepalive_secs: u64,

    /// gRPC keepalive timeout in seconds (`keepAliveTimeout(10, SECONDS)`).
    ///
    /// How long an unanswered keepalive PING is tolerated before the
    /// connection is declared dead and recycled.
    pub keepalive_timeout_secs: u64,

    /// gRPC flow control: initial stream window size in KB.
    ///
    /// Sets the per-stream HTTP/2 flow-control window on every market-data
    /// channel. Default 8192 KB (8 MiB) — well above the 64 KiB HTTP/2 spec
    /// window, which throttles bulk pulls; validation clamps to
    /// `[64, 2_097_151]`.
    pub stream_window_size_kb: usize,

    /// gRPC flow control: initial connection window size in KB.
    ///
    /// Sets the connection-level HTTP/2 flow-control window on every
    /// market-data channel. Default 16384 KB (16 MiB); validation clamps to
    /// `[64, 2_097_151]`. Increase for high-throughput bulk queries.
    pub connection_window_size_kb: usize,

    /// TCP connect timeout for the market-data channel, in seconds.
    ///
    /// Bounds the time the transport will spend establishing a TCP +
    /// TLS handshake before failing fast. Default `10s` matches the upper
    /// bound observed on the wire; production deployments behind NAT / VPN
    /// can raise this to absorb slow handshakes without altering keepalive
    /// cadence.
    pub connect_timeout_secs: u64,

    /// How long a market-data (gRPC) request may wait on a silent server,
    /// in seconds: for the response to start, and then for each next
    /// message.
    ///
    /// A request without its own deadline has no limit on its total
    /// length, since the server prepares a large response before its
    /// first byte and then streams it for as long as it takes. A server
    /// that holds the HTTP/2 stream open while sending nothing would
    /// otherwise hang the request indefinitely: the gRPC keepalive PING
    /// only detects a fully dead peer, not a live-but-silent one. Past
    /// this limit the attempt fails as a `DeadlineExceeded` stall, which
    /// the retry policy treats as transient.
    ///
    /// Configuring `0` here does **not** disable the guard: the request-
    /// limit resolver every market-data request routes through floors a `0`
    /// to the production default (`2700s`), regardless of whether the config
    /// was validated. Opt a single request out with the per-call escape
    /// hatch instead.
    ///
    /// Per-call control overrides this: `with_deadline(Duration)` bounds
    /// the whole request instead, and `with_deadline(Duration::ZERO)`
    /// lifts every limit for that request.
    ///
    /// Default `2700s` (45 min): the server prepares a large response
    /// before its first row, which on a one-day chain of one-second bars
    /// can take longer than five minutes, and a wedged stream still fails.
    pub request_timeout_secs: u64,

    /// Estimated-bytes threshold above which the buffered `.await`
    /// path on a `parsed_endpoint!` builder emits a single
    /// `tracing::warn!` event suggesting `.stream(handler)` for the
    /// workload.
    ///
    /// The buffered path materializes the full response as
    /// `Ticks<Tick>` before returning; the streaming path drops each
    /// chunk after the user callback consumes it. When
    /// `row_count * size_of::<Tick>() > threshold`, the SDK logs an
    /// `endpoint = ..., row_count = ..., bytes_est = ...` warn once
    /// at the end of the buffered collect — enough signal for an
    /// operator running `RUST_LOG=warn` to notice that this workload
    /// is on the wrong API, with zero impact on the value returned
    /// to the caller.
    ///
    /// Default `100 * 1024 * 1024` (100 MiB) — catches bulk pulls
    /// (multi-million-row option chains, multi-day backfills) while
    /// staying silent on ad-hoc single-day queries.
    ///
    /// Set to `0` to disable the warn entirely. `usize::MAX`
    /// effectively disables it too (no realistic response reaches
    /// that size).
    pub warn_on_buffered_threshold_bytes: usize,

    /// Automatic bulk-fetch sharding policy for history pulls — buffered
    /// `.await` and chunk-streaming `.stream*` alike.
    ///
    /// See [`BulkFetchPolicy`]. Default [`BulkFetchPolicy::Off`].
    /// [`BulkFetchPolicy::Auto`] splits large history pulls into
    /// concurrent sub-requests across the channel pool. Buffered
    /// pulls merge the shards back into exactly the rows of the
    /// single-stream response — single-contract, stock, and index pulls
    /// in the exact single-stream order, option-chain pulls in a
    /// deterministic canonical order (`(expiration, strike, right)`
    /// ascending, calls before puts, each contract's rows in the server's
    /// order). Streaming pulls never cut a day by time and forward each
    /// band's chunks to the handler as they arrive: exactly-once
    /// delivery, but chunks from different bands interleave in arrival
    /// order rather than the single stream's order.
    /// [`BulkFetchPolicy::Off`] keeps every query on a single stream, in
    /// the server's own row and chunk order.
    pub bulk_fetch: BulkFetchPolicy,

    /// Upper bound on concurrent sub-requests per sharded bulk fetch.
    ///
    /// `None` (default) uses the full concurrent-request budget (the
    /// channel-pool size resolved from
    /// [`Self::max_concurrent_requests`]). An explicit value is clamped
    /// to `[1, pool_size]` when a plan is built, so a sharded query can
    /// never hold more in-flight requests than the pool carries.
    /// Validation floors an explicit `0` to `1`.
    pub shard_concurrency: Option<u32>,

    /// Concurrent in-flight market-data requests: the size of the gRPC
    /// channel pool and of the request semaphore that admits requests
    /// onto it, resolved at connect time.
    ///
    /// `None` (default) sizes the pool to the account's subscription
    /// tier from the auth response — the tier's base allowance (Free 1 /
    /// Value 2 / Standard 4 / Pro 8). `Some(n)` uses `n` verbatim with
    /// no client-side cap: the allowance is enforced server-side, so an
    /// account boosted above its base tier (e.g. 32 concurrent) sets
    /// `Some(32)` and actually runs 32 wide. Requests past the server's
    /// allowance are rejected as `ResourceExhausted` and retried with
    /// backoff before surfacing an error. Validation floors an explicit
    /// `0` to `1`.
    pub max_concurrent_requests: Option<u32>,
}

impl MarketDataConfig {
    /// Upper ceiling for [`Self::max_message_size`], in megabytes.
    ///
    /// The inbound message size is a pre-allocated decode budget, so an
    /// out-of-range value is a footgun in both directions: an absurd value
    /// commits the channel to a buffer far beyond any legitimate response, and
    /// the MB→byte conversion (`mb * 1024 * 1024`) overflows `usize` for the
    /// largest inputs. The production default is 4 MB; 64 MB leaves generous
    /// headroom for the largest bulk market-data chunk while keeping the budget
    /// bounded. This is the ceiling the byte-denominated
    /// [`crate::config::DirectConfig::validate`] check enforces.
    pub(crate) const MAX_MESSAGE_SIZE_MB: usize = 64;

    /// Allowed range (secs) for [`Self::connect_timeout_secs`]: a `0`
    /// timeout fails every connect instantly; capped at five minutes.
    pub(crate) const CONNECT_TIMEOUT_SECS: std::ops::RangeInclusive<u64> = 1..=300;

    /// Market-data hostname.
    ///
    /// Read accessor for the crate-private [`Self::host`] field. The host is
    /// written through [`DirectConfig::set_market_data_host`] so a
    /// caller-supplied value is recorded as a tracked override; this getter
    /// is the supported way to read it back (including from the SDK
    /// bindings, which snapshot a [`MarketDataConfig`]).
    ///
    /// [`DirectConfig::set_market_data_host`]: crate::config::DirectConfig::set_market_data_host
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Production defaults.
    #[must_use]
    pub fn production_defaults() -> Self {
        Self {
            host: "mdds-01.thetadata.us".to_string(),
            port: 443,
            tls: true,
            max_message_size: 4 * 1024 * 1024,
            keepalive_secs: 30,
            keepalive_timeout_secs: 10,
            stream_window_size_kb: 8_192,
            connection_window_size_kb: 16_384,
            connect_timeout_secs: 10,
            // 45 min — bounds a server that holds the stream open while
            // sending no chunks (h2 keepalive only catches a fully dead
            // peer), with room for the long prepare of a one-second bar
            // chain; `with_deadline(Duration::ZERO)` opts a single
            // request out.
            request_timeout_secs: DEFAULT_REQUEST_TIMEOUT_SECS,
            // 100 MiB — empirically catches bulk pulls (multi-million
            // row option-chain or multi-day backfill responses) while
            // staying silent on ad-hoc single-day quote / OHLC pulls
            // that fit in a single h2 frame. Issue #576 sets the
            // operator-visible "you are on the wrong API for this
            // workload" signal at this boundary.
            warn_on_buffered_threshold_bytes: 100 * 1024 * 1024,
            bulk_fetch: BulkFetchPolicy::Off,
            // None = the full `max_concurrent_requests` budget.
            shard_concurrency: None,
            // None = size the pool to the account's subscription tier at
            // connect time; boosted accounts set an explicit value.
            max_concurrent_requests: None,
        }
    }
}

impl Default for MarketDataConfig {
    fn default() -> Self {
        Self::production_defaults()
    }
}
