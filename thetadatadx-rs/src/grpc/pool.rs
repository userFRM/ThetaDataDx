//! Least-loaded pool of [`Channel`] handles.
//!
//! A single HTTP/2 connection multiplexes many concurrent streams, but
//! every connection carries exactly one connection-level flow-control
//! window and `MAX_CONCURRENT_STREAMS` is finite. [`ChannelPool`] keeps
//! `N` parallel channels — one HTTP/2 connection each — and hands them
//! out via [`ChannelPool::next`], picking the channel with the fewest
//! in-flight streams. Spreading concurrent work across several
//! connections gives each its own flow-control window and stream
//! budget, so a saturated stream count on one connection does not
//! throttle the others the way a single multiplexed connection would.
//!
//! The pool is `Arc`-clone-cheap and `Send + Sync`; callers can clone
//! it freely across tasks. Each [`ChannelPool::next`] returns a lease
//! into the pool — the underlying [`Channel`] is owned by the pool as
//! an `Arc<Channel>` and lives as long as the pool does.
//!
//! # Reconnect, in place
//!
//! When an RPC dispatched through a pool channel observes
//! [`super::ChannelError::ConnectionClosed`], the channel replaces the
//! dead HTTP/2 connection on the next dispatch.
//! The pool slot does NOT get marked dead, replaced, or skipped — the
//! same `Arc<Channel>` handle the picker returned remains valid.

use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use tokio::sync::Semaphore;

use super::channel::{Channel, InFlightToken};

/// Least-loaded pool of pre-opened [`Channel`]s.
#[derive(Clone)]
pub struct ChannelPool {
    inner: Arc<PoolInner>,
}

/// Pause after a failed dial of a pool that is still opening its channels.
/// The vendor blocks an address that connects too often, for up to an hour.
const REOPEN_PAUSE: Duration = Duration::from_secs(30);

struct PoolInner {
    /// A slot per channel, filled in order as the channels connect.
    channels: Vec<OnceLock<Arc<Channel>>>,
    /// Round-robin cursor for tie-breaking. Wraps at `usize::MAX` —
    /// the modulo by `channels.len()` makes the wraparound transparent
    /// to callers.
    ///
    /// Seeded with a per-process random offset (see [`seeded_cursor`])
    /// rather than `0`: with a zero seed, every freshly-started
    /// process pins its first RPC to channel index 0 — i.e. the same
    /// upstream connection across an entire fleet restarting after an
    /// outage. The random offset spreads first-RPC fan-out across the
    /// channel set immediately.
    cursor: AtomicUsize,
}

impl PoolInner {
    /// Number of channels that have joined the pool.
    fn opened(&self) -> usize {
        self.channels
            .partition_point(|channel| channel.get().is_some())
    }

    /// Channel `idx`, which must be below [`Self::opened`].
    fn channel(&self, idx: usize) -> &Arc<Channel> {
        self.channels[idx].get().expect("the channel has joined")
    }
}

/// The channels of a pool still to be opened.
struct Opening {
    pool: Weak<PoolInner>,
    requests: Arc<Semaphore>,
}

impl Opening {
    /// The next channel to open, or `None` when all have joined the pool or
    /// the pool is gone.
    fn next_channel(&self) -> Option<Channel> {
        let pool = self.pool.upgrade()?;
        (pool.opened() < pool.channels.len()).then(|| pool.channel(0).sibling())
    }

    /// Let `channel` into the pool, with a request permit of its own.
    fn join(&self, channel: Channel) {
        if let Some(pool) = self.pool.upgrade() {
            pool.channels[pool.opened()].get_or_init(|| Arc::new(channel));
            self.requests.add_permits(1);
        }
    }
}

impl Drop for Opening {
    /// The runtime the client was connected on has ended with channels still
    /// to open. They join unconnected, and each dials with its first request
    /// on the runtime that makes it, like one whose connection has ended.
    fn drop(&mut self) {
        while let Some(channel) = self.next_channel() {
            self.join(channel);
        }
    }
}

impl ChannelPool {
    /// Wrap a caller-supplied set of channels in a pool.
    ///
    /// # Panics
    ///
    /// Panics if `channels` is empty. A pool must have at least one
    /// member; an empty pool has no semantics that would make
    /// `next()` succeed.
    #[cfg(any(test, feature = "__test-helpers"))]
    #[must_use]
    pub fn from_channels(channels: Vec<Channel>) -> Self {
        assert!(
            !channels.is_empty(),
            "ChannelPool must hold at least one Channel"
        );
        let channels: Vec<_> = channels
            .into_iter()
            .map(|channel| OnceLock::from(Arc::new(channel)))
            .collect();
        let cursor = seeded_cursor(channels.len());
        Self {
            inner: Arc::new(PoolInner { channels, cursor }),
        }
    }

    /// Pool of `size` channels to the server `first` is connected to.
    ///
    /// The others are opened one after another on a task of their own. Each
    /// joins the pool once it is connected and adds a permit to `requests`,
    /// so there is a channel for every request let through and none of them
    /// waits for a dial. The task holds the pool weakly and ends with it.
    pub(crate) fn open_from(first: Channel, size: usize, requests: Arc<Semaphore>) -> Self {
        let mut channels = vec![OnceLock::from(Arc::new(first))];
        channels.resize_with(size, OnceLock::new);
        let cursor = seeded_cursor(size);
        let inner = Arc::new(PoolInner { channels, cursor });
        let opening = Opening {
            pool: Arc::downgrade(&inner),
            requests,
        };
        tokio::spawn(async move {
            while let Some(channel) = opening.next_channel() {
                if let Err(e) = channel.open().await {
                    tracing::warn!(error = %e, size, "opening a market-data channel failed, will retry");
                    tokio::time::sleep(REOPEN_PAUSE).await;
                    continue;
                }
                opening.join(channel);
            }
        });
        Self { inner }
    }

    /// Whether some channels of the pool are still to be opened.
    pub(crate) fn is_opening(&self) -> bool {
        self.inner.opened() < self.size()
    }

    /// Number of channels in the pool. The pool is sized at connect time
    /// to the configured `max_concurrent_requests`, defaulting to the
    /// account's tier allowance, so this doubles as the budget the
    /// bulk-fetch shard planner clamps to.
    #[must_use]
    pub(crate) fn size(&self) -> usize {
        self.inner.channels.len()
    }

    /// Number of channels in the pool.
    ///
    /// Reachable only under `__test-helpers` — production code uses the
    /// pool through [`Self::next`] and does not introspect membership.
    #[cfg(feature = "__test-helpers")]
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.channels.len()
    }

    /// `true` if the pool holds no channels. The constructor's
    /// `assert!` rules this out in practice; the method exists so
    /// callers using the `len() + is_empty()` clippy-friendly idiom
    /// don't have to special-case the pool. Reachable only under
    /// `__test-helpers`.
    #[cfg(feature = "__test-helpers")]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inner.channels.is_empty()
    }

    /// Look up a pool member by index. Hidden from the public docs —
    /// exposed so integration tests can deterministically target a
    /// specific channel (e.g. fire a slow RPC against pool member 0
    /// to saturate it, then assert subsequent `next()` calls route
    /// around it). Reachable only under `__test-helpers`.
    #[cfg(feature = "__test-helpers")]
    #[doc(hidden)]
    #[must_use]
    pub fn member_for_test(&self, idx: usize) -> &Arc<Channel> {
        self.inner.channel(idx)
    }

    /// Pick the next channel for an outbound RPC.
    ///
    /// Returns a [`ChannelLease`] that pre-reserves a slot on the
    /// picked channel synchronously, before the async dispatch
    /// future even runs. Under burst contention every concurrent
    /// `pool.next()` observer sees the prior reservations and
    /// routes around the loaded channels — eliminating the head-
    /// of-line blocking that occurs when a `join_all` batch of
    /// `pool.next()` calls all evaluate before any of the
    /// returned channels' async dispatch increments land. The
    /// lease derefs to `&Arc<Channel>` so existing dispatch shapes
    /// keep working unchanged.
    ///
    /// Picks the channel with the fewest in-flight streams,
    /// breaking ties via the round-robin cursor. This avoids the
    /// head-of-line blocking that strict round-robin would create
    /// when one channel is slow / saturated (e.g. holding a long
    /// server-streaming response) and the others still have h2
    /// stream credit. Round-robin tie-breaking ensures fairness
    /// when the pool is idle and prevents a heavily-loaded callsite
    /// from pinning to a single channel for sticky reasons.
    ///
    /// The in-flight counter is bumped at two reservation points:
    ///   1. Here, when the lease is constructed — covers the
    ///      window between `pool.next()` returning and the async
    ///      dispatch future actually running.
    ///   2. Inside [`Channel::server_streaming`], when the open
    ///      path commits — covers the entire RPC lifetime.
    ///
    /// Each reservation has a matching decrement: the lease drops after
    /// dispatch is constructed, and the resulting `ServerStreaming` drops
    /// after the response stream ends. A live dispatched RPC therefore carries
    /// a net commitment of 1 until stream end, with a brief peak of 2 while
    /// the handoff from lease to stream is in flight.
    ///
    /// Relaxed ordering on the counter is sufficient — the pool's
    /// pick is a load-balancing hint, not a correctness barrier,
    /// so a slightly stale read is acceptable.
    pub fn next(&self) -> ChannelLease<'_> {
        let len = self.inner.opened();
        let cursor = self.inner.cursor.fetch_add(1, Ordering::Relaxed);
        // Single-member pool: skip the load-balancing scan; the one
        // channel is the only choice regardless of saturation.
        if len == 1 {
            let channel = self.inner.channel(0);
            let token = channel.reserve_in_flight();
            return ChannelLease {
                channel,
                _token: token,
            };
        }

        // Bounded CAS-retry; on exhaustion, degrade to round-robin commit.
        const PICK_RETRY: usize = 4;
        for _ in 0..PICK_RETRY {
            let mut best_idx: usize = cursor % len;
            let mut best_count: usize = self.inner.channel(best_idx).in_flight_count();
            for offset in 1..len {
                let idx = (cursor.wrapping_add(offset)) % len;
                let count = self.inner.channel(idx).in_flight_count();
                if count < best_count {
                    best_idx = idx;
                    best_count = count;
                }
            }
            let channel = self.inner.channel(best_idx);
            match channel.try_reserve_in_flight(best_count) {
                Ok(token) => {
                    return ChannelLease {
                        channel,
                        _token: token,
                    };
                }
                Err(_actual_prior) => {
                    // Lost the race — another task committed a
                    // reservation between our scan and our commit.
                    // Loop body re-scans with a fresh snapshot.
                    continue;
                }
            }
        }
        // Retry budget exhausted: degrade to round-robin pick and
        // commit unconditionally. The picker is a load-balancing
        // hint, not a correctness barrier, so accepting a sub-
        // optimal pick beats spinning.
        let idx = cursor % len;
        let channel = self.inner.channel(idx);
        ChannelLease {
            channel,
            _token: channel.reserve_in_flight(),
        }
    }
}

/// Build the pool's round-robin cursor with a per-instance random
/// starting offset in `[0, len)`.
///
/// The cursor is a `usize` that only ever increments; callers reduce
/// it modulo `channels.len()`, so any starting offset is equivalent to
/// rotating the channel order. Randomising the rotation per pool
/// instance spreads each process's first RPCs across the channel set
/// instead of pinning them to index 0 — without it, a fleet restarting
/// together after an outage lands its entire first burst on the same
/// upstream connection.
fn seeded_cursor(len: usize) -> AtomicUsize {
    use rand::RngExt;
    AtomicUsize::new(rand::rng().random_range(0..len.max(1)))
}

/// Pre-dispatch reservation on a pooled [`Channel`].
///
/// Returned from [`ChannelPool::next`]. The lease bumps the picked
/// channel's in-flight counter on construction and decrements it on
/// drop, so a synchronous batch of `pool.next()` calls — whose
/// returned dispatch futures will only run later — still sees the
/// prior reservations and routes around the loaded channels.
///
/// Derefs to `&Arc<Channel>` so the existing
/// `pool.next().server_streaming(...).await` shape continues to
/// compile unchanged. Hold the lease at least as long as the
/// dispatch future you build from it — the lease's drop is what
/// releases the pre-dispatch reservation back to the pool. Once the
/// open path returns a `ServerStreaming`, the stream's own in-flight
/// token keeps the channel marked busy for the rest of the RPC
/// lifetime, so dropping the lease after that point is the correct
/// shape.
pub struct ChannelLease<'a> {
    channel: &'a Arc<Channel>,
    _token: InFlightToken,
}

impl<'a> Deref for ChannelLease<'a> {
    type Target = Arc<Channel>;

    fn deref(&self) -> &Self::Target {
        self.channel
    }
}

impl<'a> ChannelLease<'a> {
    /// Borrow the underlying channel handle. The lease will hold
    /// the reservation alive for the rest of the temporary scope;
    /// callers that need to thread `&Arc<Channel>` into a longer-lived
    /// future should keep the lease bound to a local `let`.
    ///
    /// Production code uses the `Deref<Target = Arc<Channel>>` impl
    /// above instead; this explicit accessor is exposed under
    /// `__test-helpers` so tests can name the borrow without going
    /// through deref coercion.
    #[cfg(feature = "__test-helpers")]
    #[must_use]
    pub fn channel(&self) -> &Arc<Channel> {
        self.channel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Pick-distribution semantics are covered end-to-end by the
    // `channel_pool_*` tests in `tests/grpc_mock_server.rs`, which
    // drive the real `ChannelPool::next` against multi-channel pools
    // wired to mock h2 listeners.

    #[test]
    #[should_panic(expected = "ChannelPool must hold at least one Channel")]
    fn empty_pool_panics() {
        let _ = ChannelPool::from_channels(Vec::new());
    }

    /// The cursor seed must stay inside `[0, len)` so the very first
    /// `next()` pick is a valid index, and repeated pool constructions
    /// must not all land on the same offset (the offset is the whole
    /// point of the seed).
    #[test]
    fn seeded_cursor_offsets_spread_within_bounds() {
        let len = 8;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..64 {
            let cursor = seeded_cursor(len);
            let offset = cursor.load(Ordering::Relaxed);
            assert!(offset < len, "seed offset must be reduced modulo len");
            seen.insert(offset);
        }
        assert!(
            seen.len() > 1,
            "64 pool constructions must not all seed the same cursor offset"
        );
        // Degenerate single-channel pool: offset must be 0.
        assert_eq!(seeded_cursor(1).load(Ordering::Relaxed), 0);
    }
}
