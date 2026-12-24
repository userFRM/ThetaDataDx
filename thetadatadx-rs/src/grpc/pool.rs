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
//! The pool slot does NOT get marked dead or replaced — the same
//! `Arc<Channel>` handle the picker returned remains valid, and the
//! picker only prefers an equally loaded channel that is connected.

use std::ops::Deref;
use std::sync::Arc;

use super::channel::{Channel, InFlightToken};

/// Least-loaded pool of [`Channel`]s.
#[derive(Clone)]
pub struct ChannelPool {
    inner: Arc<PoolInner>,
}

struct PoolInner {
    channels: Vec<Arc<Channel>>,
}

impl ChannelPool {
    /// Wrap a caller-supplied set of channels in a pool.
    ///
    /// # Panics
    ///
    /// Panics if `channels` is empty. A pool must have at least one
    /// member; an empty pool has no semantics that would make
    /// `next()` succeed.
    #[must_use]
    pub fn from_channels(channels: Vec<Channel>) -> Self {
        assert!(
            !channels.is_empty(),
            "ChannelPool must hold at least one Channel"
        );
        let channels = channels.into_iter().map(Arc::new).collect();
        Self {
            inner: Arc::new(PoolInner { channels }),
        }
    }

    /// Pool of `size` channels to the server `first` is connected to.
    ///
    /// The other channels are dialled one after another on a task of
    /// their own, so the caller can use `first` at once. A request that
    /// picks a channel the task has not reached yet dials it, and one
    /// that picks the channel being dialled waits for that dial. The
    /// task holds the pool weakly, so it ends with the pool.
    pub(crate) fn open_from(first: Channel, size: usize) -> Self {
        let mut channels = vec![first];
        while channels.len() < size {
            channels.push(channels[0].unopened_sibling());
        }
        let pool = Self::from_channels(channels);
        let inner = Arc::downgrade(&pool.inner);
        tokio::spawn(async move {
            let mut idx = 1;
            while let Some(channel) = inner
                .upgrade()
                .and_then(|pool| pool.channels.get(idx).cloned())
            {
                channel.open().await;
                idx += 1;
            }
        });
        pool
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
        &self.inner.channels[idx]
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
    /// Picks the channel with the fewest in-flight streams, so a
    /// slow or saturated channel (e.g. holding a long
    /// server-streaming response) is passed over while the others
    /// still have h2 stream credit. A tie goes to a connected
    /// channel, then to the lowest index, so requests sent one after
    /// another stay on one connection: a sender may shrink the
    /// congestion window of a connection that sits idle, and the next
    /// response on it then takes extra round trips to arrive.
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
        // Bounded CAS-retry: a failed reservation means another task took
        // the channel between the scan and the commit, so scan again. The
        // client runs at most one request per channel, so when all of them
        // pick at once the last one finds its channel within that many scans.
        for _ in 0..self.size() {
            let (channel, in_flight) = self.least_loaded();
            if let Ok(token) = channel.try_reserve_in_flight(in_flight) {
                return ChannelLease {
                    channel,
                    _token: token,
                };
            }
        }
        // Retry budget exhausted: commit unconditionally. The picker is a
        // load-balancing hint, not a correctness barrier, so accepting a
        // sub-optimal pick beats spinning.
        let (channel, _) = self.least_loaded();
        ChannelLease {
            channel,
            _token: channel.reserve_in_flight(),
        }
    }

    /// The channel [`Self::next`] should try, with the in-flight count it
    /// was chosen on. `min_by_key` returns the first of equal channels,
    /// which is the lowest index.
    fn least_loaded(&self) -> (&Arc<Channel>, usize) {
        self.inner
            .channels
            .iter()
            .map(|channel| (channel, channel.in_flight_count()))
            .min_by_key(|(channel, in_flight)| (*in_flight, !channel.is_live()))
            .expect("a pool holds at least one channel")
    }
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
}
