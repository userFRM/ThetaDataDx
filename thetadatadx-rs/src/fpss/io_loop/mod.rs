//! FPSS I/O worker thread, login handshake, and ping heartbeat.
//!
//! [`io_loop`] owns the TLS stream for the lifetime of a session. It reads
//! frames, dispatches them through [`super::decode::decode_frame`], publishes
//! the resulting events into the event ring, and drains the outgoing
//! command channel between reads. On involuntary disconnect it re-runs the
//! login handshake in-place according to [`ReconnectPolicy`].
//!
//! Sub-modules:
//!
//! - [`login`] -- handshake (`wait_for_login` + `LoginResult`).
//! - [`ping`] -- background heartbeat scheduler.
//!
//! This file owns the main blocking read + Disruptor publish + command
//! drain loop and the auto-reconnect state machine, neither of which
//! decompose without leaking session state.

mod login;
mod ping;

// Re-exported so the `__internal` fpss surface (`fpss::internals`) can hand the
// login handshake to a downstream consumer that owns the read loop. `pub` only
// under the feature; otherwise crate-internal, matching the convention used by
// the crate's other `__internal`-gated surfaces.
#[cfg(feature = "__internal")]
pub use login::{LoginResult, wait_for_login};
#[cfg(not(feature = "__internal"))]
pub(in crate::fpss) use login::{LoginResult, wait_for_login};
pub(in crate::fpss) use ping::ping_loop;

use std::collections::HashMap;
use std::hash::Hash;
use std::io::BufReader;
use std::io::ErrorKind;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use disruptor::{
    EventPoller, RingBufferFull, Sequence, SingleProducerBarrier, build_single_producer,
};
use rustc_hash::FxHashMap;

use crate::tdbe::types::enums::{RemoveReason, StreamMsgType, StreamResponseType};

use crate::auth::Credentials;
use crate::backoff::{JitterMode, capped_exponential};
use crate::config::{
    RATE_LIMITED_JITTER_WINDOW, ReconnectAttemptClass, ReconnectAttemptLimits, ReconnectPolicy,
};
use crate::error::Error;

use super::connection;
use super::decode::decode_frame;
use super::delta::DeltaState;
use super::events::{DisconnectCause, FpssEventInternal, IoCommand, StreamControl};
use super::framing::{
    self, FrameRead, read_frame_into_with_stall_timeout, write_raw_frame, write_raw_frame_no_flush,
};
use super::protocol::{self, Contract, build_login_payload};
use super::reconnect_delay;
use super::ring::{
    self, AdaptiveWaitStrategy, RingCursors, RingEvent, RingProducer, SequencedProducer,
};

/// Reference-counted tracked set, keyed by `(kind, key)`. Each value is
/// `(count, generation)`: the `u32` counts the subscribes
/// (in-flight or live) that reference the identity, so a rollback of one unsent
/// subscribe can never remove an entry another concurrent subscribe put on the
/// wire; the `u64` is a fresh monotonic generation stamped whenever the entry is
/// created (count 0 -> 1), so an unsubscribe + re-subscribe of the same identity
/// yields a distinguishable new instance the reconnect replay can detect. The
/// entry is present iff its count is at least one; `active_subscriptions()`
/// reports it once regardless of count. A map in no particular order, so a
/// subscribe or an unsubscribe over a whole option chain costs the same per
/// contract as over one once its answers are in; read it through
/// [`in_subscribe_order`].
pub(in crate::fpss) type TrackedSet<T> =
    HashMap<(super::protocol::SubscriptionKind, T), (u32, u64)>;

/// The tracked identities with their generations, oldest subscribe first. The
/// generation is stamped under the set's own lock, so it is the subscribe order.
pub(in crate::fpss) fn in_subscribe_order<T: Clone>(
    subs: &TrackedSet<T>,
) -> Vec<((super::protocol::SubscriptionKind, T), u64)> {
    let mut entries: Vec<_> = subs
        .iter()
        .map(|(id, &(_, generation))| (id.clone(), generation))
        .collect();
    entries.sort_unstable_by_key(|&(_, generation)| generation);
    entries
}

/// The per-contract [`TrackedSet`].
pub(in crate::fpss) type ActiveSubs = Arc<Mutex<TrackedSet<Contract>>>;

/// Source of the per-identity instance generation stamped by [`inc_active`] when
/// it creates an entry. A strictly increasing global counter guarantees a fresh
/// generation never repeats, so a same-identity re-subscribe (a new instance)
/// always differs from the instance a reconnect replay snapshotted.
static NEXT_ACTIVE_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_active_gen() -> u64 {
    NEXT_ACTIVE_GEN.fetch_add(1, Ordering::Relaxed)
}

/// How one session ended: the code the disconnect events carry and
/// where the drop came from. The pair travels together from the break
/// site through the reconnect decision so `Disconnected`, `Reconnecting`
/// and `ReconnectsExhausted` all report both.
type SessionDrop = (RemoveReason, DisconnectCause);

/// Pair a drop this client observed itself with the code it reports.
/// The correspondence lives on [`DisconnectCause::implied_reason`], so
/// no drop site repeats it as a literal.
fn client_drop(cause: DisconnectCause) -> SessionDrop {
    (cause.implied_reason(), cause)
}

fn reconnect_drop_for_decoded_event(event: &FpssEventInternal) -> Option<SessionDrop> {
    match event {
        FpssEventInternal::Control(StreamControl::Disconnected { reason, cause })
            if reconnect_delay(*reason).is_some() =>
        {
            Some((*reason, *cause))
        }
        _ => None,
    }
}

/// Maps an in-flight subscribe's `req_id` to the tracked entry it created,
/// so a rejecting `REQ_RESPONSE` can untrack exactly that subscription.
///
/// Each value carries the [`Instant`] the correlation was recorded so the
/// registry stays bounded: a `REQ_RESPONSE` the server suppresses, or one that
/// echoes the uncorrelated `-1` sentinel a matching `remove` can never key on,
/// would otherwise leave its entry resident for the life of a session that
/// never reconnects. Stale entries are swept on insert whenever the map
/// reaches a power of two in size (see [`PENDING_SUB_TTL`]).
type PendingSubs = Arc<Mutex<HashMap<i32, PendingSubEntry>>>;

/// A pending request correlation plus the instant it was recorded.
#[derive(Debug)]
pub(in crate::fpss) struct PendingSubEntry {
    /// The tracked subscription this `req_id` answers, or `None` when the
    /// answer settles nothing in the tracked set: an unsubscribe's, or that
    /// of a subscribe an unsubscribe has since removed.
    pub sub: Option<super::protocol::PendingSub>,
    /// The callers waiting for the answer, which then goes to them instead of
    /// the stream: one, or on a replayed subscribe every caller its
    /// subscription had when the connection dropped.
    pub answered: Vec<tokio::sync::oneshot::Sender<StreamResponseType>>,
    /// When the correlation was recorded, for TTL-based eviction.
    pub recorded_at: std::time::Instant,
}

/// How long a pending correlation nobody waits on may live before it is
/// treated as abandoned and swept. The server answers a request well inside
/// this window; an entry older than this never received its `REQ_RESPONSE`
/// (the server suppressed it, or answered with the uncorrelated `-1` sentinel)
/// and can never be matched, so retaining it only grows the map.
const PENDING_SUB_TTL: std::time::Duration = std::time::Duration::from_secs(300);

/// Drop pending correlations that can no longer be matched.
///
/// Sweeps entries older than [`PENDING_SUB_TTL`], except a tracked subscribe a
/// caller still waits on: one made during an outage is answered once the
/// connection is back, however long that takes. The caller holds the `pending_subs` lock;
/// the sweep touches only in-memory map state and performs no I/O, so the lock
/// is never held across a syscall.
pub(in crate::fpss) fn evict_stale_pending(map: &mut HashMap<i32, PendingSubEntry>) {
    let now = std::time::Instant::now();
    map.retain(|_, entry| {
        now.duration_since(entry.recorded_at) < PENDING_SUB_TTL
            || entry.sub.is_some() && entry.answered.iter().any(|caller| !caller.is_closed())
    });
}

/// Drop the in-flight subscribe correlation(s) for one tracked identity.
///
/// A pending correlation is only an authority to untrack while the tracked
/// entry it created is still live. Once that entry leaves the tracked set — an
/// unsubscribe removes it — the correlation points at nothing, so a later
/// rejection of its (now superseded) `req_id` must not act on the set: the
/// `(kind, contract)` slot may since have been re-subscribed into a new live
/// entry that a value match would wrongly drop. Removing the correlation at the
/// unsubscribe boundary keeps the invariant that at most one resident
/// correlation per identity exists and it always names the current live entry,
/// so an `apply_req_response` rejection can untrack purely by `req_id` lookup.
/// A correlation a caller waits on stays, detached from the identity, so the
/// server's answer still reaches that caller.
///
/// The map is keyed by `req_id`, so identity removal is a single retain pass.
/// The caller holds the `pending_subs` lock; this touches only in-memory map
/// state and performs no I/O.
pub(in crate::fpss) fn evict_pending_for_identity(
    map: &mut HashMap<i32, PendingSubEntry>,
    identity: &super::protocol::PendingSub,
) {
    map.retain(|_, entry| {
        if entry.sub.as_ref() != Some(identity) {
            return true;
        }
        entry.sub = None;
        !entry.answered.is_empty()
    });
}
/// The full-stream [`TrackedSet`], keyed by `(kind, sec_type)`.
pub(in crate::fpss) type ActiveFullSubs =
    Arc<Mutex<TrackedSet<crate::tdbe::types::enums::SecType>>>;

/// Add one reference to the tracked entry for `(kind, key)`, creating it at a
/// single reference — and a fresh instance generation — when absent. Every
/// subscribe (including a duplicate for an already-tracked identity) adds a
/// reference, so a concurrent rollback of one unsent subscribe cannot drop an
/// entry another subscribe put on the wire. A create after a drop-to-zero stamps
/// a new generation, marking it a distinct subscription instance.
pub(in crate::fpss) fn inc_active<T: Hash + Eq>(
    subs: &mut TrackedSet<T>,
    kind: super::protocol::SubscriptionKind,
    key: T,
) {
    subs.entry((kind, key))
        .and_modify(|(refs, _)| *refs += 1)
        .or_insert_with(|| (1, next_active_gen()));
}

/// Register an in-flight subscribe and enqueue its wire frame as one atomic
/// unit: add one reference to its tracked entry, record its `req_id`
/// correlation, then call `send` — all under a single held `pending_subs` lock.
/// On a send failure the reference and correlation are rolled back under that
/// same held lock, so the local tracking state and the wire command are decided
/// together and can never diverge: either the frame is enqueued and the entry
/// is tracked, or nothing happened.
///
/// Holding `pending_subs` across the send makes the whole operation mutually
/// exclusive with every other identity mutation and with the reconnect replay
/// (which snapshots the tracked set and clears stale correlations under the same
/// lock, then drops it before any socket write). No other path can observe a
/// half-applied subscribe or slip a wire frame between this subscribe's tracking
/// and its send. `send` is a non-blocking `try_send`, so the lock is not held
/// across a blocking call; the nested lock order is `pending_subs` then the
/// tracked-set mutex then the command sender, and no path takes them in reverse.
///
/// `answered`, when it holds a caller, is told the server's answer instead of
/// the stream; a refused send hands it back for the next attempt.
pub(in crate::fpss) fn track_inflight_subscribe<T, F>(
    pending_subs: &PendingSubs,
    active: &Mutex<TrackedSet<T>>,
    kind: super::protocol::SubscriptionKind,
    key: T,
    req_id: i32,
    sub: super::protocol::PendingSub,
    answered: &mut Option<tokio::sync::oneshot::Sender<StreamResponseType>>,
    send: F,
) -> Result<(), crate::error::Error>
where
    T: Hash + Eq + Clone,
    F: FnOnce() -> Result<(), crate::error::Error>,
{
    let mut pending = pending_subs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    inc_active(
        &mut active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        kind,
        key.clone(),
    );
    // Sweeping on every insert made a bulk subscribe quadratic in the number
    // of unanswered subscribes; sweeping each time the map reaches a power of
    // two keeps the total linear, and the map still cannot grow past the next
    // power of two without a sweep.
    if pending.len().is_power_of_two() {
        evict_stale_pending(&mut pending);
    }
    pending.insert(
        req_id,
        PendingSubEntry {
            sub: Some(sub),
            answered: answered.take().into_iter().collect(),
            recorded_at: std::time::Instant::now(),
        },
    );
    if let Err(e) = send() {
        // The frame never reached the I/O thread; undo the reference and the
        // correlation under this same held lock. Because the whole mutate+send
        // is atomic, no reconnect or concurrent subscribe can have observed or
        // replayed this entry, so the drop is unconditional — the ownership gate
        // a separate post-send rollback once needed is obsolete.
        *answered = pending
            .remove(&req_id)
            .and_then(|mut entry| entry.answered.pop());
        dec_active(
            &mut active
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            kind,
            &key,
        );
        return Err(e);
    }
    Ok(())
}

/// Enqueue an unsubscribe frame and, unless the command channel refused it,
/// fully untrack the identity, all as one atomic unit under a single held
/// `pending_subs` lock: drop every tracked reference for `(kind, key)` and
/// evict its in-flight correlations.
///
/// The send and the untrack are one unit so a same-identity re-subscribe cannot
/// slip between them (it would `track_inflight_subscribe` a fresh reference and
/// enqueue its subscribe frame, which this unsubscribe would then untrack while
/// the subscribe is live on the wire). On a send failure the frame never left,
/// so the subscription is still live on the wire and the entry is left tracked;
/// the error is surfaced. The tracked-set mutex and the command sender are
/// nested inside `pending_subs`, matching every other identity mutation.
///
/// `send` returns `false` when the stream is down and there was nothing to
/// send. `answered`, when it holds a caller, is told the server's answer to the
/// unsubscribe, sent as `req_id`, instead of the stream; it closes when there
/// was nothing to send, and a refused send leaves it for the next attempt.
pub(in crate::fpss) fn send_then_untrack_on_unsubscribe<T, F>(
    pending_subs: &PendingSubs,
    active: &Mutex<TrackedSet<T>>,
    kind: super::protocol::SubscriptionKind,
    key: &T,
    identity: &super::protocol::PendingSub,
    req_id: i32,
    answered: &mut Option<tokio::sync::oneshot::Sender<StreamResponseType>>,
    send: F,
) -> Result<(), crate::error::Error>
where
    T: Hash + Eq + Clone,
    F: FnOnce() -> Result<bool, crate::error::Error>,
{
    let mut pending = pending_subs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Still subscribed on the wire if this fails: leave the entry tracked.
    let sent = send()?;
    active
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(&(kind, key.clone()));
    evict_pending_for_identity(&mut pending, identity);
    if let Some(answered) = answered.take().filter(|_| sent) {
        if pending.len().is_power_of_two() {
            evict_stale_pending(&mut pending);
        }
        pending.insert(
            req_id,
            PendingSubEntry {
                sub: None,
                answered: vec![answered],
                recorded_at: std::time::Instant::now(),
            },
        );
    }
    Ok(())
}

/// Enqueue the STOP that ends every stream and, unless the command channel
/// refused it, forget every tracked identity, as one atomic unit under
/// `pending_subs` like [`send_then_untrack_on_unsubscribe`]. A caller waiting
/// for an answer goes on waiting: the server answers what it was sent ahead of
/// the STOP.
pub(in crate::fpss) fn send_then_untrack_all(
    pending_subs: &PendingSubs,
    active: &ActiveSubs,
    active_full: &ActiveFullSubs,
    send: impl FnOnce() -> Result<bool, crate::error::Error>,
) -> Result<(), crate::error::Error> {
    let mut pending = pending_subs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    send()?;
    active
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
    active_full
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
    pending.retain(|_, entry| {
        entry.sub = None;
        !entry.answered.is_empty()
    });
    Ok(())
}

/// Register a reconnect-replay correlation, but only while its identity is still
/// tracked, under a single held `pending_subs` lock.
///
/// The replay does a BLOCKING socket write, so — unlike the non-blocking
/// subscribe path — the correlation cannot be recorded before the write under
/// the lock. Instead the frame is written first, then this records the
/// correlation only if the SAME subscription instance the replay snapshotted is
/// still tracked: the identity must still be present AND carry the generation it
/// had at snapshot time (`snapshot_gen`). That closes the hole against a
/// concurrent public unsubscribe (which removes the entry and evicts
/// correlations under the same lock), including the value-blind case where an
/// unsubscribe was immediately followed by a same-identity re-subscribe: the
/// re-subscribe creates a NEW instance with a fresh generation and registers its
/// own correlation via [`track_inflight_subscribe`], so a generation mismatch
/// here skips this stale replay correlation, and a later rejection of the
/// replay `req_id` finds nothing and cannot `dec_active` the fresh instance. If
/// the identity was merely unsubscribed (gone), the insert is likewise skipped
/// and the unsubscribe's own queued frame nets out the just-written subscribe on
/// the wire. The tracked-set mutex is nested inside `pending_subs`, matching
/// every other identity mutation. `answered` holds the callers still waiting
/// for the answer to a subscribe of the identity made before the reconnect;
/// their channels close when the correlation is skipped.
fn track_replay_correlation_if_tracked<T: Hash + Eq + Clone>(
    pending_subs: &PendingSubs,
    active: &Mutex<TrackedSet<T>>,
    kind: super::protocol::SubscriptionKind,
    key: &T,
    snapshot_gen: u64,
    req_id: i32,
    sub: super::protocol::PendingSub,
    answered: Vec<tokio::sync::oneshot::Sender<StreamResponseType>>,
) {
    let mut pending = pending_subs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let same_instance = active
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&(kind, key.clone()))
        .is_some_and(|&(_, generation)| generation == snapshot_gen);
    if same_instance {
        pending.insert(
            req_id,
            PendingSubEntry {
                sub: Some(sub),
                answered,
                recorded_at: std::time::Instant::now(),
            },
        );
    }
}

/// Forget the correlations of a connection that dropped, which can never be
/// answered, and add the callers of its unanswered subscribes to `waiting`,
/// all of them under their subscription, to be answered from its replayed
/// subscribe. The channel of a caller whose subscription is gone, by its own
/// unsubscribe or a later one, closes: nothing is left to answer.
fn collect_waiting(
    pending: &mut HashMap<i32, PendingSubEntry>,
    waiting: &mut HashMap<
        super::protocol::PendingSub,
        Vec<tokio::sync::oneshot::Sender<StreamResponseType>>,
    >,
) {
    for (_, mut entry) in pending.drain() {
        if let Some(sub) = entry.sub {
            waiting.entry(sub).or_default().append(&mut entry.answered);
        }
    }
}

/// Drop one reference from the tracked entry for `(kind, key)`, removing the
/// entry only once its last reference is gone.
pub(in crate::fpss) fn dec_active<T: Hash + Eq + Clone>(
    subs: &mut TrackedSet<T>,
    kind: super::protocol::SubscriptionKind,
    key: &T,
) {
    let id = (kind, key.clone());
    if let Some((refs, _)) = subs.get_mut(&id) {
        *refs -= 1;
        if *refs == 0 {
            subs.remove(&id);
        }
    }
}

/// Ends the wait for the rest of a frame once the client is shutting down: the
/// frame reader itself retries until its stall timeout.
struct UntilShutdown<'a, R> {
    reader: &'a mut R,
    shutdown: &'a AtomicBool,
}

impl<R: std::io::Read> std::io::Read for UntilShutdown<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.reader.read(buf).map_err(|e| {
            if framing::is_transient_read(&e) && self.shutdown.load(Ordering::Relaxed) {
                std::io::ErrorKind::ConnectionAborted.into()
            } else {
                e
            }
        })
    }
}

/// Empty the command channel, discarding every queued frame. Returns `true` if
/// a `Shutdown` (or a disconnected sender) was seen, in which case `shutdown` is
/// set so the caller can tear down.
///
/// The reconnect path discards queued frames because the tracked subscription
/// set, replayed from source of truth, already covers them; writing the queued
/// frame too would duplicate the replay. An unsubscribe needs no frame either:
/// the new connection holds none of the old one's streams.
/// Draining under the caller's held `pending_subs` (at the reconnect snapshot)
/// additionally splits the command timeline at the snapshot: a frame not drained
/// here landed after the snapshot and is instead written-and-correlated by the
/// post-replay drain.
fn drain_stale_queued_writes(
    cmd_rx: &std_mpsc::Receiver<IoCommand>,
    shutdown: &AtomicBool,
) -> bool {
    loop {
        match cmd_rx.try_recv() {
            Ok(IoCommand::WriteFrame { .. }) => {}
            Ok(IoCommand::Shutdown) => {
                shutdown.store(true, Ordering::Release);
                return true;
            }
            Err(std_mpsc::TryRecvError::Empty) => return false,
            Err(std_mpsc::TryRecvError::Disconnected) => {
                shutdown.store(true, Ordering::Release);
                return true;
            }
        }
    }
}

/// Drop one reference from whichever tracked set a resolved pending correlation
/// names. The caller must already hold `pending_subs` so the correlation
/// removal and this reference drop are one indivisible mutation of the
/// identity; the relevant tracked-set mutex is taken (and released) here,
/// nested inside that held `pending_subs` lock.
fn dec_active_for_pending_sub(
    sub: &super::protocol::PendingSub,
    active_subs: &ActiveSubs,
    active_full_subs: &ActiveFullSubs,
) {
    match sub {
        super::protocol::PendingSub::Contract(kind, contract) => {
            dec_active(
                &mut active_subs
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                *kind,
                contract,
            );
        }
        super::protocol::PendingSub::Full(kind, sec_type) => {
            dec_active(
                &mut active_full_subs
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                *kind,
                sec_type,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// I/O thread: blocking read + Disruptor publish + command drain
// ---------------------------------------------------------------------------

/// The I/O thread owns the TLS stream. It does three things in a loop:
///
/// 1. Attempt a blocking read (with short timeout) for incoming frames
/// 2. Drain the command channel for outgoing writes (subscribe, ping, etc.)
/// 3. Publish decoded events into the Disruptor ring
///
/// On involuntary disconnect, the reconnection policy determines whether
/// to automatically re-establish the connection within this same thread
/// (no new threads spawned).
///
/// This thread IS the Disruptor producer. Events flow directly from the TLS
/// socket into the ring buffer with zero intermediate channels.
///
/// Argument bundle for [`io_loop`].
///
/// `connect_timeout` and `read_timeout` plumb the user-supplied
/// [`crate::config::StreamingConfig`] tuning into the auto-reconnect path
/// (so manual [`std::net::TcpStream::connect_timeout`] re-attempts and
/// the framing-layer mid-frame stall budget honour the configured
/// values, not the parity-reference hardcoded defaults).
///
/// `producer` is the ring publisher built by the caller via
/// [`build_poller_producer`]. The io_loop only ever calls
/// [`RingProducer::try_publish`] on it; the consumer side is driven
/// on the caller's own thread through `StreamingClient::next_event` /
/// `poll_batch` / `for_each` (or by the per-binding dispatcher thread
/// each language SDK owns).
pub(in crate::fpss) struct IoLoopArgs<P> {
    pub stream: connection::FpssStream,
    pub cmd_rx: std_mpsc::Receiver<IoCommand>,
    pub producer: P,
    pub ring_size: usize,
    pub shutdown: Arc<AtomicBool>,
    pub authenticated: Arc<AtomicBool>,
    /// Set once auto-recovery gives up, so a caller can tell a session
    /// that has stopped trying from one still trying. Nothing clears it:
    /// the session it belongs to is over.
    pub reconnects_exhausted: Arc<AtomicBool>,
    pub permissions: String,
    pub pending_control: Vec<StreamControl>,
    pub policy: ReconnectPolicy,
    /// Mirrors [`crate::config::ReconnectConfig::wait_ms`]: the
    /// initial delay of the generic-transient exponential ladder the
    /// [`ReconnectPolicy::Auto`] arm drives.
    pub wait_ms: u64,
    /// Mirrors [`crate::config::ReconnectConfig::wait_max_ms`]: the
    /// cap on the generic-transient ladder.
    pub wait_max_ms: u64,
    /// Mirrors [`crate::config::ReconnectConfig::wait_rate_limited_ms`].
    /// Floor delay for `TooManyRequests` drops; jitter samples
    /// `[floor, floor + RATE_LIMITED_JITTER_WINDOW]`.
    pub wait_rate_limited_ms: u64,
    /// Mirrors [`crate::config::ReconnectConfig::wait_server_restart_ms`].
    /// Flat cadence for `ServerRestarting` drops.
    pub wait_server_restart_ms: u64,
    /// Mirrors [`crate::config::ReconnectConfig::jitter`]. Applied to
    /// every computed reconnect delay.
    pub jitter: JitterMode,
    /// Mirrors [`crate::config::ReconnectConfig::replay_burst_size`].
    pub replay_burst_size: u32,
    /// Mirrors [`crate::config::ReconnectConfig::replay_pace_ms`].
    pub replay_pace_ms: u64,
    pub creds: Credentials,
    /// Declared FPSS host list. A reconnect walks it in declared order,
    /// pinning the last stable host first.
    pub hosts: Vec<(String, u16)>,
    pub active_subs: ActiveSubs,
    pub active_full_subs: ActiveFullSubs,
    /// In-flight subscribe registry keyed by `req_id`. A subscribe records
    /// its tracked identity here when the frame is sent; the reader removes
    /// the entry when the server's `REQ_RESPONSE` lands, and on a rejection
    /// also drops the matching tracked subscription so it is not re-replayed.
    pub pending_subs: PendingSubs,
    /// Set from a drop until the replay on the next connection starts: no
    /// connection holds the subscriptions, and the replay sends whatever is
    /// tracked by then, so a request made meanwhile only changes the tracked
    /// set and sends nothing. Read and written under the `pending_subs` lock.
    pub stream_down: Arc<AtomicBool>,
    pub dropped: Arc<AtomicU64>,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    /// Per-iteration blocking-read slice. Mirrors
    /// [`crate::config::StreamingConfig::io_read_slice_ms`].
    pub io_read_slice: Duration,
    /// Keepalive schedule for reconnect-time socket construction.
    pub keepalive: connection::TcpKeepaliveSpec,
    /// Wall-clock receive timestamp (UNIX nanoseconds; `0` = never) of
    /// the most recent inbound frame of any kind. Shared with the
    /// owning client so `millis_since_last_event()` reads it without
    /// touching I/O-thread state.
    pub last_event_at_ns: Arc<AtomicI64>,
    /// Address of the server this session is currently connected to.
    /// Updated after every successful (re)connect + login; read by
    /// `last_connected_addr()` on the owning client.
    pub connected_addr: Arc<Mutex<String>>,
    /// Shared monotonic request-id counter. The auto-reconnect path
    /// allocates fresh `req_id` values from this counter for each
    /// re-subscribe so `ReqResponse` events on the reconnected session
    /// carry ids correlatable to the original subscribe rather than
    /// the indistinguishable `-1` sentinel.
    ///
    /// Widened to `AtomicI64`; the wire boundary clamps to a positive
    /// `i32` via [`super::wire_req_id`].
    pub next_req_id: Arc<AtomicI64>,
    /// Set by [`IoLoopFaultGuard`] if this `io_loop` unwinds, so the drain
    /// paths surface [`crate::streaming::StreamError::DispatcherFailed`]
    /// instead of reading the producer-drop as a clean end-of-stream.
    pub io_faulted: Arc<AtomicBool>,
}

fn host_index(hosts: &[(String, u16)], addr: &str) -> Option<usize> {
    hosts
        .iter()
        .position(|(host, port)| format!("{host}:{port}") == addr)
}

/// The host to dial first once `addr` took a connection but not the login: the
/// next one, so that repeated failures go through them all instead of returning
/// to the first that answers.
fn host_after(hosts: &[(String, u16)], addr: &str) -> Option<usize> {
    host_index(hosts, addr).map(|index| (index + 1) % hosts.len())
}

/// Turns an `io_loop` panic into an observable dispatcher failure.
///
/// The I/O thread owns the ring producer; if `io_loop` unwinds, the producer
/// drops and the consumer reads a clean end-of-stream while
/// `is_authenticated()` still reports `true` (a panic masquerading as a
/// graceful shutdown), and the documented
/// [`crate::streaming::StreamError::DispatcherFailed`] is never produced.
///
/// Armed inside `io_loop` AFTER the producer is bound, so on an unwind it
/// drops FIRST and flips the session to a failed state (faulted,
/// deauthenticated, shut down) BEFORE the producer publishes the ring's
/// shutdown sequence. The blocking drain then observes `io_faulted` and
/// surfaces `DispatcherFailed` instead of `Ok(None)`. On a normal return it
/// is a no-op (it only acts while `thread::panicking()`).
struct IoLoopFaultGuard {
    authenticated: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    faulted: Arc<AtomicBool>,
}

impl Drop for IoLoopFaultGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.faulted.store(true, Ordering::Release);
            self.authenticated.store(false, Ordering::Release);
            self.shutdown.store(true, Ordering::Release);
            // Fence-to-fence synchronisation with the drain. This guard drops
            // just before the ring producer, which publishes the shutdown
            // sequence with a RELAXED store. A drain that reads that shutdown
            // (a RELAXED load) then runs an Acquire fence before loading
            // `faulted`. This Release fence, sequenced before the producer's
            // relaxed shutdown store, pairs with that load+Acquire-fence so a
            // reader that observes ring shutdown is guaranteed to also observe
            // `faulted == true`. Without it, an Acquire load of `faulted`
            // alone synchronises only with a Release store to `faulted`, so on
            // a weak-memory target (aarch64) a reader could see shutdown yet
            // still read the initial `faulted == false` and report clean EOF.
            std::sync::atomic::fence(Ordering::Release);
        }
    }
}

/// Binds the ring producer together with its fault guard so their relative
/// drop order is fixed by struct field order, not by the order of two `let`
/// bindings in `io_loop` that a later edit could silently swap.
///
/// Fields drop in declaration order, so `_guard` (first) drops before
/// `producer` (second): on an unwind the guard flips `io_faulted` before the
/// producer publishes the ring's shutdown sequence, which is exactly the edge
/// the drain relies on. Exposes an inherent `try_publish` that delegates to the
/// inner producer, so `io_loop`'s call sites are unchanged. It deliberately
/// does NOT surface the blocking `publish` path (io_loop never uses it), which
/// also keeps the `io_loop_uses_only_try_publish` grep contract honest.
struct GuardedProducer<P> {
    // Only ever dropped, never read: the underscore keeps `dead_code` quiet
    // while its declaration position (before `producer`) is what fixes the
    // drop order this type exists to guarantee.
    _guard: IoLoopFaultGuard,
    producer: P,
}

impl<P: RingProducer> GuardedProducer<P> {
    #[inline]
    fn try_publish<F>(&mut self, update: F) -> Result<Sequence, RingBufferFull>
    where
        F: FnOnce(&mut RingEvent),
    {
        self.producer.try_publish(update)
    }
}

/// Reconcile the tracked-subscription set against a server `REQ_RESPONSE`.
///
/// The `req_id` is the only correlation key the wire carries back, so the
/// pending registry — populated when the subscribe frame was sent — is the
/// authority on which tracked entry this response answers. A `Subscribed`
/// outcome leaves the subscription tracked (it is live and must be replayed
/// on reconnect); a rejection (`Error` / `MaxStreamsReached` / `InvalidPerms`)
/// drops one reference from the matching entry, removing it from `active_subs`
/// / `active_full_subs` only once unreferenced, so the reconnect replay does
/// not re-attempt a dead subscription forever and `active_subscriptions()` does
/// not over-report it. Either way the pending entry is consumed.
///
/// A response whose `req_id` is unknown (the uncorrelated `-1` sentinel, or an
/// id from a span longer than the 31-bit counter cycle) leaves the tracked set
/// untouched: with no correlation, decrementing would risk dropping a healthy
/// subscription, so the conservative choice is to keep it.
///
/// Every subscribe registers its own `req_id` correlation and holds one
/// reference on the tracked entry, so rejecting one subscribe (for example a
/// duplicate whose slot the first subscribe already claimed) only drops that
/// subscribe's reference and leaves any other live reference tracked. An
/// unsubscribe removes the entry and evicts its correlations (see
/// [`evict_pending_for_identity`]), so a subscribe superseded by an unsubscribe
/// then re-subscribe of the same identity has no resident correlation for its
/// old `req_id`, and a late rejection of that id is a no-op.
///
/// Returns whether a caller waited for this answer: it then goes to every such
/// caller, even one that has since stopped waiting, and not to the stream.
fn apply_req_response(
    req_id: i32,
    result: StreamResponseType,
    pending_subs: &PendingSubs,
    active_subs: &ActiveSubs,
    active_full_subs: &ActiveFullSubs,
) -> bool {
    let answered = {
        // Hold `pending_subs` across both the correlation removal and the
        // reference drop so the pair is indivisible against a same-identity
        // unsubscribe + re-subscribe: releasing the lock between them would
        // let a re-subscribe install a fresh reference in the gap that this
        // stale rejection would then drop by value. The tracked-set mutex is
        // nested inside `pending_subs`, matching `track_inflight_subscribe`
        // and the reconnect snapshot+clear.
        let mut pending = pending_subs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = pending.remove(&req_id) else {
            return false;
        };
        if let Some(sub) = &entry.sub
            && result != StreamResponseType::Subscribed
        {
            dec_active_for_pending_sub(sub, active_subs, active_full_subs);
            // warn, not debug: an otherwise silent drop leaves a capped or
            // unentitled stream looking live under a default subscriber. The
            // reason (MAX_STREAMS_REACHED / INVALID_PERMS / ERROR, the name
            // every binding gives the code) rides the `result` field; the
            // reference is already dropped above, so it is not replayed on
            // reconnect.
            tracing::warn!(
                req_id,
                result = %result,
                "stream subscription rejected and dropped; it will not be replayed on reconnect"
            );
        }
        entry.answered
    };
    let waited = !answered.is_empty();
    for caller in answered {
        // A caller that stopped waiting has nobody to tell.
        let _ = caller.send(result);
    }
    waited
}

/// Drive [`apply_req_response`] from the client-module tests, which need to
/// reconcile a tracked set against a synthetic server response without a live
/// session. Argument order mirrors the client's `(state, response)` framing.
#[cfg(test)]
pub(in crate::fpss) fn apply_req_response_for_test(
    pending_subs: &PendingSubs,
    active_subs: &ActiveSubs,
    active_full_subs: &ActiveFullSubs,
    req_id: i32,
    result: StreamResponseType,
) {
    apply_req_response(req_id, result, pending_subs, active_subs, active_full_subs);
}

// Reason: all parameters are moved into this function from a spawned thread closure.
#[allow(clippy::needless_pass_by_value, clippy::too_many_lines)]
/// Record exhaustion before publishing; the store must not depend on the publish landing.
fn mark_and_publish_exhausted(
    reconnects_exhausted: &AtomicBool,
    dropped: &AtomicU64,
    session_drop: SessionDrop,
    attempts: u32,
    try_publish: impl FnOnce(FpssEventInternal) -> Result<(), ()>,
) {
    let (reason, cause) = session_drop;
    reconnects_exhausted.store(true, Ordering::Release);
    let event = FpssEventInternal::Control(StreamControl::ReconnectsExhausted {
        reason,
        cause,
        attempts,
    });
    if try_publish(event).is_err() {
        dropped.fetch_add(1, Ordering::Relaxed);
        tracing::warn!(
            target: "thetadatadx::fpss::io_loop",
            "ring full while publishing ReconnectsExhausted; dropped",
        );
    }
}

pub(in crate::fpss) fn io_loop<P>(args: IoLoopArgs<P>)
where
    P: RingProducer,
{
    let IoLoopArgs {
        stream,
        cmd_rx,
        producer,
        ring_size,
        shutdown,
        authenticated,
        reconnects_exhausted,
        permissions,
        mut pending_control,
        policy,
        wait_ms,
        wait_max_ms,
        wait_rate_limited_ms,
        wait_server_restart_ms,
        jitter,
        replay_burst_size,
        replay_pace_ms,
        creds,
        hosts,
        active_subs,
        active_full_subs,
        pending_subs,
        stream_down,
        dropped,
        connect_timeout,
        read_timeout,
        io_read_slice,
        keepalive,
        last_event_at_ns,
        connected_addr,
        next_req_id,
        io_faulted,
    } = args;
    // Wrap the producer with its fault guard so the guard drops FIRST on an
    // unwind (struct fields drop in declaration order): it flips `io_faulted`
    // before the producer publishes the ring's shutdown sequence, so a
    // concurrent drain observes the fault and returns `DispatcherFailed`
    // rather than racing a clean end-of-stream. Delegation keeps every
    // `producer.try_publish(..)` call site below unchanged. On a normal return
    // the guard is a no-op (it only acts while `thread::panicking()`).
    let mut producer = GuardedProducer {
        _guard: IoLoopFaultGuard {
            authenticated: Arc::clone(&authenticated),
            shutdown: Arc::clone(&shutdown),
            faulted: io_faulted,
        },
        producer,
    };
    // `ring_size` was validated upstream by `ring::check_ring_size` at
    // the public `StreamingClient::connect` boundary; silent rounding here
    // would rewrite the caller's stated buffer budget after the fact.
    debug_assert!(
        ring_size >= ring::MIN_RING_SIZE && ring_size.is_power_of_two(),
        "io_loop received unvalidated ring_size {ring_size}; check upstream StreamingClientBuilder",
    );

    // Helper shape: publish the terminal "auto-recovery has
    // stopped" event before every break that is not a
    // user-initiated shutdown, so operators can distinguish
    // budget exhaustion from a clean `shutdown()` call.
    macro_rules! publish_exhausted {
        ($drop:expr, $attempts:expr) => {
            mark_and_publish_exhausted(
                &reconnects_exhausted,
                &dropped,
                $drop,
                $attempts,
                |event| {
                    producer
                        .try_publish(|slot| slot.event = event)
                        .map(|_| ())
                        .map_err(|_| ())
                },
            );
        };
    }

    // The producer was built by the caller via
    // [`build_poller_producer`]. From here on the io_loop only
    // publishes into the ring via [`RingProducer::try_publish`]; the
    // consumer side runs on the caller's own thread (or each binding's
    // dispatcher thread) and drains the ring independently.

    // Publish every handshake-time typed control frame in wire order.
    // Emitted BEFORE LoginSuccess so the user sees exactly the sequence
    // the server delivered: every `Connected` / `Ping` / `ReconnectedServer`
    // / `Restart` that preceded METADATA, followed by LoginSuccess itself.
    // Without this, any of these frames that arrived during the handshake
    // were silently dropped because the handshake loop consumed them
    // before the post-login `decode_frame` dispatch ran.
    //
    // `try_publish` (rather than blocking `publish`) keeps the io_loop
    // thread non-blocking on a full ring — drops are surfaced via the
    // shared `dropped` counter and a `warn` log, never wedge the
    // reader. See `ring.rs` for the policy contract.
    for ctrl in pending_control.drain(..) {
        if producer
            .try_publish(|slot| {
                slot.event = FpssEventInternal::Control(ctrl);
            })
            .is_err()
        {
            dropped.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                target: "thetadatadx::fpss::io_loop",
                "ring full while publishing pre-login control frame; dropped",
            );
        }
    }

    // Publish login success event (non-blocking — same policy as above).
    if producer
        .try_publish(|slot| {
            slot.event = FpssEventInternal::Control(StreamControl::LoginSuccess { permissions });
        })
        .is_err()
    {
        dropped.fetch_add(1, Ordering::Relaxed);
        tracing::warn!(
            target: "thetadatadx::fpss::io_loop",
            "ring full while publishing LoginSuccess; dropped",
        );
    }

    // Buffers the reads only; frames to send are gathered before each write.
    let mut reader = BufReader::new(stream);

    // Per-contract delta state for FIT decompression.
    let mut delta_state: DeltaState = DeltaState::new();

    // Thread-local contract cache: contract_id -> Arc<Contract>.
    // Populated on ContractAssigned events, used by the decode hot path to
    // attach the parsed contract to every emitted data event with zero
    // Mutex locks. Downstream consumers that still want an id->contract
    // map build it from the `ContractAssigned` event stream — the SDK no
    // longer holds wire-internal `contract_id` state.
    let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();

    // Reusable frame payload buffer.
    let mut frame_buf: Vec<u8> = Vec::with_capacity(framing::MAX_PAYLOAD_LEN);

    // Reusable buffer for the frames one command drain sends.
    let mut outbound: Vec<u8> = Vec::new();

    // Outer reconnection loop: each iteration runs one connection session.
    // On involuntary disconnect, the policy decides whether to reconnect.
    //
    // Attempt counters split by failure class
    // ([`ReconnectAttemptClass`]) so a rate-limited transient
    // (`TooManyRequests`, 130 s spacing) does not burn through the
    // generic transient budget meant for fast TimedOut / Unspecified
    // retries, and a `ServerRestarting` pool bounce gets its own
    // evenly-paced window. The counters reset only when the connection
    // has been running cleanly for at least
    // `ReconnectAttemptLimits::stable_window`, so a connection that
    // ran cleanly for a minute before dropping picks up the full
    // budget again rather than inheriting the previous cycle's count —
    // while a connection that flaps after only a frame or two keeps
    // consuming the budget instead of resetting it every short cycle.
    let mut reconnect_state = ReconnectCounters::new();

    // The read deadline is enforced on a wall clock rather than by
    // counting timeout slices: `last_frame_at` advances on every
    // complete inbound frame, and a slice that expires with
    // `last_frame_at.elapsed() >= read_timeout` declares the session
    // dead. Slice-count accounting drifted (each slice is "roughly"
    // `io_read_slice` long, plus scheduling), so the deadline now
    // holds regardless of the configured slice size.
    let step_timeout = super::protocol::step_timeout(read_timeout);
    let read_timeout_ms_total = u64::try_from(read_timeout.as_millis()).unwrap_or(u64::MAX);
    let mut current_host = host_index(
        &hosts,
        &connected_addr
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone(),
    );
    let mut last_known_good_host = None;
    // Set by a failed login until the next one that succeeds.
    let mut next_host = None;

    // Originating disconnect carried across consecutive FAILED
    // redials. A rate-limited (`TooManyRequests`) or `ServerRestarting`
    // drop sets a long cooldown floor and a large attempt budget; if the
    // first redial after that drop fails before the reader is replaced
    // with a live stream, control returns to `'session` top with only the
    // dead, pre-drop `reader` to read from. That read can only time out
    // and re-derive a generic `TimedOut` (Transient) reason, which would
    // silently downgrade the class to the fast ladder and the smaller
    // budget. Holding the originating reason and cause here preserves the
    // class, and what the user is told, across the redial-failure streak.
    // It is `take`n at the top of each session: a live read on a
    // successfully reconnected session always re-derives a fresh drop, so
    // a genuinely new disconnect still overrides once the connection is
    // re-established.
    let mut pending_drop: Option<SessionDrop> = None;

    // The callers of subscribes still unanswered when the connection dropped,
    // by identity: each is answered from its identity's replayed subscribe.
    // Kept across sessions, so a replay cut short leaves them to the next.
    let mut waiting = HashMap::new();

    'session: loop {
        // Session-local liveness clock: starts at session entry so a
        // session that never delivers a frame still times out exactly
        // `read_timeout` after it began, and feeds the shared
        // `last_event_at_ns` operator-facing staleness clock.
        let mut last_frame_at = Instant::now();

        // A carried reason from a failed redial short-circuits the inner
        // read: the only `reader` available here is the dead pre-drop
        // stream, so reading it would waste a full `read_timeout` and emit
        // a spurious `TimedOut` Disconnected/Reconnecting pair before
        // re-deriving the wrong class. Honour the shutdown flag first, so a
        // carried reason can never wedge a shutting-down thread, then drive
        // the reconnect decision straight off the preserved reason instead of
        // the stale read. A
        // session that successfully reconnected has no carried reason, so
        // a live read on it always re-derives a fresh class below: the
        // carry only holds the class WHILE we are still failing to
        // re-establish the connection, never after.
        if pending_drop.is_some() && shutdown.load(Ordering::Relaxed) {
            break 'session;
        }

        // --- Inner read/write loop for one connection session ---
        // When the inner loop breaks, `disconnect` holds the reason and
        // the cause. A carried drop from a failed redial bypasses the read
        // so the stale dead stream is never re-read and the class is
        // preserved.
        let disconnect: SessionDrop = if let Some(carried) = pending_drop.take() {
            // The liveness clock belongs to the read path; the carried
            // branch never consults it but the binding must remain for the
            // read arm below.
            let _ = &last_frame_at;
            carried
        } else {
            'inner: loop {
                // --- Phase 1: Try to read a frame (short blocking read) ---
                let mut frames = UntilShutdown {
                    reader: &mut reader,
                    shutdown: &shutdown,
                };
                match read_frame_into_with_stall_timeout(&mut frames, &mut frame_buf, read_timeout)
                {
                    // Falls through to the drain, which sends what is queued and STOP.
                    Err(_) if shutdown.load(Ordering::Relaxed) => {}
                    Ok(FrameRead::SkippedUnknown) => {
                        // An unknown-code frame was consumed to stay aligned.
                        // Don't advance `last_frame_at` (an unknown frame is not
                        // liveness) and fall through, not `continue`, so queued
                        // commands still drain. But a flood of unknown frames
                        // returns each read before its timeout, so the read-timeout
                        // arm never fires: guard here too, no recognised frame
                        // within `read_timeout` means the session is dead, reconnect.
                        let quiet = last_frame_at.elapsed();
                        if quiet >= read_timeout {
                            let (reason, cause) =
                                client_drop(DisconnectCause::ReadTimeout(read_timeout));
                            tracing::warn!(
                                timeout_ms = read_timeout_ms_total,
                                quiet_ms = u64::try_from(quiet.as_millis()).unwrap_or(u64::MAX),
                                cause = ?cause,
                                "FPSS delivering only unknown frames past the read deadline; reconnecting",
                            );
                            if producer
                                .try_publish(|slot| {
                                    slot.event =
                                        FpssEventInternal::Control(StreamControl::Disconnected {
                                            reason,
                                            cause,
                                        });
                                })
                                .is_err()
                            {
                                dropped.fetch_add(1, Ordering::Relaxed);
                                tracing::warn!(
                                    target: "thetadatadx::fpss::io_loop",
                                    "ring full while publishing Disconnected (unknown-frame flood); dropped",
                                );
                            }
                            authenticated.store(false, Ordering::Release);
                            break 'inner (reason, cause);
                        }
                    }
                    Ok(FrameRead::Frame(code, payload_len)) => {
                        last_frame_at = Instant::now();
                        // One wall-clock read per frame: the staleness clock
                        // and the event's `received_at_ns`.
                        let received_at_ns = unix_nanos_now();
                        last_event_at_ns.store(
                            i64::try_from(received_at_ns).unwrap_or(i64::MAX),
                            Ordering::Relaxed,
                        );
                        // Anchor the stable-window clock on the FIRST frame
                        // of this session (idempotent thereafter). The
                        // per-class retry budget must NOT reset on every
                        // inbound frame: a session that drops after even a
                        // single heartbeat / control / data frame would
                        // then reset its budget and a flapping connection
                        // could reconnect forever. Instead the budget
                        // resets only once the connection has been
                        // continuously up for `reconnect_stable_window_secs`
                        // — enforced by `maybe_reset_after_stable()` on the
                        // next drop, which measures uptime from this anchor.
                        reconnect_state.note_data_received();

                        let mut primary = decode_frame(
                            code,
                            &frame_buf[..payload_len],
                            received_at_ns,
                            &authenticated,
                            &mut local_contracts,
                            &shutdown,
                            &mut delta_state,
                            |bar| {
                                if producer.try_publish(|slot| slot.event = bar).is_err() {
                                    dropped.fetch_add(1, Ordering::Relaxed);
                                }
                            },
                        );

                        // Correlate a subscription response to the subscribe it
                        // answers (by `req_id`) before publishing it. A rejecting
                        // response untracks the offending subscription so it is
                        // neither re-replayed on the next reconnect nor over-
                        // reported by `active_subscriptions()`; an accepting one
                        // simply clears the pending entry and keeps it tracked.
                        // An answer callers wait for goes to those callers only.
                        if let Some(FpssEventInternal::Control(StreamControl::ReqResponse {
                            req_id,
                            result,
                        })) = &primary
                            && apply_req_response(
                                *req_id,
                                *result,
                                &pending_subs,
                                &active_subs,
                                &active_full_subs,
                            )
                        {
                            primary = None;
                        }

                        // A permanent disconnect decided by the decoder ends
                        // this session: the reason is one `reconnect_delay`
                        // will not retry, so the loop leaves without entering
                        // the reconnect decision, and the terminal event is
                        // published here. Without it a consumer
                        // reads the session as still trying, for ever. It is
                        // published after the `Disconnected` it follows from,
                        // because nothing may follow the terminal event.
                        let permanent_drop = match &primary {
                            Some(FpssEventInternal::Control(StreamControl::Disconnected {
                                reason,
                                cause,
                            })) if reconnect_delay(*reason).is_none() => Some((*reason, *cause)),
                            _ => None,
                        };

                        if let Some(evt) = primary {
                            let reconnect_drop = reconnect_drop_for_decoded_event(&evt);
                            if producer
                                .try_publish(|slot| {
                                    slot.event = evt;
                                })
                                .is_err()
                            {
                                // Ring buffer full: consumer fell behind.
                                // Count the drop and keep reading — the
                                // alternative (blocking `publish`) would
                                // stall the TLS reader and cause the
                                // vendor session to drop on a slow
                                // user callback.
                                dropped.fetch_add(1, Ordering::Relaxed);
                            }
                            if let Some(session_drop) = reconnect_drop {
                                authenticated.store(false, Ordering::Release);
                                break 'inner session_drop;
                            }
                        }
                        if let Some(session_drop) = permanent_drop {
                            publish_exhausted!(session_drop, 0);
                            break 'session;
                        }
                    }
                    Ok(FrameRead::Eof) => {
                        // Clean EOF
                        let (reason, cause) = client_drop(DisconnectCause::ClosedByServer);
                        tracing::warn!(cause = ?cause, "FPSS connection closed by server");
                        if producer
                            .try_publish(|slot| {
                                slot.event =
                                    FpssEventInternal::Control(StreamControl::Disconnected {
                                        reason,
                                        cause,
                                    });
                            })
                            .is_err()
                        {
                            dropped.fetch_add(1, Ordering::Relaxed);
                            tracing::warn!(
                                target: "thetadatadx::fpss::io_loop",
                                "ring full while publishing Disconnected (closed by server); dropped",
                            );
                        }
                        authenticated.store(false, Ordering::Release);
                        break 'inner (reason, cause);
                    }
                    Err(ref e) if is_read_timeout(e) => {
                        let quiet = last_frame_at.elapsed();
                        if quiet >= read_timeout {
                            let (reason, cause) =
                                client_drop(DisconnectCause::ReadTimeout(read_timeout));
                            tracing::warn!(
                                timeout_ms = read_timeout_ms_total,
                                quiet_ms = u64::try_from(quiet.as_millis()).unwrap_or(u64::MAX),
                                cause = ?cause,
                                "FPSS read timed out (no frames inside the read deadline)",
                            );
                            if producer
                                .try_publish(|slot| {
                                    slot.event =
                                        FpssEventInternal::Control(StreamControl::Disconnected {
                                            reason,
                                            cause,
                                        });
                                })
                                .is_err()
                            {
                                dropped.fetch_add(1, Ordering::Relaxed);
                                tracing::warn!(
                                    target: "thetadatadx::fpss::io_loop",
                                    "ring full while publishing Disconnected (read timeout); dropped",
                                );
                            }
                            authenticated.store(false, Ordering::Release);
                            break 'inner (reason, cause);
                        }
                        // Otherwise, fall through to drain commands.
                    }
                    Err(e) => {
                        let (reason, cause) = client_drop(read_failure_cause(&e, read_timeout));
                        // A peer that went silent part-way through a frame
                        // is the read deadline expiring, not a broken
                        // socket, so it reads like the other deadline path
                        // rather than like an I/O failure.
                        if matches!(cause, DisconnectCause::ReadTimeout(_)) {
                            tracing::warn!(
                                error = %e,
                                cause = ?cause,
                                timeout_ms = read_timeout_ms_total,
                                "FPSS read timed out mid-frame (no progress inside the read deadline)",
                            );
                        } else {
                            tracing::error!(error = %e, cause = ?cause, "FPSS read error");
                        }
                        if producer
                            .try_publish(|slot| {
                                slot.event =
                                    FpssEventInternal::Control(StreamControl::Disconnected {
                                        reason,
                                        cause,
                                    });
                            })
                            .is_err()
                        {
                            dropped.fetch_add(1, Ordering::Relaxed);
                            tracing::warn!(
                                target: "thetadatadx::fpss::io_loop",
                                "ring full while publishing Disconnected (read error); dropped",
                            );
                        }
                        authenticated.store(false, Ordering::Release);
                        break 'inner (reason, cause);
                    }
                }

                // --- Phase 2: Drain command channel (non-blocking) ---
                // The frames leave together in one write at the end of the
                // drain, so a subscribe over a whole option chain is a few
                // sends rather than one per contract.
                //
                // The flag alone ends the session too: it is raised before
                // `Shutdown` is queued, and a full channel refuses `Shutdown`.
                // It is read before the drain, so the drain has every frame
                // queued ahead of it.
                let closing = shutdown.load(Ordering::Acquire);
                let mut stop_framed = false;
                let framed = loop {
                    match cmd_rx.try_recv() {
                        Ok(IoCommand::WriteFrame { code, payload }) => {
                            if let Err(e) = write_raw_frame_no_flush(&mut outbound, code, &payload)
                            {
                                break Err(e);
                            }
                        }
                        Err(std_mpsc::TryRecvError::Empty) if !closing => break Ok(()),
                        Ok(IoCommand::Shutdown) | Err(_) => {
                            tracing::debug!("sending STOP, I/O thread exiting");
                            shutdown.store(true, Ordering::Release);
                            stop_framed = true;
                            break write_raw_frame_no_flush(
                                &mut outbound,
                                StreamMsgType::Stop,
                                &protocol::build_stop_payload(),
                            );
                        }
                    }
                };
                if let Err(e) = framed.and_then(|()| send_all(reader.get_mut(), &mut outbound)) {
                    if shutdown.load(Ordering::Relaxed) {
                        // Best-effort STOP: the socket is about to be torn
                        // down anyway, so a failure is not actionable. Log it
                        // all the same, since silence would mask a half-closed
                        // socket or a full kernel buffer.
                        tracing::warn!(error = %e, "failed to send STOP frame on shutdown");
                        break 'session;
                    }
                    // A steady-state write failure means the socket's
                    // write side is broken. Reading on never recovers
                    // the queued subscribe/command that just failed, so
                    // escalate to reconnect immediately rather than
                    // deferring to the next read timeout. Mirror the
                    // disconnect-and-break shape the read-error and
                    // EOF branches use.
                    let (reason, cause) =
                        client_drop(DisconnectCause::WriteFailed(io_error_kind(&e)));
                    tracing::warn!(error = %e, cause = ?cause, "frame write failed; treating socket as broken and reconnecting");
                    if producer
                        .try_publish(|slot| {
                            slot.event = FpssEventInternal::Control(StreamControl::Disconnected {
                                reason,
                                cause,
                            });
                        })
                        .is_err()
                    {
                        dropped.fetch_add(1, Ordering::Relaxed);
                        tracing::warn!(
                            target: "thetadatadx::fpss::io_loop",
                            "ring full while publishing Disconnected (write error); dropped",
                        );
                    }
                    authenticated.store(false, Ordering::Release);
                    break 'inner (reason, cause);
                }
                if stop_framed {
                    break 'session;
                }
            }
        }; // end inner read loop (yields the session's reason + cause)

        // If shutdown was requested (explicit or channel disconnect), exit entirely.
        if shutdown.load(Ordering::Relaxed) {
            break 'session;
        }

        {
            let mut pending = pending_subs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            stream_down.store(true, Ordering::Relaxed);
            collect_waiting(&mut pending, &mut waiting);
        }

        // --- Reconnection decision ---
        let (reason, cause) = disconnect;

        let (delay, reconnect_attempt) = match &policy {
            ReconnectPolicy::Manual => {
                tracing::info!(reason = ?reason, cause = ?cause, "manual reconnect policy -- not reconnecting");
                publish_exhausted!(disconnect, 0);
                break 'session;
            }
            ReconnectPolicy::Auto(limits) => {
                // Permanent reasons short-circuit before consulting any
                // budget — no amount of retrying will fix bad credentials.
                let Some(class) = ReconnectAttemptLimits::class_for(reason) else {
                    tracing::error!(reason = ?reason, cause = ?cause, "permanent disconnect -- not reconnecting");
                    publish_exhausted!(disconnect, 0);
                    break 'session;
                };
                // Optional time-based reset BEFORE incrementing. A
                // session that ran cleanly for >= `stable_window`
                // before this drop earns a fresh budget across all
                // classes.
                if reconnect_state.maybe_reset_after_stable(limits) {
                    last_known_good_host = current_host;
                }
                let attempt = reconnect_state.record(class);
                let budget = limits.budget_for(class);
                // Two stop conditions, whichever trips first: the
                // per-class attempt budget and (for the classes it
                // applies to) the wall-clock envelope measured from
                // the first attempt of this consecutive-reconnect
                // sequence.
                let envelope_spent = ReconnectAttemptLimits::elapsed_budget_applies(class)
                    && !limits.max_elapsed.is_zero()
                    && reconnect_state.burst_elapsed() > limits.max_elapsed;
                if attempt > budget || envelope_spent {
                    let attempts_consumed = attempt - 1;
                    if envelope_spent {
                        tracing::error!(
                            attempts = attempts_consumed,
                            class = ?class,
                            cause = ?cause,
                            max_elapsed_ms =
                                u64::try_from(limits.max_elapsed.as_millis()).unwrap_or(u64::MAX),
                            "reconnect wall-clock envelope exhausted, giving up"
                        );
                    } else {
                        tracing::error!(
                            attempts = attempts_consumed,
                            class = ?class,
                            cause = ?cause,
                            "max reconnect attempts reached for this class, giving up"
                        );
                    }
                    publish_exhausted!(disconnect, attempts_consumed);
                    break 'session;
                }
                let delay = match class {
                    ReconnectAttemptClass::Transient => {
                        // Exponential ladder `wait_ms * 2^(n-1)`
                        // capped at `wait_max_ms`, then jittered.
                        let base = capped_exponential(
                            Duration::from_millis(wait_ms),
                            Duration::from_millis(wait_max_ms),
                            attempt,
                        );
                        jitter.sample(base)
                    }
                    ReconnectAttemptClass::ServerRestart => {
                        // Flat patient cadence for a pool bounce,
                        // jittered so a fleet spreads its retries.
                        let base = Duration::from_millis(wait_server_restart_ms);
                        jitter.sample(base)
                    }
                    ReconnectAttemptClass::RateLimited => {
                        // The floor is an upstream-instructed cooldown
                        // and must be honoured in full — jitter ADDS a
                        // window on top rather than sampling below the
                        // floor.
                        let floor = Duration::from_millis(wait_rate_limited_ms);
                        match jitter {
                            JitterMode::None => floor,
                            _ => {
                                floor
                                    + crate::backoff::uniform_duration(
                                        Duration::ZERO,
                                        RATE_LIMITED_JITTER_WINDOW,
                                    )
                            }
                        }
                    }
                };
                // Clip the cooldown to the remaining wall-clock envelope so a
                // long backoff cannot overshoot `max_elapsed`; the admission
                // check above only bounds when an attempt STARTS, not the sleep
                // that follows. Classes the envelope does not govern (rate-
                // limited, whose upstream cooldown must be honoured in full) are
                // left untouched, matching `envelope_spent` above.
                let delay = if ReconnectAttemptLimits::elapsed_budget_applies(class)
                    && !limits.max_elapsed.is_zero()
                {
                    delay.min(
                        limits
                            .max_elapsed
                            .saturating_sub(reconnect_state.burst_elapsed()),
                    )
                } else {
                    delay
                };
                (delay, attempt)
            }
            ReconnectPolicy::Custom(f) => {
                // Permanent reasons never reach the user closure —
                // no return value can turn a credential rejection
                // into a retry loop. This matches the `Auto` arm's
                // short-circuit and is part of the documented
                // `ReconnectPolicy::Custom` contract.
                if ReconnectAttemptLimits::class_for(reason).is_none() {
                    tracing::error!(reason = ?reason, cause = ?cause, "permanent disconnect -- not reconnecting");
                    publish_exhausted!(disconnect, 0);
                    break 'session;
                }
                // Custom policies bypass the split-budget enforcement
                // (no `Auto`-side budget check), and the user closure
                // receives the consecutive-transient attempt counter.
                // The `attempt` arg therefore reflects "how many
                // consecutive reconnects this session has issued for
                // non-permanent reasons", which is the natural input
                // for a user-supplied backoff curve. Rate-limited
                // (`TooManyRequests`) drops are NOT separately
                // counted on this path because a custom policy
                // already owns the per-reason delay decision and a
                // separate counter would force the user to merge
                // two attempt values to read total session pressure.
                //
                // Reset the consecutive-attempt counter after a stable
                // session BEFORE incrementing, mirroring the `Auto` arm.
                // Without this the counter grows monotonically for the
                // whole session life, so the closure's `attempt` would
                // not reflect the current consecutive burst and a
                // closure that gives up past a threshold would do so
                // earlier than intended after any prior reconnect.
                // Custom carries no per-class budget, so the standard
                // default stable window governs the reset cadence.
                reconnect_state.maybe_reset_after_stable(&ReconnectAttemptLimits::default());
                let attempt = reconnect_state.record(ReconnectAttemptClass::Transient);
                let decision = custom_decision_or_shutdown(f, reason, attempt, &shutdown);
                if shutdown.load(Ordering::Relaxed) {
                    break 'session;
                }
                let Some(d) = decision else {
                    tracing::info!(reason = ?reason, cause = ?cause, "custom policy returned None -- not reconnecting");
                    publish_exhausted!(disconnect, attempt - 1);
                    break 'session;
                };
                (d, attempt)
            }
        };

        // The just-dropped session's stable-window anchor has now been
        // consumed by the reconnect decision above (`maybe_reset_after_stable`
        // measured this session's uptime from it). Clear it here, once per
        // drop, so it cannot be re-read on a subsequent failed-redial cycle:
        // every redial that does not reach a fresh authenticated session
        // (dial failure, transient login rejection, replay write failure)
        // loops back to the reconnect decision with `pending_drop` carried,
        // and a stale anchor whose `elapsed()` only grows would re-fire the
        // stable-window reset on each such cycle — re-zeroing the per-class
        // counter and the envelope anchor and so defeating both the attempt
        // budget and the `max_elapsed` envelope (`ReconnectsExhausted` would
        // never fire). The anchor re-arms on the FIRST frame of the next
        // session via `note_data_received()`, so a redial that succeeds and
        // then stays up past the stable window still earns its one reset.
        reconnect_state.last_data_at = None;

        // Emit Reconnecting event before sleeping.
        let delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
        tracing::info!(
            reason = ?reason,
            cause = ?cause,
            attempt = reconnect_attempt,
            delay_ms,
            "auto-reconnecting FPSS"
        );
        metrics::counter!("thetadatadx.fpss.reconnects").increment(1);
        if producer
            .try_publish(|slot| {
                slot.event = FpssEventInternal::Control(StreamControl::Reconnecting {
                    reason,
                    cause,
                    attempt: reconnect_attempt,
                    delay_ms,
                });
            })
            .is_err()
        {
            dropped.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                target: "thetadatadx::fpss::io_loop",
                "ring full while publishing Reconnecting; dropped",
            );
        }

        // Shutdown-responsive cooldown: sleep in short slices so a
        // `shutdown()` raised mid-cooldown wakes the thread within
        // ~100 ms instead of parking it for a full rate-limited
        // 130 s+ delay.
        sleep_until_or_shutdown(delay, &shutdown);

        if shutdown.load(Ordering::Relaxed) {
            break 'session;
        }

        // Discard commands queued against the dead session BEFORE
        // dialling the new one: stale heartbeats would land on a
        // fresh peer as a meaningless inbound burst, and stale
        // subscribe frames would duplicate the paced replay below
        // (the subscription sets are the source of truth for replay).
        // `Shutdown` must survive the drain.
        if drain_stale_queued_writes(&cmd_rx, &shutdown) {
            break 'session;
        }

        // --- Attempt new TLS connection and re-authenticate ---
        // Try the most recent host that survived the stable window first,
        // or the one after a host that took the connection but not the login,
        // then the hosts after it. Cold connects and unstable sessions start
        // at the first declared host.
        let new_stream = {
            let ordered_hosts = connection::order_hosts(&hosts, next_host.or(last_known_good_host));
            let ordered: Vec<(&str, u16)> = ordered_hosts
                .iter()
                .map(|(host, port)| (host.as_str(), *port))
                .collect();
            // Bounded, so the re-auth write cannot wedge the I/O thread
            // against a peer that has stopped draining its socket.
            connection::connect_to_servers(
                &ordered,
                connect_timeout,
                step_timeout,
                step_timeout,
                keepalive,
                &shutdown,
            )
        };

        let (mut new_stream, new_addr) = match new_stream {
            Ok((s, addr)) => {
                tracing::info!(server = %addr, "reconnected to FPSS server");
                (s, addr)
            }
            Err(e) => {
                tracing::warn!(error = %e, "reconnection failed, will retry");
                // Loop around to try again. The per-class counter was
                // already incremented on the reconnection-decision
                // branch above and will be re-incremented on the next
                // failure-with-reason cycle through the loop. Carry the
                // originating reason so the next cycle re-derives the same
                // class (floor + budget) rather than reading the dead
                // stream and downgrading to a generic TimedOut.
                pending_drop = Some(disconnect);
                continue 'session;
            }
        };

        // Re-authenticate on the new stream.
        let cred_payload = match build_login_payload(&creds) {
            Ok(p) => p,
            Err(e) => {
                // Oversized credentials are a fatal configuration error, not a
                // transient I/O fault: retrying cannot make them fit. Surface
                // it and abandon the reconnect loop rather than spinning.
                tracing::error!(error = %e, "credentials payload invalid; aborting reconnect");
                break 'session;
            }
        };
        // Write the credentials from the `Zeroizing` buffer directly rather than
        // moving the cleartext into a `Frame`, so the secret bytes are wiped on
        // drop instead of lingering in a frame-owned `Vec`.
        if let Err(e) = write_raw_frame(&mut new_stream, StreamMsgType::Credentials, &cred_payload)
        {
            tracing::warn!(error = %e, "failed to send credentials on reconnect");
            next_host = host_after(&hosts, &new_addr);
            // Reader is still the dead pre-drop stream here; carry the
            // class so the next cycle keeps its floor + budget.
            pending_drop = Some(disconnect);
            continue 'session;
        }

        let mut reconnect_pending_control: Vec<StreamControl> = Vec::new();
        // Pass the shutdown flag so a teardown raised while the server keeps the
        // handshake alive with pre-METADATA heartbeats (which reset the stall
        // timeout) is observed inside the login read loop. On break-out the
        // `Err` arm below carries the reason and `continue 'session`, whose top
        // re-checks shutdown and exits, instead of joining the I/O thread
        // forever.
        let login_result = match wait_for_login(
            &mut new_stream,
            &mut reconnect_pending_control,
            step_timeout,
            Some(&shutdown),
        ) {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, "login failed on reconnect");
                next_host = host_after(&hosts, &new_addr);
                // Reader is still the dead pre-drop stream here; carry the
                // class so the next cycle keeps its floor + budget.
                pending_drop = Some(disconnect);
                continue 'session;
            }
        };

        let new_permissions = match login_result {
            LoginResult::Success(p) => {
                tracing::info!(permissions = %p, "re-authenticated on reconnect");
                p
            }
            LoginResult::Disconnected(rejection) => {
                // The server described this one itself, so the drop it
                // produces is a server-sent rejection with the server's
                // own code, not the originating drop carried in
                // `disconnect`.
                let rejection = (rejection, DisconnectCause::ServerSent);
                let (reason, cause) = rejection;
                if matches!(
                    reason,
                    RemoveReason::InvalidCredentials
                        | RemoveReason::InvalidLoginValues
                        | RemoveReason::InvalidCredentialsNullUser
                ) {
                    tracing::warn!(
                        "FPSS login failed. If your password contains special characters, \
                         try URL-encoding them."
                    );
                }
                tracing::warn!(reason = ?reason, cause = ?cause, "server rejected login on reconnect");
                // Permanent rejection -- mirror the initial-login
                // `connect_with_stream` behaviour instead of burning
                // MAX_RECONNECT_ATTEMPTS cycles of Disconnected /
                // Reconnecting noise. `reconnect_delay(reason).is_none()`
                // is the single source of truth for "no amount of
                // retrying will fix this"; see `fpss/session.rs` for the
                // enumerated set (InvalidCredentials, InvalidLoginValues,
                // InvalidLoginSize, AccountAlreadyConnected, FreeAccount,
                // ServerUserDoesNotExist, InvalidCredentialsNullUser).
                if reconnect_delay(reason).is_none() {
                    tracing::error!(
                        reason = ?reason,
                        "permanent login rejection on reconnect -- exiting I/O loop"
                    );
                    if producer
                        .try_publish(|slot| {
                            slot.event = FpssEventInternal::Control(StreamControl::Disconnected {
                                reason,
                                cause,
                            });
                        })
                        .is_err()
                    {
                        dropped.fetch_add(1, Ordering::Relaxed);
                        tracing::warn!(
                            target: "thetadatadx::fpss::io_loop",
                            "ring full while publishing permanent-rejection Disconnected; dropped",
                        );
                    }
                    // Same terminal-event contract as the budget /
                    // permanent paths above: recovery has stopped for
                    // a non-user-initiated cause. The login rejection
                    // is the one operators need, not the drop that
                    // started the reconnect.
                    publish_exhausted!(rejection, reconnect_attempt);
                    shutdown.store(true, Ordering::Release);
                    break 'session;
                }
                // Transient login rejection. The server just handed us a
                // fresh, authoritative reason (e.g. ServerRestarting /
                // TooManyRequests); carry THAT class forward rather than
                // the originating drop's, so the next cycle's floor +
                // budget reflect the most recent server signal instead of
                // a stale read's generic TimedOut.
                pending_drop = Some(rejection);
                next_host = host_after(&hosts, &new_addr);
                continue 'session;
            }
        };

        // Record the address that just accepted the login so the next
        // reconnect tries it first, and so `last_connected_addr()` on
        // the owning client reflects the live session.
        *connected_addr
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = new_addr.clone();
        current_host = host_index(&hosts, &new_addr);
        next_host = None;

        // Set the short I/O read timeout on the new stream so the io
        // loop can drain commands between reads. Matches the
        // initial-connect path in `StreamingClient::connect_with_stream`.
        if let Err(e) = new_stream.sock.set_read_timeout(Some(io_read_slice)) {
            tracing::warn!(error = %e, "failed to set read timeout on reconnect");
            // The new stream never became the live `reader` (that swap is
            // below), so the next cycle would re-read the dead pre-drop
            // stream. Carry the class to keep its floor + budget.
            pending_drop = Some(disconnect);
            continue 'session;
        }

        // Clear delta state -- fresh connection means fresh deltas.
        delta_state.clear();
        local_contracts.clear();

        // The frame reader holds no cross-call state: each read consumes one
        // complete frame from a header boundary, so a mid-frame disconnect
        // leaves no residue for the reborn reader to desync on. The
        // "a new connection always begins at a frame boundary" invariant
        // holds by construction.

        // Fresh authenticated session. The stable-window anchor was already
        // cleared once at the reconnect decision (see `last_data_at = None`
        // after the policy match), so it is `None` here and re-arms on the
        // FIRST frame of THIS session via `note_data_received()`. The check
        // on the NEXT drop then measures uptime from this session's first
        // frame, not the previous session's. Counters stay live (the budget
        // was just decremented to permit this attempt); they reset only if
        // the new session stays up past `stable_window`.

        // The session is NOT marked live yet. `authenticated` stays
        // `false` (the inner read loop cleared it on the drop that
        // started this reconnect) until the replay below — re-subscribe
        // plus the queued-command drain — is proven on the fresh socket.
        // A reconnect dial can hand back a socket that accepts the login
        // but breaks on the very next write; flipping `authenticated`
        // here would let `decode_frame` and the command path treat that
        // broken socket as live and accept commands until a later read
        // timeout, instead of re-entering reconnect immediately. The
        // reconnect-success events (`LoginSuccess` / `Reconnected`) are
        // published from the same post-replay point so they never
        // announce a session that the replay then proved dead.

        // Replace the reader with the new stream so the replay writes
        // below target the fresh socket.
        reader = BufReader::new(new_stream);

        // Re-subscribe all active subscriptions on the new connection.
        // The METADATA handler iterates activeQuotes + activeTrades and
        // re-sends each. Without this, the server accepts the login but
        // receives no subscribe commands → data stops flowing.
        //
        // The replay is PACED: frames are written in bursts of
        // `replay_burst_size`, each burst flushed and followed by a
        // jittered `replay_pace_ms` pause. A large subscription set is
        // thereby spread over wall-clock time instead of being handed
        // to a recovering server as one syscall-sized burst — and a
        // fleet of reconnecting clients additionally de-phases through
        // the ±20% pause jitter.
        //
        // Snapshot the tracked sets and clear stale pending correlations under
        // a single held `pending_subs` lock, then drop it before any network
        // I/O (holding it during writes would stall concurrent
        // subscribe/unsubscribe calls). A new session invalidates every
        // previously allocated `req_id`, so prior-session correlations can
        // never be answered; a caller waiting on one moves to `waiting`, to
        // be answered from the replay. This snapshot+clear is serialized
        // against every identity mutation, which each hold `pending_subs`
        // across their tracked set change AND their wire send
        // (`track_inflight_subscribe` /
        // `send_then_untrack_on_unsubscribe`): a subscribe either completes
        // (tracked and its frame enqueued) or rolls back entirely before this
        // replay observes it, so this replay can never snapshot a half-applied
        // subscribe or race a rollback for a frame it is about to re-send.
        // Collapse each surviving entry's reference count to one live reference
        // in the same critical section that clears pending. Prior-session
        // subscribe references are void (their correlations are cleared here and
        // can never be answered), and this replay re-subscribes each tracked
        // identity exactly once, so exactly one reference is live afterward.
        // Without this collapse a pre-reconnect count above one (a server that
        // accepted a duplicate subscribe) would survive a single post-reconnect
        // server rejection and keep replaying a dead subscription forever.
        let (subs_snapshot, full_subs_snapshot) = {
            let mut pending = pending_subs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let subs_snapshot = {
                let mut subs = active_subs
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                for (refs, _) in subs.values_mut() {
                    *refs = 1;
                }
                in_subscribe_order(&subs)
            };
            let full_subs_snapshot = {
                let mut full = active_full_subs
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                for (refs, _) in full.values_mut() {
                    *refs = 1;
                }
                in_subscribe_order(&full)
            };
            // Discard every command still queued from BEFORE this snapshot,
            // under the same held `pending_subs` lock. A subscribe/unsubscribe
            // records its tracked-set change and enqueues its frame atomically
            // under `pending_subs` (`track_inflight_subscribe` /
            // `send_then_untrack_on_unsubscribe`), so any frame drained here had
            // its effect captured in the snapshots above and will be re-driven
            // by the paced replay (the tracked set is the source of truth).
            // Leaving such a frame for the post-replay drain would duplicate the
            // replay AND — its correlation cleared just below — leave that
            // duplicate live-but-uncorrelated on the wire, so a rejection of the
            // replayed `req_id` could drop a subscription the queued frame kept
            // live. Draining here, while holding `pending_subs`, cleanly splits
            // the timeline: a command whose frame is NOT drained here landed
            // after this snapshot, is absent from it, and is correctly
            // written-and-correlated by the post-replay drain instead.
            drain_stale_queued_writes(&cmd_rx, &shutdown);
            collect_waiting(&mut pending, &mut waiting);
            stream_down.store(false, Ordering::Relaxed);
            (subs_snapshot, full_subs_snapshot)
        };
        if shutdown.load(Ordering::Relaxed) {
            break 'session;
        }

        let mut pacer = ReplayPacer::new(replay_burst_size, replay_pace_ms);
        let writer = reader.get_mut();
        outbound.clear();
        for ((kind, contract), snapshot_gen) in &subs_snapshot {
            // Allocate a fresh req_id per re-subscribe so the server's
            // `ReqResponse` events on the reconnected session carry
            // correlatable ids — `-1` is indistinguishable from a
            // manual subscribe and breaks user-side correlation.
            let req_id = super::wire_req_id(next_req_id.fetch_add(1, Ordering::Relaxed));
            let payload = match protocol::build_subscribe_payload(req_id, contract) {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!(error = %e, contract = %contract, "skipping re-subscribe; contract no longer encodes");
                    continue;
                }
            };
            let code = kind.subscribe_code();
            if let Err(e) = write_raw_frame_no_flush(&mut outbound, code, &payload) {
                tracing::warn!(error = %e, contract = %contract, req_id, "skipping re-subscribe; it does not fit a frame");
                continue;
            }
            let identity = super::protocol::PendingSub::Contract(*kind, contract.clone());
            let answered = waiting.remove(&identity).unwrap_or_default();
            track_replay_correlation_if_tracked(
                &pending_subs,
                &active_subs,
                *kind,
                contract,
                *snapshot_gen,
                req_id,
                identity,
                answered,
            );
            tracing::debug!(kind = ?kind, contract = %contract, req_id, "re-subscribed on auto-reconnect");
            if let Err(e) = pacer.frame_written(writer, &mut outbound, &shutdown) {
                tracing::warn!(error = %e, "re-subscribe burst flush failed; treating socket as broken and reconnecting");
                pending_drop = Some(disconnect);
                continue 'session;
            }
            if shutdown.load(Ordering::Relaxed) {
                break 'session;
            }
        }
        for ((kind, sec_type), snapshot_gen) in &full_subs_snapshot {
            let req_id = super::wire_req_id(next_req_id.fetch_add(1, Ordering::Relaxed));
            let payload = protocol::build_full_type_subscribe_payload(req_id, *sec_type);
            let code = kind.subscribe_code();
            if let Err(e) = write_raw_frame_no_flush(&mut outbound, code, &payload) {
                tracing::warn!(error = %e, sec_type = ?sec_type, req_id, "skipping re-subscribe; it does not fit a frame");
                continue;
            }
            let identity = super::protocol::PendingSub::Full(*kind, *sec_type);
            let answered = waiting.remove(&identity).unwrap_or_default();
            track_replay_correlation_if_tracked(
                &pending_subs,
                &active_full_subs,
                *kind,
                sec_type,
                *snapshot_gen,
                req_id,
                identity,
                answered,
            );
            tracing::debug!(kind = ?kind, sec_type = ?sec_type, req_id, "re-subscribed full-type on auto-reconnect");
            if let Err(e) = pacer.frame_written(writer, &mut outbound, &shutdown) {
                tracing::warn!(error = %e, "re-subscribe burst flush failed; treating socket as broken and reconnecting");
                pending_drop = Some(disconnect);
                continue 'session;
            }
            if shutdown.load(Ordering::Relaxed) {
                break 'session;
            }
        }
        // A caller still waiting had its subscription removed meanwhile, so
        // the replay sent nothing the server would answer.
        waiting.clear();

        // Drain any commands that queued up during reconnection (subscribe, ping, etc.)
        // and send them over the new connection.
        loop {
            match cmd_rx.try_recv() {
                Ok(IoCommand::WriteFrame { code, payload }) => {
                    if let Err(e) = write_raw_frame_no_flush(&mut outbound, code, &payload) {
                        tracing::warn!(error = %e, "dropping a queued command; it does not fit a frame");
                    }
                }
                Ok(IoCommand::Shutdown) => {
                    let stop_payload = protocol::build_stop_payload();
                    // Best-effort STOP on the reconnect-path queued
                    // command drain. Mirror the diagnostic treatment in
                    // the primary shutdown branch above: log the error so
                    // half-closed sockets and kernel buffer exhaustion
                    // are observable in traces.
                    if let Err(e) =
                        write_raw_frame_no_flush(&mut outbound, StreamMsgType::Stop, &stop_payload)
                            .and_then(|()| send_all(writer, &mut outbound))
                    {
                        tracing::warn!(
                            error = %e,
                            "failed to send STOP frame on reconnect-path shutdown"
                        );
                    }
                    shutdown.store(true, Ordering::Release);
                    break;
                }
                Err(std_mpsc::TryRecvError::Empty) => break,
                Err(std_mpsc::TryRecvError::Disconnected) => {
                    shutdown.store(true, Ordering::Release);
                    break;
                }
            }
        }

        // The final partial burst, which the pacer did not flush, leaves with
        // the queued frames. A failure here means the socket broke after the
        // last write, so escalate to reconnect rather than continuing onto a
        // session whose replay never reached the server.
        if let Err(e) = send_all(writer, &mut outbound) {
            tracing::warn!(error = %e, "re-subscribe batch flush failed; treating socket as broken and reconnecting");
            pending_drop = Some(disconnect);
            continue 'session;
        }

        if shutdown.load(Ordering::Relaxed) {
            break 'session;
        }

        // Replay is proven on the fresh socket: re-subscribe and the
        // queued-command drain were both flushed without error. ONLY now is
        // the session marked live and the success announced. Doing this here
        // (rather than right after login) is the invariant that keeps a
        // socket which accepted the login but broke on the next write from
        // ever looking live: on any replay/drain failure above the code
        // re-enters reconnect with `authenticated` still `false`, so
        // `decode_frame` and the command path never treat the broken socket
        // as authenticated, and no `LoginSuccess` / `Reconnected` is
        // published for a session the replay disproved.
        authenticated.store(true, Ordering::Release);
        // The handshake + replay just exchanged frames — feed the
        // staleness clock so `millis_since_last_event()` reflects the live
        // session immediately.
        last_event_at_ns.store(
            i64::try_from(unix_nanos_now()).unwrap_or(i64::MAX),
            Ordering::Relaxed,
        );

        // Publish reconnection events. Drain every handshake-time typed
        // control frame (`Connected` / `Ping` / `ReconnectedServer` /
        // `Restart`) in wire order before `LoginSuccess`, so the event
        // order matches the fresh-session bootstrap. Every publish is
        // non-blocking so a saturated ring never wedges the io_loop's
        // reconnect path.
        for ctrl in reconnect_pending_control.drain(..) {
            if producer
                .try_publish(|slot| {
                    slot.event = FpssEventInternal::Control(ctrl);
                })
                .is_err()
            {
                dropped.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(
                    target: "thetadatadx::fpss::io_loop",
                    "ring full while publishing post-reconnect control frame; dropped",
                );
            }
        }
        if producer
            .try_publish(|slot| {
                slot.event = FpssEventInternal::Control(StreamControl::LoginSuccess {
                    permissions: new_permissions,
                });
            })
            .is_err()
        {
            dropped.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                target: "thetadatadx::fpss::io_loop",
                "ring full while publishing post-reconnect LoginSuccess; dropped",
            );
        }
        if producer
            .try_publish(|slot| {
                slot.event = FpssEventInternal::Control(StreamControl::Reconnected);
            })
            .is_err()
        {
            dropped.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                target: "thetadatadx::fpss::io_loop",
                "ring full while publishing Reconnected; dropped",
            );
        }

        // Continue 'session loop: the inner read/write loop will run on the new stream.
    } // end 'session loop

    // Nobody reads the answers any more, so every caller still waiting for one
    // is released. The command receiver goes first: a subscribe racing this end
    // is then refused, and rolls its own entry back. During an outage a request
    // is taken without that channel, so the outage ends here too.
    drop(cmd_rx);
    {
        let mut pending = pending_subs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        stream_down.store(false, Ordering::Relaxed);
        pending.clear();
    }

    // Dropping the producer at scope exit stores the shutdown sequence
    // on the ring. The caller's consumer loop (`StreamingClient::next_event`
    // / `poll_batch` / `for_each` / `Iterator for &StreamingClient`) observes
    // `Polling::Shutdown` once it has drained every published event.
    drop(producer);
    tracing::debug!("fpss-io thread exiting");
}

/// Build the ring producer + poller.
///
/// Constructs the single-producer ring in polling mode, so
/// **no** consumer thread is spawned and **no** intermediate
/// queue is allocated. The returned producer is moved into the I/O
/// thread; the returned `EventPoller` is bundled into the assembled
/// `StreamingClient` and drained by `next_event` / `poll_batch` /
/// `for_each` / the `Iterator for &StreamingClient` impl.
///
/// `cursors` is the shared occupancy cursor pair: the returned
/// producer records every successfully published sequence into it,
/// and the consumer drain records batch completions, so
/// `StreamingClient::ring_occupancy` can sample in-flight depth.
///
/// Dropping the producer at io_loop exit stores the shutdown sequence
/// on the ring; the consumer side then drains every published event
/// and signals shutdown once it reaches that sequence — the EOF-drain guarantee.
pub(crate) fn build_poller_producer(
    ring_size: usize,
    cursors: Arc<RingCursors>,
    wait_strategy: AdaptiveWaitStrategy,
) -> (
    impl RingProducer,
    EventPoller<RingEvent, SingleProducerBarrier>,
) {
    let factory = RingEvent::default;
    // The disruptor builder is generic over `W: WaitStrategy` but erases
    // the concrete strategy type once built — `EventPoller<RingEvent,
    // SingleProducerBarrier>` does not name `W` — so swapping the
    // strategy preset never changes the poller or producer return types
    // and the public ring API stays stable.
    //
    // Polling mode (`new_event_poller`) spawns no processor thread: the
    // consumer IS the caller's own thread driving `next_event` /
    // `for_each`, so the builder's thread-name / core-affinity settings
    // would have no thread to apply to. Consumer-core pinning is applied
    // on the real drain thread instead — see
    // [`super::super::affinity::pin_consumer_thread`] and its call sites
    // in `StreamingClient::for_each_scoped` / `next_event`.
    let (poller, builder) =
        build_single_producer(ring_size, factory, wait_strategy).new_event_poller();
    (SequencedProducer::new(builder.build(), cursors), poller)
}

/// Current wall-clock time as UNIX nanoseconds, saturating at `u64::MAX`.
/// Feeds every event's `received_at_ns` and, clamped into `i64`, the shared
/// `last_event_at_ns` staleness clock (`0` = never).
///
/// On clock skew (`SystemTime::now()` before UNIX_EPOCH, possible on a
/// misconfigured host or a virtualised guest with a buggy paravirtual
/// clock) this returns `0` and emits a rate-limited warning, so consumers
/// can tell the skew sentinel from a genuine epoch-zero timestamp.
fn unix_nanos_now() -> u64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => u64::try_from(d.as_nanos()).unwrap_or(u64::MAX),
        Err(e) => {
            static FAIL_COUNT: AtomicU64 = AtomicU64::new(0);
            let prev = FAIL_COUNT.fetch_add(1, Ordering::Relaxed);
            // Rate-limit at 1024 to match the panic-count warn cadence.
            if prev.is_multiple_of(1024) {
                tracing::warn!(
                    target: "thetadatadx::fpss::io_loop",
                    failure_count = prev + 1,
                    error = %e,
                    "SystemTime::now() returned a time before UNIX_EPOCH; \
                     timestamps fall back to 0 -- check host clock configuration",
                );
            }
            0
        }
    }
}

/// Sleep for `delay`, waking within ~100 ms of `shutdown` being
/// raised.
///
/// The reconnect cooldowns reach 130 s+ on the rate-limited class; an
/// uninterruptible `thread::sleep` there would pin a shutting-down
/// process for the full cooldown, and an operator who concludes the
/// process is hung will SIGKILL it — leaking the TCP socket until the
/// OS-level timeout. Sleeping in bounded slices caps the
/// shutdown-observation latency regardless of how long the cooldown
/// grows.
fn sleep_until_or_shutdown(delay: Duration, shutdown: &AtomicBool) {
    const SLICE: Duration = Duration::from_millis(100);
    // `None` when `delay` runs past the clock's range: wait until shutdown.
    let deadline = Instant::now().checked_add(delay);
    loop {
        if shutdown.load(Ordering::Relaxed) {
            return;
        }
        let remaining = deadline.map_or(SLICE, |d| d.saturating_duration_since(Instant::now()));
        if remaining.is_zero() {
            return;
        }
        thread::sleep(SLICE.min(remaining));
    }
}

/// Ask a `Custom` reconnect policy for its decision, abandoning the wait
/// within ~100 ms of `shutdown` being raised.
///
/// The closure runs on its own thread because it may be waiting on a thread
/// that is itself waiting on this one. The TypeScript policy queues its
/// callback onto the Node main thread, and a stop issued from that thread
/// joins the streaming threads synchronously: called inline, the decision and
/// the stop each waited for the other until the binding's own 30 s timeout,
/// freezing the Node event loop for the whole window. An abandoned closure
/// finishes on its own and its answer is discarded. A closure that panics
/// yields `None`, stopping the reconnects.
fn custom_decision_or_shutdown(
    policy: &Arc<dyn Fn(RemoveReason, u32) -> Option<Duration> + Send + Sync>,
    reason: RemoveReason,
    attempt: u32,
    shutdown: &AtomicBool,
) -> Option<Duration> {
    const SLICE: Duration = Duration::from_millis(100);
    let (tx, rx) = std_mpsc::sync_channel(1);
    let worker_policy = Arc::clone(policy);
    let spawned = thread::Builder::new()
        .name("thetadatadx-reconnect-decision".into())
        .spawn(move || {
            let _ = tx.send(worker_policy(reason, attempt));
        });
    if spawned.is_err() {
        // No thread to spare: decide inline.
        return policy(reason, attempt);
    }
    loop {
        match rx.recv_timeout(SLICE) {
            Ok(decision) => return decision,
            Err(std_mpsc::RecvTimeoutError::Timeout) if !shutdown.load(Ordering::Relaxed) => {}
            Err(_) => return None,
        }
    }
}

/// Jittered pause between subscription-replay bursts: ±20 % around the
/// configured pace so a fleet of reconnecting clients does not flush
/// replay bursts in phase. Returns [`Duration::ZERO`] for a zero pace.
fn replay_pause(pace: Duration) -> Duration {
    if pace.is_zero() {
        return Duration::ZERO;
    }
    let lo = pace.mul_f64(0.8);
    let hi = pace.mul_f64(1.2);
    crate::backoff::uniform_duration(lo, hi)
}

/// Burst accounting for the post-reconnect subscription replay.
///
/// Counts frames gathered via [`ReplayPacer::frame_written`]; when a
/// burst fills, sends it and pauses for a jittered [`replay_pause`]
/// (shutdown-responsive). The caller sends the final partial burst.
struct ReplayPacer {
    burst_size: u32,
    pace: Duration,
    written_in_burst: u32,
}

impl ReplayPacer {
    fn new(burst_size: u32, pace_ms: u64) -> Self {
        Self {
            // A zero burst size would never flush; clamp to 1 (the
            // config validator rejects 0 up front, this is the
            // belt-and-braces guard for direct builder callers).
            burst_size: burst_size.max(1),
            pace: Duration::from_millis(pace_ms),
            written_in_burst: 0,
        }
    }

    /// Account one gathered frame; on a full burst, send `frames` + pause.
    ///
    /// Returns `Err` if the send fails, which means the
    /// reconnected socket is broken, so the caller re-enters the reconnect
    /// loop rather than pacing out a replay the server never received.
    fn frame_written<W: Write>(
        &mut self,
        writer: &mut W,
        frames: &mut Vec<u8>,
        shutdown: &AtomicBool,
    ) -> Result<(), Error> {
        self.written_in_burst += 1;
        if self.written_in_burst < self.burst_size {
            return Ok(());
        }
        self.written_in_burst = 0;
        send_all(writer, frames)?;
        if !self.pace.is_zero() {
            sleep_until_or_shutdown(replay_pause(self.pace), shutdown);
        }
        Ok(())
    }
}

/// Per-class consecutive-reconnect counters with a stable-window reset
/// driven from the read-side's last-frame timestamp, plus the
/// wall-clock anchor for the reconnect envelope.
struct ReconnectCounters {
    transient: u32,
    rate_limited: u32,
    server_restart: u32,
    /// Wall-clock instant of the FIRST successful frame read on the
    /// current session; `None` until that frame arrives and reset to
    /// `None` at the start of every new session. Anchors the
    /// stable-window uptime measurement: `last_data_at.elapsed()` at the
    /// next drop is how long the session ran, so the budget resets only
    /// after a genuinely stable connection rather than on first data.
    last_data_at: Option<Instant>,
    /// Instant of the first attempt in the current
    /// consecutive-reconnect sequence; `None` outside a sequence.
    /// Anchors the `max_elapsed` envelope.
    burst_started_at: Option<Instant>,
}

impl ReconnectCounters {
    fn new() -> Self {
        Self {
            transient: 0,
            rate_limited: 0,
            server_restart: 0,
            last_data_at: None,
            burst_started_at: None,
        }
    }

    /// Record the first successful frame read on the current session.
    /// Idempotent within a session: only the FIRST frame arms the
    /// anchor, so `last_data_at.elapsed()` measures continuous uptime
    /// from the moment data began flowing — the quantity the
    /// stable-window check compares against `stable_window`. Subsequent
    /// frames do not push the anchor forward (that would make the check
    /// measure inter-frame quiet time instead of uptime). The per-session
    /// reset to `None` happens on the reconnect path before a new session
    /// begins delivering data.
    fn note_data_received(&mut self) {
        self.last_data_at.get_or_insert_with(Instant::now);
    }

    /// Zero every per-class counter and end the current reconnect
    /// sequence (envelope anchor).
    fn reset_counters(&mut self) {
        self.transient = 0;
        self.rate_limited = 0;
        self.server_restart = 0;
        self.burst_started_at = None;
    }

    /// Decide whether the connection that just disconnected ran long
    /// enough to be considered "stable" — if so, reset all counters
    /// before scheduling the next attempt. "Stable" means the session
    /// delivered at least one frame (so `last_data_at` is armed) and
    /// then stayed up for at least `stable_window` measured from that
    /// first frame. A session that drops sooner keeps the running
    /// per-class count, so a connection that flaps after a single frame
    /// continues to consume — and eventually exhausts — its retry budget
    /// rather than resetting it on every short-lived cycle.
    fn maybe_reset_after_stable(&mut self, limits: &ReconnectAttemptLimits) -> bool {
        if let Some(t) = self.last_data_at
            && t.elapsed() >= limits.stable_window
        {
            self.reset_counters();
            return true;
        }
        false
    }

    /// Wall-clock time since the first attempt of the current
    /// consecutive-reconnect sequence. Zero outside a sequence.
    fn burst_elapsed(&self) -> Duration {
        self.burst_started_at
            .map_or(Duration::ZERO, |t| t.elapsed())
    }

    /// Increment the counter for `class` and return the new attempt
    /// number (1-based after increment). The first record of a
    /// sequence anchors the wall-clock envelope.
    fn record(&mut self, class: ReconnectAttemptClass) -> u32 {
        if self.burst_started_at.is_none() {
            self.burst_started_at = Some(Instant::now());
        }
        match class {
            ReconnectAttemptClass::Transient => {
                self.transient = self.transient.saturating_add(1);
                self.transient
            }
            ReconnectAttemptClass::RateLimited => {
                self.rate_limited = self.rate_limited.saturating_add(1);
                self.rate_limited
            }
            ReconnectAttemptClass::ServerRestart => {
                self.server_restart = self.server_restart.saturating_add(1);
                self.server_restart
            }
        }
    }
}

/// Check if an error is a transient read condition that should drain
/// commands and retry rather than tear the connection down.
///
/// Delegates to [`super::framing::is_transient_read`] for the kind
/// classification so all three FPSS read sites (this loop, mid-header,
/// mid-payload) share one definition. Recognises `WouldBlock`,
/// `TimedOut`, and Windows `ERROR_IO_PENDING` (raw OS 997, surfaced as
/// `ErrorKind::Uncategorized` by `std`).
fn is_read_timeout(e: &Error) -> bool {
    match e {
        Error::Io(io_err) => super::framing::is_transient_read(io_err),
        _ => false,
    }
}

/// Send the gathered `frames` in one write and empty the buffer; nothing when
/// there are none.
fn send_all<W: Write>(writer: &mut W, frames: &mut Vec<u8>) -> Result<(), Error> {
    if !frames.is_empty() {
        writer.write_all(frames)?;
        writer.flush()?;
        frames.clear();
    }
    Ok(())
}

/// The I/O error kind a failed write reports to the user.
///
/// A framing failure is not always an I/O error: a truncated or
/// malformed frame arrives as a protocol error with no kind of its own,
/// and `Other` is what `std` itself uses for a failure that fits none of
/// its kinds.
fn io_error_kind(e: &Error) -> ErrorKind {
    match e {
        Error::Io(io_err) => io_err.kind(),
        _ => ErrorKind::Other,
    }
}

/// Where a failed frame read leaves the session.
///
/// A read deadline reaches this function by two different routes and
/// both of them are the same event for a user. With nothing buffered,
/// the socket's own slice timeout comes back as [`Error::Io`] and the
/// caller's `is_read_timeout` arm handles it. With part of a frame
/// buffered, the framing layer keeps retrying under its own stall clock
/// and, once `read_timeout` passes with no byte of progress, reports
/// `StreamErrorKind::Timeout`. That is the client's own deadline
/// expiring, so it is [`DisconnectCause::ReadTimeout`] here too:
/// classifying it as a read failure told an operator the socket broke
/// when nothing had, and which of the two they saw depended only on
/// whether a partial frame happened to be in the buffer.
///
/// The framing stall clock is armed with the same `read_timeout` the
/// caller passes to the read, so that is the deadline reported.
fn read_failure_cause(e: &Error, read_timeout: Duration) -> DisconnectCause {
    match e {
        Error::Stream {
            kind: crate::error::StreamErrorKind::Timeout,
            ..
        } => DisconnectCause::ReadTimeout(read_timeout),
        other => DisconnectCause::ReadFailed(io_error_kind(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pins `io_loop`'s actual producer-vs-guard drop order. `io_loop` holds
    /// its producer inside a `GuardedProducer`, whose `guard` field is declared
    /// before its `producer` field; struct fields drop in declaration order, so
    /// on an unwind the guard drops first and sets `io_faulted` before the
    /// producer publishes ring shutdown. Drive the REAL `GuardedProducer` with a
    /// `RingProducer` sentinel that, at its own drop, records whether the fault
    /// flag was already set. Reordering the struct fields (producer before
    /// guard) would drop the producer first and make this observation `false`,
    /// failing the test.
    #[test]
    fn guarded_producer_flags_fault_before_producer_drops_on_panic() {
        struct SentinelProducer {
            faulted: Arc<AtomicBool>,
            observed_faulted_at_drop: Arc<AtomicBool>,
        }
        impl RingProducer for SentinelProducer {
            fn try_publish<F>(&mut self, _update: F) -> Result<Sequence, RingBufferFull>
            where
                F: FnOnce(&mut RingEvent),
            {
                Ok(0)
            }
            fn publish<F>(&mut self, _update: F)
            where
                F: FnOnce(&mut RingEvent),
            {
            }
        }
        impl Drop for SentinelProducer {
            fn drop(&mut self) {
                self.observed_faulted_at_drop
                    .store(self.faulted.load(Ordering::Acquire), Ordering::Release);
            }
        }

        let faulted = Arc::new(AtomicBool::new(false));
        let observed = Arc::new(AtomicBool::new(false));
        let faulted_c = Arc::clone(&faulted);
        let observed_c = Arc::clone(&observed);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guarded = GuardedProducer {
                _guard: IoLoopFaultGuard {
                    authenticated: Arc::new(AtomicBool::new(true)),
                    shutdown: Arc::new(AtomicBool::new(false)),
                    faulted: Arc::clone(&faulted_c),
                },
                producer: SentinelProducer {
                    faulted: Arc::clone(&faulted_c),
                    observed_faulted_at_drop: Arc::clone(&observed_c),
                },
            };
            panic!("simulated io_loop panic");
        }));
        assert!(result.is_err(), "the closure must have panicked");
        assert!(
            observed.load(Ordering::Acquire),
            "the producer must, at its drop, observe io_faulted already set (guard field drops first)"
        );
        assert!(
            faulted.load(Ordering::Acquire),
            "the guard must set io_faulted"
        );
    }

    /// On a normal (non-panic) drop the guard leaves every flag untouched, so
    /// a clean shutdown still reads as `Ok(None)`.
    #[test]
    fn fault_guard_is_a_noop_on_normal_drop() {
        let authenticated = Arc::new(AtomicBool::new(true));
        let shutdown = Arc::new(AtomicBool::new(false));
        let faulted = Arc::new(AtomicBool::new(false));
        {
            let _guard = IoLoopFaultGuard {
                authenticated: Arc::clone(&authenticated),
                shutdown: Arc::clone(&shutdown),
                faulted: Arc::clone(&faulted),
            };
        }
        assert!(
            authenticated.load(Ordering::Acquire),
            "authenticated untouched"
        );
        assert!(!shutdown.load(Ordering::Acquire), "shutdown untouched");
        assert!(
            !faulted.load(Ordering::Acquire),
            "not faulted on a clean drop"
        );
    }

    #[test]
    fn split_budget_defaults_cover_multi_hour_throttle() {
        let limits = ReconnectAttemptLimits::default();
        assert_eq!(limits.max_attempts, 30);
        assert_eq!(limits.max_rate_limited_attempts, 100);
        assert_eq!(limits.max_server_restart_attempts, 60);
        // 100 attempts × 130 s/attempt = 13_000 s = ~3.6 h of patient
        // retry on sustained `TooManyRequests` — the goal of riding
        // through a multi-hour throttle without operator intervention.
        let rate_limited_horizon_ms = u128::from(limits.max_rate_limited_attempts)
            * u128::from(crate::fpss::protocol::TOO_MANY_REQUESTS_DELAY_MS);
        assert!(
            rate_limited_horizon_ms >= 3 * 60 * 60 * 1000,
            "default rate-limited budget must cover at least 3 h \
             of sustained throttling; got {rate_limited_horizon_ms} ms"
        );
    }

    /// The generic-transient defaults must survive a multi-minute
    /// outage: the attempt budget (30) outlasts the 5-minute envelope
    /// at the un-jittered ladder, so `max_elapsed` is the effective
    /// operator-facing bound — exactly the contract the docs state.
    #[test]
    fn transient_defaults_survive_a_multi_minute_outage() {
        let limits = ReconnectAttemptLimits::default();
        let ladder = |attempt| {
            capped_exponential(Duration::from_millis(250), Duration::from_secs(30), attempt)
        };
        let total: Duration = (1..=limits.max_attempts).map(ladder).sum();
        assert!(
            total >= limits.max_elapsed,
            "un-jittered ladder across the attempt budget ({total:?}) must \
             outlast the wall-clock envelope ({:?})",
            limits.max_elapsed
        );
        // First attempts are fast (sub-second) so a brief blip
        // recovers quickly...
        assert_eq!(ladder(1), Duration::from_millis(250));
        assert_eq!(ladder(2), Duration::from_millis(500));
        // ...and the tail rides the 30 s cap.
        assert_eq!(ladder(8), Duration::from_secs(30));
        assert_eq!(ladder(30), Duration::from_secs(30));
    }

    /// 10 consecutive `TooManyRequests` disconnects must NOT exhaust
    /// the rate-limited budget. Each attempt's floor equals
    /// `reconnect_delay(TooManyRequests)` = `TOO_MANY_REQUESTS_DELAY_MS`
    /// (130 s).
    #[test]
    fn ten_too_many_requests_stays_under_rate_limited_budget() {
        let limits = ReconnectAttemptLimits::default();
        let mut counters = ReconnectCounters::new();
        let mut last_attempt = 0;
        for _ in 0..10 {
            let class = ReconnectAttemptLimits::class_for(RemoveReason::TooManyRequests)
                .expect("TooManyRequests is not permanent");
            assert_eq!(class, ReconnectAttemptClass::RateLimited);
            last_attempt = counters.record(class);
        }
        assert_eq!(last_attempt, 10);
        assert!(
            last_attempt <= limits.budget_for(ReconnectAttemptClass::RateLimited),
            "10 consecutive TooManyRequests must stay inside the rate-limited budget"
        );
        // Per-attempt floor surfaces the wall-clock cost: 10 * 130 s =
        // 1300 s = ~21 min of patient retry, well within the ~3.6 h
        // envelope the default permits.
        let ms = crate::fpss::reconnect_delay(RemoveReason::TooManyRequests)
            .expect("TooManyRequests yields a finite reconnect delay");
        let total_ms = u128::from(ms) * u128::from(last_attempt);
        // 130 000 ms (TooManyRequests cooldown) * 10 attempts = 1 300 000.
        // Use `assert_eq!` so a future drift in either factor surfaces
        // immediately rather than passing on any value <= the bound.
        assert_eq!(total_ms, 1_300_000);
    }

    /// A rate-limited (`TooManyRequests`) drop whose FIRST redial fails
    /// before the reader is replaced with a live stream must keep its
    /// class on the SECOND attempt — the rate-limited floor + budget, not
    /// the fast transient ladder.
    ///
    /// The io_loop re-enters `'session` after a failed redial with only
    /// the dead pre-drop stream to read, whose read can only time out and
    /// re-derive a generic `TimedOut` (Transient). The fix carries the
    /// originating reason across that failure so the next decision class
    /// is derived from the preserved reason, not the stale read. This test
    /// models the exact attempt sequence the loop drives: attempt 1 from
    /// the live drop, attempt 2 from the carried reason. The regression
    /// signature is the counter bucket — a downgraded re-derive would land
    /// attempt 2 in `transient`, leaving `rate_limited` stuck at 1.
    #[test]
    fn rate_limited_class_is_preserved_across_a_failed_first_redial() {
        let limits = ReconnectAttemptLimits::default();
        let mut counters = ReconnectCounters::new();

        // Attempt 1: the live `TooManyRequests` drop. The io_loop derives
        // the class from the just-read reason exactly this way.
        let drop_reason = RemoveReason::TooManyRequests;
        let class1 = ReconnectAttemptLimits::class_for(drop_reason)
            .expect("TooManyRequests is not permanent");
        assert_eq!(class1, ReconnectAttemptClass::RateLimited);
        let attempt1 = counters.record(class1);
        assert_eq!(attempt1, 1);

        // The first redial fails before the reader is reassigned, so the
        // loop carries the originating reason instead of re-deriving from
        // the dead stream. Model the carry: the reason for attempt 2 is the
        // preserved drop reason, NOT a re-read `TimedOut`.
        let carried = drop_reason;
        let class2 = ReconnectAttemptLimits::class_for(carried)
            .expect("carried TooManyRequests is not permanent");

        // The class MUST still be rate-limited. A regression that read the
        // dead stream would yield `TimedOut` here, classified Transient.
        assert_eq!(
            class2,
            ReconnectAttemptClass::RateLimited,
            "a carried TooManyRequests must stay rate-limited on the second attempt"
        );
        assert_ne!(
            ReconnectAttemptLimits::class_for(RemoveReason::TimedOut),
            Some(ReconnectAttemptClass::RateLimited),
            "TimedOut classifies Transient -- the downgrade this test guards against",
        );

        let attempt2 = counters.record(class2);

        // Both attempts incremented the SAME (rate-limited) counter, so the
        // budget consumed is the rate-limited one. A downgrade to Transient
        // would have left this at 1 and bumped `transient` to 1 instead.
        assert_eq!(
            attempt2, 2,
            "the second rate-limited attempt must advance the rate-limited counter to 2"
        );
        assert_eq!(
            counters.transient, 0,
            "no transient attempt may be consumed for a carried rate-limited drop"
        );

        // The second attempt draws on the large rate-limited budget and the
        // 130 s floor, not the 30-attempt transient budget / fast ladder.
        assert_eq!(
            limits.budget_for(class2),
            limits.max_rate_limited_attempts,
            "the carried attempt must spend the rate-limited budget"
        );
        assert!(
            limits.budget_for(class2) > limits.max_attempts,
            "the rate-limited budget must exceed the transient budget the bug would use"
        );
        let floor = crate::fpss::reconnect_delay(carried)
            .expect("TooManyRequests yields a finite reconnect delay");
        assert_eq!(
            floor,
            crate::fpss::protocol::TOO_MANY_REQUESTS_DELAY_MS,
            "the carried attempt must honour the rate-limited floor, not the transient ladder"
        );
    }

    /// A transient login rejection on reconnect (`ServerRestarting`) hands
    /// the loop a FRESH, authoritative server reason. The carry must
    /// forward THAT class, so the next attempt is paced as a server
    /// restart rather than downgraded by a stale read.
    #[test]
    fn transient_login_rejection_carries_its_own_class() {
        let mut counters = ReconnectCounters::new();

        // Originating drop was a generic timeout (Transient)...
        let _ = counters.record(
            ReconnectAttemptLimits::class_for(RemoveReason::TimedOut)
                .expect("TimedOut is not permanent"),
        );

        // ...the redial connects but the server rejects login with
        // ServerRestarting. The loop carries that reason, not the original.
        let carried = RemoveReason::ServerRestarting;
        let class =
            ReconnectAttemptLimits::class_for(carried).expect("ServerRestarting is not permanent");
        assert_eq!(
            class,
            ReconnectAttemptClass::ServerRestart,
            "a transient login rejection must drive the class it reported"
        );
        let attempt = counters.record(class);
        assert_eq!(
            attempt, 1,
            "the server-restart counter advances on its own class, independent of the prior transient attempt"
        );
        assert_eq!(counters.server_restart, 1);
    }

    /// A read deadline that expires part-way through a frame is the same
    /// event, for a user, as one that expires with nothing buffered: the
    /// peer went silent for longer than the client was willing to wait.
    /// It used to depend on whether a partial frame happened to sit in
    /// the buffer. With nothing buffered the socket's slice timeout
    /// arrives as `Error::Io` and the session reported `ReadTimeout` with
    /// the deadline; with part of a frame buffered the framing stall
    /// clock fired instead and the session reported `ReadFailed(Other)`
    /// with no deadline at all, pointing an operator at a socket error
    /// that had not happened.
    ///
    /// Drives the real framing reader to a real stall rather than
    /// hand-building the error, so the test fails if either the framing
    /// layer stops reporting the stall distinguishably or the classifier
    /// stops reading it.
    #[test]
    fn a_stall_part_way_through_a_frame_is_classified_as_the_read_deadline() {
        /// Hands over `prefix`, then stalls for ever.
        struct StallsAfter {
            prefix: Vec<u8>,
            pos: usize,
        }
        impl std::io::Read for StallsAfter {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.pos < self.prefix.len() && !buf.is_empty() {
                    buf[0] = self.prefix[self.pos];
                    self.pos += 1;
                    return Ok(1);
                }
                Err(std::io::Error::new(ErrorKind::WouldBlock, "silent peer"))
            }
        }

        let read_timeout = Duration::from_millis(40);
        // One header byte, then silence: the framing layer holds a
        // partial frame and only the stall clock can end the read.
        let mut reader = BufReader::new(StallsAfter {
            prefix: vec![0x04],
            pos: 0,
        });
        let mut frame_buf: Vec<u8> = Vec::with_capacity(framing::MAX_PAYLOAD_LEN);
        let Err(err) =
            read_frame_into_with_stall_timeout(&mut reader, &mut frame_buf, read_timeout)
        else {
            panic!("a permanently silent peer mid-frame must end the read");
        };

        let (reason, cause) = client_drop(read_failure_cause(&err, read_timeout));
        assert_eq!(
            cause,
            DisconnectCause::ReadTimeout(read_timeout),
            "a mid-frame stall is the client read deadline, not a socket failure: got {cause:?} from {err}"
        );
        assert_eq!(
            cause.read_timeout_ms(),
            40,
            "the deadline that expired must reach the event"
        );
        assert_eq!(
            reason,
            RemoveReason::TimedOut,
            "it must report the same reason as a deadline that expires with nothing buffered"
        );

        // A genuine socket failure still reports the kind it failed with,
        // so the fix does not swallow real I/O errors into the timeout.
        let broken = Error::Io(std::io::Error::new(ErrorKind::ConnectionReset, "reset"));
        assert_eq!(
            read_failure_cause(&broken, read_timeout),
            DisconnectCause::ReadFailed(ErrorKind::ConnectionReset),
        );
    }

    /// A decoded in-session DISCONNECTED frame must hand its server-supplied
    /// reason to the reconnect classifier. The frame has already been decoded
    /// by the time the read loop publishes it, so this is the last point where
    /// `TooManyRequests` / `ServerRestarting` can retain their patient cadence
    /// instead of being downgraded to a generic EOF/read timeout reason.
    /// The cause rides with it, so the `Reconnecting` the loop then
    /// publishes still says the server asked for this.
    #[test]
    fn decoded_disconnect_reason_reaches_reconnect_classifier() {
        for reason in [
            RemoveReason::TooManyRequests,
            RemoveReason::ServerRestarting,
            RemoveReason::TimedOut,
        ] {
            let event = FpssEventInternal::Control(StreamControl::Disconnected {
                reason,
                cause: DisconnectCause::ServerSent,
            });
            assert_eq!(
                reconnect_drop_for_decoded_event(&event),
                Some((reason, DisconnectCause::ServerSent)),
                "decoded reconnectable DISCONNECTED({reason:?}) must break the read loop with its exact reason and cause"
            );
        }

        let permanent = FpssEventInternal::Control(StreamControl::Disconnected {
            reason: RemoveReason::InvalidCredentials,
            cause: DisconnectCause::ServerSent,
        });
        assert_eq!(
            reconnect_drop_for_decoded_event(&permanent),
            None,
            "permanent disconnects must not enter the reconnect classifier"
        );

        let non_disconnect = FpssEventInternal::Control(StreamControl::Connected);
        assert_eq!(reconnect_drop_for_decoded_event(&non_disconnect), None);
    }

    /// Stable-window reset: a session that ran cleanly for at least
    /// `stable_window` before the drop earns a fresh budget. A
    /// session shorter than the window keeps the previous count.
    #[test]
    fn stable_window_resets_counters() {
        let limits = ReconnectAttemptLimits {
            stable_window: Duration::from_millis(5),
            ..ReconnectAttemptLimits::default()
        };
        let mut counters = ReconnectCounters::new();
        counters.record(ReconnectAttemptClass::Transient);
        counters.record(ReconnectAttemptClass::Transient);
        counters.record(ReconnectAttemptClass::RateLimited);
        counters.record(ReconnectAttemptClass::ServerRestart);
        // No data received yet → no reset.
        assert!(!counters.maybe_reset_after_stable(&limits));
        assert_eq!(counters.transient, 2);
        assert_eq!(counters.rate_limited, 1);
        assert_eq!(counters.server_restart, 1);

        counters.note_data_received();
        // Data received but not long enough → still no reset.
        assert!(!counters.maybe_reset_after_stable(&limits));
        assert_eq!(counters.transient, 2);
        assert_eq!(counters.rate_limited, 1);

        std::thread::sleep(Duration::from_millis(8));
        assert!(counters.maybe_reset_after_stable(&limits));
        assert_eq!(counters.transient, 0, "stable-window elapsed → reset");
        assert_eq!(counters.rate_limited, 0);
        assert_eq!(counters.server_restart, 0);
        assert!(
            counters.burst_started_at.is_none(),
            "stable-window reset must also end the envelope sequence"
        );
    }

    /// A connection that flaps — drops after a single frame on every
    /// cycle — must keep consuming its retry budget and eventually
    /// EXHAUST it, never reconnecting forever. This reproduces the
    /// per-cycle sequence the I/O loop runs: arm the stable-window anchor
    /// on the session's first frame (`note_data_received`), then on the
    /// drop try the stable-window reset (`maybe_reset_after_stable`) and
    /// record the attempt (`record`), then clear the anchor for the next
    /// session — exactly as the reconnect path does. Because each session
    /// is far shorter than `stable_window`, the reset never fires and the
    /// attempt count climbs monotonically until it crosses the budget.
    ///
    /// Before the fix the I/O loop reset the counters on every inbound
    /// frame, so this flapping pattern reset its budget each cycle and
    /// the loop would reconnect without bound.
    #[test]
    fn flapping_after_single_frame_exhausts_budget() {
        // Stable window the flapping sessions never reach.
        let limits = ReconnectAttemptLimits {
            stable_window: Duration::from_secs(60),
            max_attempts: 5,
            ..ReconnectAttemptLimits::default()
        };
        let mut counters = ReconnectCounters::new();
        let budget = limits.budget_for(ReconnectAttemptClass::Transient);

        let mut last_attempt = 0;
        // Many more cycles than the budget: if the per-frame reset bug
        // were present every cycle would reset to attempt 1 and this loop
        // would never exceed the budget.
        for _ in 0..(budget * 3) {
            // New session delivers one frame: anchor armed (idempotent),
            // but no stable window elapses before the drop.
            counters.note_data_received();
            // Drop: the stable-window reset must NOT fire (session far
            // shorter than the 60 s window), so the attempt count climbs.
            assert!(
                !counters.maybe_reset_after_stable(&limits),
                "a sub-stable-window session must never reset the budget"
            );
            last_attempt = counters.record(ReconnectAttemptClass::Transient);
            // Reconnect path clears the anchor for the next session.
            counters.last_data_at = None;
            if last_attempt > budget {
                break;
            }
        }

        assert!(
            last_attempt > budget,
            "a flapping connection must exhaust its retry budget (reached \
             attempt {last_attempt} against budget {budget}), not reconnect forever"
        );
    }

    /// A connection that stays up past `stable_window` before dropping
    /// DOES earn a fresh budget: the stable-window reset fires on the
    /// drop and zeroes the per-class counters. This is the counterpart
    /// to the flapping case — the budget resets only for a genuinely
    /// stable session, measured as uptime from the session's first frame.
    #[test]
    fn stable_session_past_window_resets_budget() {
        let limits = ReconnectAttemptLimits {
            stable_window: Duration::from_millis(10),
            ..ReconnectAttemptLimits::default()
        };
        let mut counters = ReconnectCounters::new();
        // Spend some budget on a prior unstable burst.
        counters.record(ReconnectAttemptClass::Transient);
        counters.record(ReconnectAttemptClass::Transient);
        assert_eq!(counters.transient, 2);

        // New session: first frame arms the anchor.
        counters.last_data_at = None;
        counters.note_data_received();
        // The session stays up past the stable window.
        std::thread::sleep(Duration::from_millis(15));
        // Drop after a stable run: the reset fires and clears the budget.
        assert!(
            counters.maybe_reset_after_stable(&limits),
            "a session up past the stable window must reset the budget"
        );
        assert_eq!(
            counters.transient, 0,
            "stable-window reset must zero the per-class counters"
        );
    }

    /// The stable-window anchor measures UPTIME from the session's first
    /// frame, not the quiet gap since the most recent frame: later frames
    /// on the same session must not push the anchor forward. A long-lived
    /// busy session (many frames) therefore still resets the budget on its
    /// next drop even though its most recent frame was very recent.
    #[test]
    fn note_data_received_anchors_on_first_frame_only() {
        let limits = ReconnectAttemptLimits {
            stable_window: Duration::from_millis(10),
            ..ReconnectAttemptLimits::default()
        };
        let mut counters = ReconnectCounters::new();
        counters.record(ReconnectAttemptClass::Transient);

        // First frame anchors the window.
        counters.note_data_received();
        let anchored_at = counters.last_data_at;
        std::thread::sleep(Duration::from_millis(15));
        // A fresh frame arrives late in the session: the anchor must NOT
        // move (otherwise the window would measure inter-frame quiet time
        // and a busy session would never look stable).
        counters.note_data_received();
        assert_eq!(
            counters.last_data_at, anchored_at,
            "subsequent frames must not push the stable-window anchor forward"
        );
        // The drop still sees >= stable_window of uptime → reset fires.
        assert!(
            counters.maybe_reset_after_stable(&limits),
            "uptime measured from the first frame must satisfy the window \
             even when the latest frame is recent"
        );
        assert_eq!(counters.transient, 0);
    }

    /// The wall-clock envelope anchors at the FIRST attempt of a
    /// consecutive-reconnect sequence, accumulates while the sequence
    /// runs, and resets with the counters.
    #[test]
    fn burst_elapsed_anchors_and_resets() {
        let mut counters = ReconnectCounters::new();
        assert_eq!(counters.burst_elapsed(), Duration::ZERO);
        counters.record(ReconnectAttemptClass::Transient);
        std::thread::sleep(Duration::from_millis(10));
        counters.record(ReconnectAttemptClass::Transient);
        assert!(
            counters.burst_elapsed() >= Duration::from_millis(10),
            "envelope must measure from the first attempt of the sequence"
        );
        counters.reset_counters();
        assert_eq!(counters.burst_elapsed(), Duration::ZERO);
        // A fresh sequence re-anchors.
        counters.record(ReconnectAttemptClass::ServerRestart);
        assert!(counters.burst_elapsed() < Duration::from_millis(10));
    }

    /// Drive one reconnect-decision cycle the way the `Auto` arm of the
    /// I/O loop does, for the failed-redial case: try the stable-window
    /// reset, record the attempt, then clear the stable-window anchor
    /// (the post-decision `last_data_at = None` that fires once per drop).
    /// A failed redial reaches the next cycle with no inbound frame, so
    /// `note_data_received()` is deliberately NOT called here — that is the
    /// shape that previously left a stale anchor re-firing the reset.
    /// Returns `(attempt_number, reset_fired)`.
    fn drive_failed_redial_cycle(
        counters: &mut ReconnectCounters,
        class: ReconnectAttemptClass,
        limits: &ReconnectAttemptLimits,
    ) -> (u32, bool) {
        let reset_fired = counters.maybe_reset_after_stable(limits);
        let attempt = counters.record(class);
        // Post-decision anchor clear (Finding 1): the just-dropped
        // session's anchor is consumed once and must not survive into the
        // next failed-redial cycle.
        counters.last_data_at = None;
        (attempt, reset_fired)
    }

    /// Arm the stable-window anchor as if the dropped session had been up
    /// for at least `stable_window`. The tests below run with a zero
    /// `stable_window`, so an anchor of "now" already satisfies
    /// `elapsed() >= stable_window` deterministically — no real sleep and
    /// no dependence on the monotonic clock's absolute magnitude, which
    /// keeps the timing-sensitive logic load-robust.
    fn arm_stable_anchor(counters: &mut ReconnectCounters) {
        counters.last_data_at = Some(Instant::now());
    }

    /// RateLimited budget honoured across FAILED redials. A genuinely
    /// stable session drops (earning its one reset), then every redial
    /// FAILS — the dial never reaches a fresh authenticated session, so no
    /// inbound frame re-arms the anchor. The per-class attempt counter must
    /// climb past `max_rate_limited_attempts` and `ReconnectsExhausted`
    /// must eventually fire. RateLimited is the sharpest case: its
    /// wall-clock envelope does not apply (`elapsed_budget_applies` is
    /// false), so the attempt counter is the ONLY stop condition — if the
    /// stale anchor re-fired the reset each cycle the counter would stay
    /// pinned at 1 and the loop would reconnect forever.
    #[test]
    fn rate_limited_budget_honoured_across_failed_redials() {
        let limits = ReconnectAttemptLimits {
            max_rate_limited_attempts: 5,
            // Zero window: an armed anchor is "stable" deterministically;
            // an absent anchor (the failed-redial cycles) still never resets.
            stable_window: Duration::ZERO,
            ..ReconnectAttemptLimits::default()
        };
        let class = ReconnectAttemptClass::RateLimited;
        let budget = limits.budget_for(class);
        let mut counters = ReconnectCounters::new();

        // A stable session that then drops: the anchor is armed, so the
        // FIRST cycle's reset fires (the one legitimate one).
        arm_stable_anchor(&mut counters);

        let mut resets = 0;
        let mut last_attempt = 0;
        // Far more cycles than the budget: a per-cycle reset bug would pin
        // the attempt at 1 forever and this loop would never exceed budget.
        for cycle in 0..(budget * 4) {
            let (attempt, reset_fired) = drive_failed_redial_cycle(&mut counters, class, &limits);
            if reset_fired {
                resets += 1;
            }
            if cycle == 0 {
                assert!(
                    reset_fired,
                    "the first drop after a stable session earns one reset"
                );
                assert_eq!(
                    attempt, 1,
                    "the reset zeroes the counter; the record makes it attempt 1"
                );
            } else {
                assert!(
                    !reset_fired,
                    "a failed redial must not re-fire the stable-window reset"
                );
            }
            last_attempt = attempt;
            // The I/O loop's stop condition for RateLimited: attempt count
            // only (no wall-clock envelope).
            if attempt > budget {
                break;
            }
        }

        assert_eq!(
            resets, 1,
            "exactly one reset across the whole failed-redial burst"
        );
        assert!(
            last_attempt > budget,
            "RateLimited attempts must exhaust the budget across failed redials \
             (reached {last_attempt} against budget {budget}), not stay pinned at 1"
        );
    }

    /// Transient budget honoured across FAILED redials: both the attempt
    /// count climbs past `max_attempts` AND the wall-clock envelope keeps
    /// accumulating. The previous bug re-fired the stable-window reset on
    /// every failed redial, which also re-zeroed `burst_started_at` and so
    /// made `burst_elapsed()` collapse to 0 each cycle — defeating
    /// `max_elapsed` as well as `max_attempts`. Here the envelope anchor
    /// from the first attempt must survive the whole burst.
    #[test]
    fn transient_budget_honoured_across_failed_redials() {
        let limits = ReconnectAttemptLimits {
            max_attempts: 5,
            stable_window: Duration::ZERO,
            ..ReconnectAttemptLimits::default()
        };
        let class = ReconnectAttemptClass::Transient;
        let budget = limits.budget_for(class);
        let mut counters = ReconnectCounters::new();
        arm_stable_anchor(&mut counters);

        let mut last_attempt = 0;
        let mut resets = 0;
        for cycle in 0..(budget * 4) {
            let (attempt, reset_fired) = drive_failed_redial_cycle(&mut counters, class, &limits);
            if reset_fired {
                resets += 1;
            }
            if cycle > 0 {
                assert!(!reset_fired, "a failed redial must not re-fire the reset");
                // The envelope anchor set on attempt 1 must still be live —
                // the reset (which clears `burst_started_at`) must not have
                // re-fired and collapsed it.
                assert!(
                    counters.burst_started_at.is_some(),
                    "the wall-clock envelope anchor must survive failed redials"
                );
            }
            last_attempt = attempt;
            if attempt > budget {
                break;
            }
        }

        assert_eq!(
            resets, 1,
            "exactly one reset across the failed-redial burst"
        );
        assert!(
            last_attempt > budget,
            "Transient attempts must exhaust the budget across failed redials \
             (reached {last_attempt} against budget {budget})"
        );
    }

    /// ServerRestart budget honoured across FAILED redials: same shape as
    /// the Transient case. The attempt count must climb past
    /// `max_server_restart_attempts` and the envelope anchor must persist.
    #[test]
    fn server_restart_budget_honoured_across_failed_redials() {
        let limits = ReconnectAttemptLimits {
            max_server_restart_attempts: 5,
            stable_window: Duration::ZERO,
            ..ReconnectAttemptLimits::default()
        };
        let class = ReconnectAttemptClass::ServerRestart;
        let budget = limits.budget_for(class);
        let mut counters = ReconnectCounters::new();
        arm_stable_anchor(&mut counters);

        let mut last_attempt = 0;
        let mut resets = 0;
        for cycle in 0..(budget * 4) {
            let (attempt, reset_fired) = drive_failed_redial_cycle(&mut counters, class, &limits);
            if reset_fired {
                resets += 1;
            }
            if cycle > 0 {
                assert!(!reset_fired, "a failed redial must not re-fire the reset");
                assert!(
                    counters.burst_started_at.is_some(),
                    "the wall-clock envelope anchor must survive failed redials"
                );
            }
            last_attempt = attempt;
            if attempt > budget {
                break;
            }
        }

        assert_eq!(
            resets, 1,
            "exactly one reset across the failed-redial burst"
        );
        assert!(
            last_attempt > budget,
            "ServerRestart attempts must exhaust the budget across failed redials \
             (reached {last_attempt} against budget {budget})"
        );
    }

    /// Regression guard for the legitimate case the fix must preserve: a
    /// single stable-session drop still earns exactly ONE reset, and a
    /// redial that SUCCEEDS and then stays stable again earns a FRESH
    /// reset (the next burst gets a clean budget). This is the case the
    /// `burst_started_at.is_some()` gate alone would have broken: after a
    /// successful redial the envelope anchor is still set, so gating on it
    /// would suppress the second, legitimate reset — clearing the
    /// stable-window anchor per drop does not.
    #[test]
    fn stable_drop_then_successful_redial_each_earn_a_reset() {
        let limits = ReconnectAttemptLimits {
            max_attempts: 30,
            stable_window: Duration::ZERO,
            ..ReconnectAttemptLimits::default()
        };
        let class = ReconnectAttemptClass::Transient;
        let mut counters = ReconnectCounters::new();

        // First stable session drops: one reset, attempt 1.
        arm_stable_anchor(&mut counters);
        let (attempt, reset_fired) = drive_failed_redial_cycle(&mut counters, class, &limits);
        assert!(reset_fired, "first stable-session drop earns its reset");
        assert_eq!(attempt, 1);

        // The redial SUCCEEDS: the I/O loop reaches a fresh authenticated
        // session, the new session's first frame re-arms the anchor, and
        // the session then stays up past the stable window. Model that by
        // arming the anchor past the window again. The envelope anchor
        // (`burst_started_at`) is still set from the prior burst — the gate
        // that keys off it would wrongly suppress the reset below.
        assert!(
            counters.burst_started_at.is_some(),
            "the prior burst's envelope anchor is still live after a successful redial"
        );
        arm_stable_anchor(&mut counters);

        // The newly-stable session drops: a fresh reset must fire.
        let (attempt, reset_fired) = drive_failed_redial_cycle(&mut counters, class, &limits);
        assert!(
            reset_fired,
            "a successful redial that stays stable past the window must earn a fresh reset"
        );
        assert_eq!(
            attempt, 1,
            "the fresh reset zeroes the counter so the next burst starts at attempt 1"
        );
    }

    /// Custom-policy reset (Finding 2): a custom-policy session that
    /// reconnects once, stays stable past the window, then drops again
    /// sees `attempt == 1` (a fresh consecutive burst), not the running
    /// session total. The Custom arm applies the same stable-window reset
    /// as the Auto arm before recording (in production with the default
    /// stable window, since Custom carries no per-class budget). This
    /// drives the exact Custom-arm sequence — `maybe_reset_after_stable`
    /// then `record(Transient)` with the per-drop anchor clear — using a
    /// zero window so the reset gating is exercised deterministically.
    #[test]
    fn custom_policy_reset_reflects_current_burst() {
        let limits = ReconnectAttemptLimits {
            stable_window: Duration::ZERO,
            ..ReconnectAttemptLimits::default()
        };
        let mut counters = ReconnectCounters::new();

        // One reconnect early in the session (no frame arrived, so the
        // anchor is unarmed and the reset cannot fire): the closure sees
        // attempt 1, the counter advances.
        let reset = counters.maybe_reset_after_stable(&limits);
        let first = counters.record(ReconnectAttemptClass::Transient);
        counters.last_data_at = None;
        assert!(!reset, "an unarmed anchor never resets the custom counter");
        assert_eq!(first, 1);

        // The reconnect succeeds and the session runs cleanly past the
        // stable window before dropping again (armed anchor).
        arm_stable_anchor(&mut counters);
        let reset = counters.maybe_reset_after_stable(&limits);
        let after_stable = counters.record(ReconnectAttemptClass::Transient);
        // (The post-drop anchor clear that the I/O loop performs next is
        // omitted here — there is no further cycle to observe it.)
        assert!(
            reset,
            "a session past the stable window resets the custom counter"
        );
        assert_eq!(
            after_stable, 1,
            "the custom closure must see a fresh attempt 1 for the new burst, not the session total"
        );
    }

    /// The reconnect cooldown must wake promptly on shutdown: signal
    /// the flag ~50 ms into a 5 s cooldown and require the sleeper to
    /// return well under the full delay (bounded by the 100 ms slice
    /// plus scheduling slack).
    #[test]
    fn reconnect_sleep_wakes_promptly_on_shutdown() {
        let shutdown = Arc::new(AtomicBool::new(false));
        let signaller = Arc::clone(&shutdown);
        let signal_thread = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            signaller.store(true, Ordering::Release);
        });
        let start = Instant::now();
        sleep_until_or_shutdown(Duration::from_secs(5), &shutdown);
        let elapsed = start.elapsed();
        signal_thread.join().expect("signal thread joins");
        assert!(
            elapsed < Duration::from_millis(500),
            "5 s cooldown must be interrupted within one slice of the \
             shutdown signal; slept {elapsed:?}"
        );
        assert!(
            elapsed >= Duration::from_millis(45),
            "sleeper must not return before the signal; slept {elapsed:?}"
        );
    }

    /// After a failed login the next host is tried first, and the walk goes on
    /// from there past one that is down, so every host gets its turn.
    #[test]
    fn a_failed_login_moves_on_to_the_next_host() {
        let hosts = ["a", "down", "c", "d"].map(|host| (host.to_string(), 1));
        let mut first = None;
        let logins: Vec<_> = (0..4)
            .map(|_| {
                let order = connection::order_hosts(&hosts, first);
                let (host, _) = order.iter().find(|(host, _)| host != "down").unwrap();
                first = host_after(&hosts, &format!("{host}:1"));
                host.clone()
            })
            .collect();
        assert_eq!(logins, ["a", "c", "d", "a"]);
    }

    /// A stop raised while a `Custom` policy is still deciding must end the
    /// wait within one slice, with no reconnect, even though the decision
    /// has not arrived: the TypeScript policy's decision needs the very
    /// thread that is blocked stopping the stream. A decision that does
    /// arrive is passed through.
    #[test]
    fn custom_decision_yields_to_shutdown() {
        let answers: Arc<dyn Fn(RemoveReason, u32) -> Option<Duration> + Send + Sync> =
            Arc::new(|_, _| Some(Duration::from_millis(7)));
        assert_eq!(
            custom_decision_or_shutdown(
                &answers,
                RemoveReason::ServerRestarting,
                1,
                &AtomicBool::new(false)
            ),
            Some(Duration::from_millis(7))
        );

        let stalls: Arc<dyn Fn(RemoveReason, u32) -> Option<Duration> + Send + Sync> =
            Arc::new(|_, _| {
                thread::sleep(Duration::from_secs(5));
                Some(Duration::ZERO)
            });
        let shutdown = Arc::new(AtomicBool::new(false));
        let signaller = Arc::clone(&shutdown);
        let signal_thread = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            signaller.store(true, Ordering::Release);
        });
        let start = Instant::now();
        let decision =
            custom_decision_or_shutdown(&stalls, RemoveReason::ServerRestarting, 1, &shutdown);
        let elapsed = start.elapsed();
        signal_thread.join().expect("signal thread joins");
        assert_eq!(decision, None);
        assert!(
            elapsed < Duration::from_millis(500),
            "a pending decision must yield to shutdown within one slice; waited {elapsed:?}"
        );
    }

    /// A shutdown raised BEFORE the sleep starts must return
    /// immediately, and a zero delay must not sleep at all.
    #[test]
    fn reconnect_sleep_degenerate_cases() {
        let raised = AtomicBool::new(true);
        let start = Instant::now();
        sleep_until_or_shutdown(Duration::from_secs(5), &raised);
        assert!(start.elapsed() < Duration::from_millis(50));

        let clear = AtomicBool::new(false);
        let start = Instant::now();
        sleep_until_or_shutdown(Duration::ZERO, &clear);
        assert!(start.elapsed() < Duration::from_millis(50));
    }

    /// Replay pacing: a writer fed N frames through the pacer must see
    /// one flush per full burst, and the burst pauses must keep the
    /// total replay duration at roughly `(N / burst - 1) * pace`.
    #[test]
    fn replay_pacer_flushes_per_burst_and_paces() {
        struct CountingWriter {
            flushes: usize,
        }
        impl Write for CountingWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                self.flushes += 1;
                Ok(())
            }
        }

        let shutdown = AtomicBool::new(false);
        let mut writer = CountingWriter { flushes: 0 };
        // 125 frames at burst 50 → 2 full bursts (flush + pause each),
        // 25-frame tail left for the caller's final flush.
        let mut pacer = ReplayPacer::new(50, 20);
        let start = Instant::now();
        let mut frames = Vec::new();
        for _ in 0..125 {
            frames.push(0);
            pacer
                .frame_written(&mut writer, &mut frames, &shutdown)
                .expect("counting writer never fails to flush");
        }
        let elapsed = start.elapsed();
        assert_eq!(writer.flushes, 2, "one flush per completed burst");
        assert_eq!(frames.len(), 25, "the tail is left for the caller to send");
        // Two pauses jittered across [16 ms, 24 ms] each.
        assert!(
            elapsed >= Duration::from_millis(30),
            "two paced bursts must take at least 2 × 0.8 × pace; got {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_millis(200),
            "pacing must not balloon past the jitter ceiling; got {elapsed:?}"
        );
    }

    /// Pacer accounting must clamp a zero burst size to 1 instead of
    /// never flushing, and a zero pace must flush without sleeping.
    #[test]
    fn replay_pacer_degenerate_knobs() {
        struct CountingWriter {
            flushes: usize,
        }
        impl Write for CountingWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                self.flushes += 1;
                Ok(())
            }
        }
        let shutdown = AtomicBool::new(false);
        let mut writer = CountingWriter { flushes: 0 };
        let mut pacer = ReplayPacer::new(0, 0);
        let start = Instant::now();
        let mut frames = Vec::new();
        for _ in 0..8 {
            frames.push(0);
            pacer
                .frame_written(&mut writer, &mut frames, &shutdown)
                .expect("counting writer never fails to flush");
        }
        assert_eq!(writer.flushes, 8, "burst size 0 must clamp to 1");
        assert!(
            start.elapsed() < Duration::from_millis(100),
            "zero pace must not sleep"
        );
    }

    /// The inter-burst pause is jittered ±20 % around the configured
    /// pace and degrades to zero for a zero pace.
    #[test]
    fn replay_pause_jitter_bounds() {
        let pace = Duration::from_millis(100);
        for _ in 0..128 {
            let pause = replay_pause(pace);
            assert!(pause >= pace.mul_f64(0.8) && pause <= pace.mul_f64(1.2));
        }
        assert_eq!(replay_pause(Duration::ZERO), Duration::ZERO);
    }

    /// The staleness clock helper must produce a strictly-positive,
    /// monotone-enough UNIX timestamp (`0` is the "never" sentinel).
    #[test]
    fn unix_nanos_now_is_positive() {
        let a = unix_nanos_now();
        let b = unix_nanos_now();
        assert!(a > 0);
        assert!(b >= a);
    }

    /// Permanent disconnect reasons during the reconnect handshake
    /// must short-circuit the reconnect loop rather than burn through
    /// the per-class budget. `reconnect_delay(reason).is_none()` is
    /// the single source of truth for "no amount of retrying will fix
    /// this", so the test asserts the predicate behaviour for every
    /// enumerated permanent reason. A regression that omits any of
    /// these from the short-circuit would burn ~budget cycles of
    /// Disconnected/Reconnecting noise before giving up.
    #[test]
    fn reconnect_login_rejection_permanent_reasons_short_circuit() {
        // All 7 permanent reasons from fpss/session.rs::reconnect_delay
        // must return None -- the io_loop checks this predicate before
        // continue'session.
        let permanent = [
            RemoveReason::InvalidCredentials,
            RemoveReason::InvalidLoginValues,
            RemoveReason::InvalidLoginSize,
            RemoveReason::AccountAlreadyConnected,
            RemoveReason::FreeAccount,
            RemoveReason::ServerUserDoesNotExist,
            RemoveReason::InvalidCredentialsNullUser,
        ];
        for reason in permanent {
            assert_eq!(
                super::super::reconnect_delay(reason),
                None,
                "reason {reason:?} must be classified as permanent so the reconnect \
                 path short-circuits instead of looping"
            );
        }
    }

    /// The io_loop must never call blocking `producer.publish(...)` —
    /// every publish goes through `try_publish` so a saturated ring
    /// never wedges the TLS reader. A textual grep against the
    /// source pins the contract. Walks only the production code
    /// region (everything before the `#[cfg(test)] mod tests`
    /// marker) so the test-body literals don't trip the scan.
    #[test]
    fn io_loop_uses_only_try_publish() {
        let src = include_str!("mod.rs");
        // Locate the test-module marker (the `#[cfg(test)] mod tests {`
        // block at the bottom of the file) — there's an earlier
        // `#[cfg(test)] use ...` import we must skip over.
        let cfg_test_pos = src
            .find("#[cfg(test)]\nmod tests")
            .expect("test module marker present");
        let prod = &src[..cfg_test_pos];
        let code_only: String = prod
            .lines()
            .filter(|line| {
                let t = line.trim_start();
                !t.starts_with("//") && !t.starts_with("///") && !t.starts_with("/*")
            })
            .collect::<Vec<_>>()
            .join("\n");
        let stripped = code_only.replace(".try_publish(", "");
        assert!(
            !stripped.contains(".publish("),
            "io_loop must use try_publish only — found blocking .publish( call site"
        );
        assert!(
            code_only.contains(".try_publish("),
            "io_loop must use try_publish at least once"
        );
    }

    /// Re-subscribe on reconnect must allocate fresh `req_id` values
    /// from the shared counter instead of the `-1` sentinel — server-
    /// side `ReqResponse` events with `req_id = -1` collide with
    /// manual-subscribe responses and break user correlation.
    #[test]
    fn next_req_id_allocates_fresh_ids_for_resubscribe() {
        let counter = Arc::new(AtomicI64::new(7));
        // Mimic the re-subscribe loop's allocation pattern: one
        // fetch_add + `wire_req_id` clamp per re-subscribed contract.
        let id_a = super::super::wire_req_id(counter.fetch_add(1, Ordering::Relaxed));
        let id_b = super::super::wire_req_id(counter.fetch_add(1, Ordering::Relaxed));
        let id_c = super::super::wire_req_id(counter.fetch_add(1, Ordering::Relaxed));
        assert_eq!(id_a, 7);
        assert_eq!(id_b, 8);
        assert_eq!(id_c, 9);
        assert_ne!(id_a, -1, "re-subscribe must never use the -1 sentinel");
        // Subsequent caller-issued subscribes off the same counter
        // see the next slot — proves the io_loop and the client share
        // one allocator without colliding.
        assert_eq!(
            super::super::wire_req_id(counter.fetch_add(1, Ordering::Relaxed)),
            10
        );
    }

    /// The `AtomicI64` counter is widened so a long-running session
    /// (5k subs/sec ≈ 5 days for `2^31`) cannot wrap into the `-1`
    /// sentinel. `wire_req_id` masks off the sign bit and casts to
    /// `i32`, so even past `i32::MAX` we stay strictly non-negative
    /// and never collide with `-1`.
    #[test]
    fn wire_req_id_clamps_positive_past_i32_max() {
        use super::super::wire_req_id;
        // Below i32::MAX: pass through unchanged.
        assert_eq!(wire_req_id(1), 1);
        assert_eq!(wire_req_id(i64::from(i32::MAX)), i32::MAX);
        // At i32::MAX + 1: the sign-bit mask wraps to 0 (NOT -1).
        assert_eq!(wire_req_id(i64::from(i32::MAX) + 1), 0);
        // Way past i32::MAX: stays non-negative (mask clears the
        // sign bit). `assert!(wire >= 0)` already implies
        // `wire != -1`, so the second assert was redundant -- pin
        // the exact derived value instead.
        for n in 0..256_i64 {
            let v = i64::from(i32::MAX) + 1 + n * 1_000_000;
            let wire = wire_req_id(v);
            let expected = (v & i64::from(i32::MAX)) as i32;
            assert_eq!(wire, expected, "wire id must match low-31-bit mask of {v}");
        }
        // Counter value 2^32: low 31 bits clear, masks to 0.
        assert_eq!(wire_req_id(1_i64 << 32), 0);
        // Counter value 2^32 + 7: clamps to 7.
        assert_eq!(wire_req_id((1_i64 << 32) + 7), 7);
    }

    /// Transient disconnect reasons must NOT short-circuit -- they
    /// should produce a retry delay so the
    /// reconnect loop proceeds. Paired with the permanent-reasons
    /// test above, this pins the exact set that triggers the
    /// shutdown-store-break path versus the continue'session path.
    #[test]
    fn reconnect_login_rejection_transient_reasons_do_not_short_circuit() {
        let transient = [
            RemoveReason::TimedOut,
            RemoveReason::ServerRestarting,
            RemoveReason::TooManyRequests,
            RemoveReason::ClientForcedDisconnect,
            RemoveReason::Unspecified,
        ];
        for reason in transient {
            assert!(
                super::super::reconnect_delay(reason).is_some(),
                "reason {reason:?} must be classified as transient so the reconnect \
                 path keeps looping instead of tearing down the I/O thread"
            );
        }
    }

    /// A rejecting `REQ_RESPONSE` (here `MaxStreamsReached`) must untrack the
    /// exact subscription it answers, correlated by `req_id`. After the
    /// rejection the contract is gone from `active_subs` — so it is absent
    /// both from `active_subscriptions()` and from the reconnect-replay set,
    /// which is a clone of `active_subs`. A second, accepted subscription on a
    /// different `req_id` stays tracked and replayable.
    #[test]
    fn rejected_req_response_untracks_sub_and_is_not_replayed() {
        use super::super::protocol::{PendingSub, SubscriptionKind};
        use std::collections::HashMap;

        let rejected = Contract::stock("AAAA");
        let accepted = Contract::stock("BBBB");

        let active_subs: ActiveSubs = Arc::new(Mutex::new(HashMap::from([
            ((SubscriptionKind::Trade, rejected.clone()), (1, 1)),
            ((SubscriptionKind::Trade, accepted.clone()), (1, 1)),
        ])));
        let active_full_subs: ActiveFullSubs = Arc::default();

        let pending_subs: PendingSubs = Arc::new(Mutex::new(HashMap::new()));
        pending_subs.lock().unwrap().insert(
            10,
            PendingSubEntry {
                sub: Some(PendingSub::Contract(
                    SubscriptionKind::Trade,
                    rejected.clone(),
                )),
                answered: Vec::new(),
                recorded_at: std::time::Instant::now(),
            },
        );
        pending_subs.lock().unwrap().insert(
            11,
            PendingSubEntry {
                sub: Some(PendingSub::Contract(
                    SubscriptionKind::Trade,
                    accepted.clone(),
                )),
                answered: Vec::new(),
                recorded_at: std::time::Instant::now(),
            },
        );

        // req_id 10 is rejected: the server hit the account stream cap.
        apply_req_response(
            10,
            StreamResponseType::MaxStreamsReached,
            &pending_subs,
            &active_subs,
            &active_full_subs,
        );
        // req_id 11 is accepted: stays tracked.
        apply_req_response(
            11,
            StreamResponseType::Subscribed,
            &pending_subs,
            &active_subs,
            &active_full_subs,
        );

        let tracked = active_subs.lock().unwrap().clone();
        assert!(
            !tracked.keys().any(|(_, c)| *c == rejected),
            "a rejected subscription must be removed from active_subs"
        );
        assert!(
            tracked.keys().any(|(_, c)| *c == accepted),
            "an accepted subscription must remain tracked"
        );

        // The reconnect replay snapshots `active_subs`; the rejected contract
        // is therefore not in the replay set and will not be re-attempted.
        let replay_snapshot = active_subs.lock().unwrap().clone();
        assert!(
            !replay_snapshot.keys().any(|(_, c)| *c == rejected),
            "rejected subscription must not appear in the reconnect replay set"
        );

        // Both responses consumed their pending entries.
        assert!(
            pending_subs.lock().unwrap().is_empty(),
            "pending registry must be drained once both responses land"
        );
    }

    /// An unknown `req_id` (the `-1` uncorrelated sentinel, or any id with no
    /// pending entry) must leave the tracked set untouched: without a
    /// correlation, untracking would risk dropping a healthy subscription.
    #[test]
    fn uncorrelated_req_response_leaves_tracked_set_intact() {
        use super::super::protocol::SubscriptionKind;
        use std::collections::HashMap;

        let contract = Contract::stock("CCCC");
        let active_subs: ActiveSubs = Arc::new(Mutex::new(HashMap::from([(
            (SubscriptionKind::Trade, contract.clone()),
            (1, 1),
        )])));
        let active_full_subs: ActiveFullSubs = Arc::default();
        let pending_subs: PendingSubs = Arc::new(Mutex::new(HashMap::new()));

        apply_req_response(
            -1,
            StreamResponseType::Error,
            &pending_subs,
            &active_subs,
            &active_full_subs,
        );

        assert_eq!(
            active_subs.lock().unwrap().len(),
            1,
            "an uncorrelated rejection must not drop a tracked subscription"
        );
    }

    /// A rejecting `REQ_RESPONSE` for a full-stream subscribe untracks the
    /// matching `(kind, sec_type)` entry from `active_full_subs`.
    #[test]
    fn rejected_full_stream_req_response_untracks_full_sub() {
        use super::super::protocol::{PendingSub, SubscriptionKind};
        use crate::tdbe::types::enums::SecType;
        use std::collections::HashMap;

        let active_subs: ActiveSubs = Arc::default();
        let active_full_subs: ActiveFullSubs = Arc::new(Mutex::new(HashMap::from([(
            (SubscriptionKind::Trade, SecType::Option),
            (1, 1),
        )])));
        let pending_subs: PendingSubs = Arc::new(Mutex::new(HashMap::new()));
        pending_subs.lock().unwrap().insert(
            7,
            PendingSubEntry {
                sub: Some(PendingSub::Full(SubscriptionKind::Trade, SecType::Option)),
                answered: Vec::new(),
                recorded_at: std::time::Instant::now(),
            },
        );

        apply_req_response(
            7,
            StreamResponseType::InvalidPerms,
            &pending_subs,
            &active_subs,
            &active_full_subs,
        );

        assert!(
            active_full_subs.lock().unwrap().is_empty(),
            "a rejected full-stream subscription must be removed from active_full_subs"
        );
    }

    /// A subscribe whose send succeeds records both its tracked reference and
    /// its `req_id` correlation as one operation under a single `pending_subs`
    /// lock hold; a subscribe whose send fails rolls both back under that same
    /// hold. So a reconnect's pending-locked snapshot+clear can never observe
    /// the reference without the correlation (or a half-applied subscribe).
    ///
    /// The offline harness cannot force the precise two-thread deschedule that a
    /// split-lock version would need to lose a subscription, so this asserts the
    /// atomicity structurally: `track_inflight_subscribe` is the one path that
    /// mutates the tracked set, the pending registry, and the wire send for a
    /// subscribe, and it leaves them consistent on both send outcomes. A
    /// duplicate whose send succeeds adds a second reference (one entry, count
    /// two) and its own correlation.
    #[test]
    fn track_inflight_subscribe_atomic_over_reference_correlation_and_send() {
        use super::super::protocol::{PendingSub, SubscriptionKind};
        use std::collections::HashMap;

        let contract = Contract::stock("AAPL");
        let key = (SubscriptionKind::Trade, contract.clone());
        let active_subs: ActiveSubs = Arc::default();
        let pending_subs: PendingSubs = Arc::new(Mutex::new(HashMap::new()));

        track_inflight_subscribe(
            &pending_subs,
            &active_subs,
            SubscriptionKind::Trade,
            contract.clone(),
            1,
            PendingSub::Contract(SubscriptionKind::Trade, contract.clone()),
            &mut None,
            || Ok(()),
        )
        .expect("send succeeds");
        {
            let subs = active_subs.lock().unwrap();
            assert_eq!(subs.len(), 1, "one tracked entry");
            assert_eq!(subs[&key].0, 1, "at one reference");
        }
        assert!(
            pending_subs.lock().unwrap().contains_key(&1),
            "the correlation must be recorded alongside the reference"
        );

        // A duplicate whose send succeeds: second reference, its own correlation.
        track_inflight_subscribe(
            &pending_subs,
            &active_subs,
            SubscriptionKind::Trade,
            contract.clone(),
            2,
            PendingSub::Contract(SubscriptionKind::Trade, contract.clone()),
            &mut None,
            || Ok(()),
        )
        .expect("duplicate send succeeds");
        {
            let subs = active_subs.lock().unwrap();
            assert_eq!(subs.len(), 1, "still one entry after a duplicate");
            assert_eq!(subs[&key].0, 2, "duplicate adds a second reference");
        }
        assert_eq!(
            pending_subs.lock().unwrap().len(),
            2,
            "each subscribe records its own correlation"
        );

        // A third subscribe whose send FAILS rolls its reference and correlation
        // back under the same lock: count returns to two, no third correlation.
        track_inflight_subscribe(
            &pending_subs,
            &active_subs,
            SubscriptionKind::Trade,
            contract.clone(),
            3,
            PendingSub::Contract(SubscriptionKind::Trade, contract.clone()),
            &mut None,
            || {
                Err(crate::error::Error::Stream {
                    kind: crate::error::StreamErrorKind::Disconnected,
                    message: "full (test)".to_string(),
                })
            },
        )
        .expect_err("send fails");
        {
            let subs = active_subs.lock().unwrap();
            assert_eq!(subs[&key].0, 2, "a failed send rolls its reference back");
        }
        let pending = pending_subs.lock().unwrap();
        assert!(
            !pending.contains_key(&3),
            "a failed send rolls its correlation back"
        );
        assert_eq!(pending.len(), 2, "only the two live correlations remain");
    }

    /// An unsubscribe whose send succeeds drops the tracked entry and evicts its
    /// in-flight correlation as one operation under a single `pending_subs` lock
    /// hold, so a concurrent same-identity re-subscribe cannot slip between the
    /// send and the untrack and have its fresh state evicted while it is live.
    ///
    /// The offline harness cannot force the precise two-thread deschedule that a
    /// split-lock version would need to strand a phantom reference, so this
    /// asserts the atomicity structurally: `send_then_untrack_on_unsubscribe` is
    /// the one path that sends and removes both, and it leaves neither behind. A
    /// stale correlation for a different identity is untouched.
    #[test]
    fn send_then_untrack_on_unsubscribe_removes_reference_and_correlation_together() {
        use super::super::protocol::{PendingSub, SubscriptionKind};
        use std::collections::HashMap;

        let gone = Contract::stock("AAPL");
        let kept = Contract::stock("MSFT");
        let active_subs: ActiveSubs = Arc::new(Mutex::new(HashMap::from([
            ((SubscriptionKind::Trade, gone.clone()), (1, 1)),
            ((SubscriptionKind::Trade, kept.clone()), (1, 1)),
        ])));
        let pending_subs: PendingSubs = Arc::new(Mutex::new(HashMap::new()));
        pending_subs.lock().unwrap().insert(
            1,
            PendingSubEntry {
                sub: Some(PendingSub::Contract(SubscriptionKind::Trade, gone.clone())),
                answered: Vec::new(),
                recorded_at: std::time::Instant::now(),
            },
        );
        pending_subs.lock().unwrap().insert(
            2,
            PendingSubEntry {
                sub: Some(PendingSub::Contract(SubscriptionKind::Trade, kept.clone())),
                answered: Vec::new(),
                recorded_at: std::time::Instant::now(),
            },
        );

        send_then_untrack_on_unsubscribe(
            &pending_subs,
            &active_subs,
            SubscriptionKind::Trade,
            &gone,
            &PendingSub::Contract(SubscriptionKind::Trade, gone.clone()),
            0,
            &mut None,
            || Ok(true),
        )
        .expect("unsubscribe send succeeds");

        // Scope these guards so they are released before the second call, which
        // re-acquires the same tracked-set and pending locks.
        {
            let subs = active_subs.lock().unwrap();
            assert!(
                !subs.keys().any(|(_, c)| *c == gone),
                "the unsubscribed identity's reference must be gone"
            );
            assert!(
                subs.keys().any(|(_, c)| *c == kept),
                "another identity's reference must survive"
            );
            let pending = pending_subs.lock().unwrap();
            assert!(
                !pending
                    .values()
                    .any(|e| e.sub
                        == Some(PendingSub::Contract(SubscriptionKind::Trade, gone.clone()))),
                "the unsubscribed identity's correlation must be evicted"
            );
            assert!(
                pending
                    .values()
                    .any(|e| e.sub
                        == Some(PendingSub::Contract(SubscriptionKind::Trade, kept.clone()))),
                "another identity's correlation must survive"
            );
        }

        // An unsubscribe whose send FAILS must leave the identity tracked (it is
        // still live on the wire) and surface the error.
        let err = send_then_untrack_on_unsubscribe(
            &pending_subs,
            &active_subs,
            SubscriptionKind::Trade,
            &kept,
            &PendingSub::Contract(SubscriptionKind::Trade, kept.clone()),
            0,
            &mut None,
            || {
                Err(crate::error::Error::Stream {
                    kind: crate::error::StreamErrorKind::Disconnected,
                    message: "full (test)".to_string(),
                })
            },
        )
        .expect_err("a failing unsubscribe send surfaces its error");
        assert!(matches!(err, crate::error::Error::Stream { .. }));
        assert!(
            active_subs.lock().unwrap().keys().any(|(_, c)| *c == kept),
            "a failed unsubscribe send must leave the identity tracked"
        );
    }

    /// The server's answer to a request a caller waits for goes to that caller
    /// alone, never to the stream, where a local server would forward it as a
    /// second answer. An unsubscribe leaves a subscribe's caller waiting, and
    /// the subscribe's answer then settles nothing in the tracked set, so its
    /// refusal cannot drop a later subscribe of the same contract. An answer
    /// nobody waits for stays on the stream. Every caller still waiting when the
    /// connection drops is answered from the replayed subscribe.
    #[test]
    fn an_answer_goes_to_the_caller_waiting_for_it() {
        use super::super::protocol::{PendingSub, SubscriptionKind::Trade};
        use tokio::sync::oneshot;

        let aapl = Contract::stock("AAPL");
        let identity = PendingSub::Contract(Trade, aapl.clone());
        let active_subs: ActiveSubs = Arc::default();
        let active_full_subs: ActiveFullSubs = Arc::default();
        let pending_subs: PendingSubs = Arc::default();
        let subscribe = |req_id, answered: &mut Option<_>| {
            track_inflight_subscribe(
                &pending_subs,
                &active_subs,
                Trade,
                aapl.clone(),
                req_id,
                identity.clone(),
                answered,
                || Ok(()),
            )
            .expect("subscribe send succeeds");
        };
        let answer = |req_id, result| {
            apply_req_response(
                req_id,
                result,
                &pending_subs,
                &active_subs,
                &active_full_subs,
            )
        };

        let (first, mut first_answer) = oneshot::channel();
        subscribe(1, &mut Some(first));
        let (removal, mut removal_answer) = oneshot::channel();
        send_then_untrack_on_unsubscribe(
            &pending_subs,
            &active_subs,
            Trade,
            &aapl,
            &identity,
            2,
            &mut Some(removal),
            || Ok(true),
        )
        .expect("unsubscribe send succeeds");
        subscribe(3, &mut None);

        assert!(answer(1, StreamResponseType::MaxStreamsReached));
        assert_eq!(
            first_answer.try_recv(),
            Ok(StreamResponseType::MaxStreamsReached)
        );
        assert!(
            active_subs
                .lock()
                .unwrap()
                .contains_key(&(Trade, aapl.clone())),
            "the refused subscribe was unsubscribed; the later one stays"
        );
        assert!(answer(2, StreamResponseType::Subscribed));
        assert_eq!(
            removal_answer.try_recv(),
            Ok(StreamResponseType::Subscribed)
        );
        assert!(!answer(3, StreamResponseType::Subscribed));

        // Two callers of one subscription and one of an unsubscribe are
        // unanswered as the connection drops: nothing answers the last any
        // more, and the subscribe that restores the other answers both.
        let callers = [4, 5].map(|req_id| {
            let (answered, caller) = oneshot::channel();
            subscribe(req_id, &mut Some(answered));
            caller
        });
        let (removal, mut removal_answer) = oneshot::channel();
        pending_subs.lock().unwrap().insert(
            7,
            PendingSubEntry {
                sub: None,
                answered: vec![removal],
                recorded_at: Instant::now(),
            },
        );
        let mut waiting = HashMap::new();
        collect_waiting(&mut pending_subs.lock().unwrap(), &mut waiting);
        assert_eq!(
            removal_answer.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        );
        let (_refs, generation) = active_subs.lock().unwrap()[&(Trade, aapl.clone())];
        track_replay_correlation_if_tracked(
            &pending_subs,
            &active_subs,
            Trade,
            &aapl,
            generation,
            6,
            identity.clone(),
            waiting.remove(&identity).unwrap_or_default(),
        );
        assert!(answer(6, StreamResponseType::Subscribed));
        for mut caller in callers {
            assert_eq!(caller.try_recv(), Ok(StreamResponseType::Subscribed));
        }
    }

    /// From a drop on, requests are taken without a connection, and the caller
    /// of an unsubscribe the drop left unanswered stops waiting at once, before
    /// the policy decides on a reconnect. When the I/O thread then ends for
    /// good, here as the policy gives up, requests need a connection again, and
    /// a subscribe's caller still waiting sees its answer channel close,
    /// although the client keeps the registry the caller waited in.
    #[test]
    fn a_drop_settles_the_waiting_callers() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let socket = std::net::TcpStream::connect(addr).expect("connect loopback");
        drop(listener);
        let tls =
            rustls::ClientConfig::builder_with_provider(Arc::new(crate::ring_crypto_provider()))
                .with_safe_default_protocol_versions()
                .expect("ring supports the default versions")
                .with_root_certificates(rustls::RootCertStore::empty())
                .with_no_client_auth();
        let tls = rustls::ClientConnection::new(
            Arc::new(tls),
            "localhost".try_into().expect("a valid server name"),
        )
        .expect("client connection");

        let subscribe = protocol::PendingSub::Contract(
            protocol::SubscriptionKind::Trade,
            Contract::stock("AAPL"),
        );
        let pending_subs: PendingSubs = Arc::default();
        let [mut answer, removal_answer] =
            [(1, Some(subscribe)), (2, None)].map(|(req_id, sub)| {
                let (answered, answer) = tokio::sync::oneshot::channel();
                pending_subs.lock().unwrap().insert(
                    req_id,
                    PendingSubEntry {
                        sub,
                        answered: vec![answered],
                        recorded_at: Instant::now(),
                    },
                );
                answer
            });
        let stream_down: Arc<AtomicBool> = Arc::default();
        let decided = Arc::new(Mutex::new((removal_answer, None)));
        let policy = {
            let (stream_down, decided) = (Arc::clone(&stream_down), Arc::clone(&decided));
            ReconnectPolicy::Custom(Arc::new(move |_, _| {
                let (removal_answer, seen) = &mut *decided.lock().unwrap();
                *seen = Some((
                    stream_down.load(Ordering::Relaxed),
                    removal_answer.try_recv(),
                ));
                None
            }))
        };
        let (_cmd_tx, cmd_rx) = std_mpsc::sync_channel(1);
        let (producer, _poller) = build_poller_producer(
            64,
            Arc::new(RingCursors::new()),
            AdaptiveWaitStrategy::low_latency(),
        );
        io_loop(IoLoopArgs {
            stream: rustls::StreamOwned::new(tls, socket),
            cmd_rx,
            producer,
            ring_size: 64,
            shutdown: Arc::default(),
            authenticated: Arc::new(AtomicBool::new(true)),
            reconnects_exhausted: Arc::default(),
            permissions: String::new(),
            pending_control: Vec::new(),
            policy,
            wait_ms: 1,
            wait_max_ms: 1,
            wait_rate_limited_ms: 1,
            wait_server_restart_ms: 1,
            jitter: JitterMode::None,
            replay_burst_size: 50,
            replay_pace_ms: 0,
            creds: Credentials::new("user@example.com", "pw"),
            hosts: Vec::new(),
            active_subs: Arc::default(),
            active_full_subs: Arc::default(),
            pending_subs: Arc::clone(&pending_subs),
            stream_down: Arc::clone(&stream_down),
            dropped: Arc::default(),
            connect_timeout: Duration::from_secs(1),
            read_timeout: Duration::from_secs(1),
            io_read_slice: Duration::from_millis(50),
            keepalive: connection::TcpKeepaliveSpec {
                idle: Duration::from_secs(5),
                interval: Duration::from_secs(2),
                retries: 2,
            },
            last_event_at_ns: Arc::default(),
            connected_addr: Arc::default(),
            next_req_id: Arc::default(),
            io_faulted: Arc::default(),
        });

        assert_eq!(
            decided.lock().unwrap().1,
            Some((true, Err(tokio::sync::oneshot::error::TryRecvError::Closed)))
        );
        assert!(!stream_down.load(Ordering::Relaxed));
        assert_eq!(
            answer.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed)
        );
    }

    /// A reconnect-replay correlation is recorded only for the SAME subscription
    /// instance the replay snapshotted: the identity must still be tracked AND
    /// carry the generation it had at snapshot time. This covers all three
    /// concurrent-unsubscribe outcomes so no stale correlation for the replay
    /// `req_id` can later `dec_active` a live instance:
    ///  - identity still tracked at the same generation -> correlation recorded;
    ///  - identity unsubscribed (entry gone) -> skipped;
    ///  - identity unsubscribed then re-subscribed (a NEW generation) -> skipped,
    ///    because the fresh instance registered its own correlation and a
    ///    rejection of the stale replay `req_id` must not drop it.
    ///
    /// The offline harness cannot force the write-then-register deschedule
    /// against a live reconnect loop, so this asserts the guard structurally.
    #[test]
    fn replay_correlation_recorded_only_for_snapshotted_instance() {
        use super::super::protocol::{PendingSub, SubscriptionKind};
        use std::collections::HashMap;

        let contract = Contract::stock("AAPL");
        let sub = PendingSub::Contract(SubscriptionKind::Trade, contract.clone());

        // Same instance (generation 7 at snapshot, still 7): correlation recorded.
        let active_subs: ActiveSubs = Arc::new(Mutex::new(HashMap::from([(
            (SubscriptionKind::Trade, contract.clone()),
            (1, 7),
        )])));
        let pending_subs: PendingSubs = Arc::new(Mutex::new(HashMap::new()));
        track_replay_correlation_if_tracked(
            &pending_subs,
            &active_subs,
            SubscriptionKind::Trade,
            &contract,
            7,
            5,
            sub.clone(),
            Vec::new(),
        );
        assert!(
            pending_subs.lock().unwrap().contains_key(&5),
            "the snapshotted instance records its replay correlation"
        );

        // Unsubscribed (entry gone): skipped.
        let active_gone: ActiveSubs = Arc::default();
        let pending_gone: PendingSubs = Arc::new(Mutex::new(HashMap::new()));
        let (answered, mut answer) = tokio::sync::oneshot::channel();
        track_replay_correlation_if_tracked(
            &pending_gone,
            &active_gone,
            SubscriptionKind::Trade,
            &contract,
            7,
            6,
            sub.clone(),
            vec![answered],
        );
        assert!(
            pending_gone.lock().unwrap().is_empty(),
            "an unsubscribed identity records no stale replay correlation"
        );
        assert_eq!(
            answer.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed),
            "nothing is left to answer the caller of its subscribe"
        );

        // Unsubscribed then re-subscribed: same identity, NEW generation (9 != 7).
        // The stale replay correlation must be skipped so a later rejection of
        // req_id 6 cannot dec_active the fresh instance.
        let active_resub: ActiveSubs = Arc::new(Mutex::new(HashMap::from([(
            (SubscriptionKind::Trade, contract.clone()),
            (1, 9),
        )])));
        let pending_resub: PendingSubs = Arc::new(Mutex::new(HashMap::new()));
        track_replay_correlation_if_tracked(
            &pending_resub,
            &active_resub,
            SubscriptionKind::Trade,
            &contract,
            7,
            6,
            sub,
            Vec::new(),
        );
        assert!(
            pending_resub.lock().unwrap().is_empty(),
            "a re-subscribed identity at a new generation records no stale replay correlation"
        );
    }

    /// The reconnect snapshot drain discards every command queued before it, so
    /// a subscribe enqueued in the window between the pre-dial discard and the
    /// snapshot cannot be written a second time (uncorrelated) by the post-replay
    /// drain — its identity is instead re-driven, and correlated, by the replay.
    /// `Shutdown` survives as a teardown signal.
    ///
    /// The offline harness cannot force the full reconnect-phase deschedule, so
    /// this asserts the drain primitive the snapshot uses: it empties queued
    /// `WriteFrame`s and reports `Shutdown`.
    #[test]
    fn snapshot_drain_discards_queued_writes_and_reports_shutdown() {
        use super::super::events::IoCommand;
        use crate::tdbe::types::enums::StreamMsgType;
        use std::sync::atomic::{AtomicBool, Ordering};

        let (tx, rx) = std::sync::mpsc::sync_channel::<IoCommand>(8);
        let shutdown = AtomicBool::new(false);

        // Two subscribe frames queued before the snapshot: both discarded, no
        // teardown, channel emptied (the replay re-drives their identities).
        tx.try_send(IoCommand::WriteFrame {
            code: StreamMsgType::Ping,
            payload: vec![1],
        })
        .unwrap();
        tx.try_send(IoCommand::WriteFrame {
            code: StreamMsgType::Ping,
            payload: vec![2],
        })
        .unwrap();
        assert!(!drain_stale_queued_writes(&rx, &shutdown));
        assert!(!shutdown.load(Ordering::Relaxed));
        assert!(matches!(
            rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));

        // A queued Shutdown is reported and sets the teardown flag.
        tx.try_send(IoCommand::WriteFrame {
            code: StreamMsgType::Ping,
            payload: vec![3],
        })
        .unwrap();
        tx.try_send(IoCommand::Shutdown).unwrap();
        assert!(drain_stale_queued_writes(&rx, &shutdown));
        assert!(shutdown.load(Ordering::Relaxed));
    }

    /// A correlation older than the TTL is swept, that of an unsubscribe even
    /// while its caller waits, since ThetaData leaves some unanswered. A tracked
    /// subscribe somebody waits on survives, and a fresh one.
    ///
    /// This bounds the registry against a server that suppresses a
    /// `REQ_RESPONSE` (or answers with the uncorrelated `-1` sentinel a
    /// matching `remove` can never key on) over a long-lived session that
    /// never reconnects.
    #[test]
    fn stale_pending_correlations_are_evicted_by_ttl() {
        let fresh = Instant::now();
        let stale = fresh - PENDING_SUB_TTL - Duration::from_secs(1);
        let tracked = || {
            Some(protocol::PendingSub::Contract(
                protocol::SubscriptionKind::Trade,
                Contract::stock("AAPL"),
            ))
        };
        let ((waited_on, _answer), (unsubscribe, _never)) = (
            tokio::sync::oneshot::channel(),
            tokio::sync::oneshot::channel(),
        );
        let (abandoned, _) = tokio::sync::oneshot::channel();
        let mut map: HashMap<i32, PendingSubEntry> = [
            (1, stale, tracked(), vec![]),
            (2, fresh, tracked(), vec![]),
            (3, stale, tracked(), vec![waited_on]),
            (4, stale, tracked(), vec![abandoned]),
            (5, stale, None, vec![unsubscribe]),
        ]
        .into_iter()
        .map(|(req_id, recorded_at, sub, answered)| {
            let entry = PendingSubEntry {
                sub,
                answered,
                recorded_at,
            };
            (req_id, entry)
        })
        .collect();

        evict_stale_pending(&mut map);

        let mut kept: Vec<_> = map.into_keys().collect();
        kept.sort_unstable();
        assert_eq!(kept, [2, 3]);
    }

    /// Source guard for the reconnect path. Once the new login succeeds, the
    /// delta and contract caches are cleared before the re-subscribe replay,
    /// so the new session's first rows are not decoded against the old
    /// session's baselines and reused contract ids do not resolve to the old
    /// session's contracts. The session is marked live
    /// (`authenticated.store(true, ...)`) and announced (`LoginSuccess`) only
    /// after the replay and the queued-command drain, never right after
    /// login, so a socket that breaks mid-replay never reads as live.
    ///
    /// The live flip and the announcement are counted over the whole
    /// production region rather than searched for after an anchor, so one
    /// re-inserted ahead of the anchors still fails the guard.
    #[test]
    fn reconnect_marks_live_only_after_replay_in_source() {
        let src = include_str!("mod.rs");
        let cfg_test_pos = src
            .find("#[cfg(test)]\nmod tests")
            .expect("test module marker present");
        let prod = &src[..cfg_test_pos];

        let find = |needle: &str| {
            prod.find(needle)
                .unwrap_or_else(|| panic!("`{needle}` present in the io_loop"))
        };
        // The reconnect path's post-login socket setup, then the reader swap
        // the replay writes target.
        let reconnect_login = find("failed to set read timeout on reconnect");
        let reader_swap = find("Replace the reader with the new stream so the replay writes");
        let resubscribe_pos = find("Re-subscribe all active subscriptions on the new connection");
        let queued_drain_pos = find("Drain any commands that queued up during reconnection");
        assert!(reconnect_login < reader_swap && reader_swap < resubscribe_pos);

        let reset_region = &prod[reconnect_login..reader_swap];
        for clear in ["delta_state.clear();", "local_contracts.clear();"] {
            assert!(
                reset_region.contains(clear),
                "the reconnect path must run `{clear}` before the re-subscribe replay"
            );
        }

        assert_eq!(
            prod.matches("authenticated.store(true").count(),
            1,
            "the io_loop marks a session live in exactly one place, after the reconnect replay"
        );
        let live_flip_pos = find("authenticated.store(true");
        assert!(
            resubscribe_pos < live_flip_pos && queued_drain_pos < live_flip_pos,
            "the live flip must come after the re-subscribe replay and the queued-command drain"
        );

        assert_eq!(
            prod.matches("StreamControl::LoginSuccess").count(),
            2,
            "LoginSuccess is published once for the initial login and once per reconnect"
        );
        let login_success_pos = prod
            .rfind("StreamControl::LoginSuccess")
            .expect("reconnect LoginSuccess present");
        assert!(
            queued_drain_pos < login_success_pos,
            "the post-reconnect LoginSuccess must be published after the queued-command drain"
        );
    }

    /// Source guard: every reconnect-path replay/drain failure
    /// branch that re-enters the session loop must first set
    /// `pending_drop`, so a broken reconnected socket re-enters
    /// reconnect on the originating class instead of being re-read as a
    /// generic timeout. Counts the `continue 'session` sites in the
    /// replay/drain region and asserts each is immediately preceded by a
    /// `pending_drop = Some(disconnect)` assignment.
    #[test]
    fn reconnect_replay_failures_set_pending_drop_before_continue() {
        let src = include_str!("mod.rs");
        let cfg_test_pos = src
            .find("#[cfg(test)]\nmod tests")
            .expect("test module marker present");
        let prod = &src[..cfg_test_pos];

        // Scope to the replay + queued-drain region: from the reader swap
        // to the post-drain live flip.
        let start = prod
            .find("Replace the reader with the new stream so the replay writes")
            .expect("reconnect-path reader swap present");
        let end_rel = prod[start..]
            .find("Replay is proven on the fresh socket")
            .expect("post-drain live-flip comment present");
        let region = &prod[start..start + end_rel];

        // The `continue 'session` sites in this region are all
        // socket-broke-mid-replay escalations; each must be reconnect-
        // pending-marked. `break 'session` (shutdown) sites are exempt.
        let continue_sites = region.matches("continue 'session;").count();
        assert!(
            continue_sites >= 3,
            "expected the three replay/drain failure escalations; found {continue_sites}"
        );
        let pending_marks = region.matches("pending_drop = Some(disconnect);").count();
        assert_eq!(
            pending_marks, continue_sites,
            "every replay/drain `continue 'session` must be preceded by a \
             `pending_drop = Some(disconnect)` so the broken socket re-enters reconnect \
             on the originating class; found {pending_marks} marks for {continue_sites} \
             continue sites"
        );
    }

    /// Exhaustion is recorded before the event is published, and recorded
    /// even when the publish fails.
    ///
    /// `try_publish` is the only publish path the io_loop uses, so a consumer
    /// that lets the ring fill loses the event. Losing the event is
    /// survivable: the status still answers. Losing the store is not, because
    /// nothing else sets it and the session it belongs to is over, so a
    /// caller would go on being told the session is still trying.
    ///
    /// This replaces a test that counted construction sites and matched
    /// source phrases in this file. That one passed with the store flipped to
    /// `false`, which is the single change it existed to catch.
    #[test]
    fn exhaustion_is_recorded_even_when_the_ring_is_full() {
        let flag = AtomicBool::new(false);
        let dropped = AtomicU64::new(0);

        // A ring that is always full: the event never lands.
        mark_and_publish_exhausted(
            &flag,
            &dropped,
            client_drop(DisconnectCause::ReadTimeout(Duration::from_secs(30))),
            7,
            |_event| Err(()),
        );
        assert!(
            flag.load(Ordering::Acquire),
            "a failed publish must still leave the session recorded as exhausted"
        );
        assert_eq!(
            dropped.load(Ordering::Relaxed),
            1,
            "a lost terminal event is counted as a drop"
        );

        // A ring with room: the event lands, carrying the caller's own reason
        // and attempt count rather than a value inherited from elsewhere.
        let flag = AtomicBool::new(false);
        let dropped = AtomicU64::new(0);
        let mut seen = None;
        mark_and_publish_exhausted(
            &flag,
            &dropped,
            (
                RemoveReason::AccountAlreadyConnected,
                DisconnectCause::ServerSent,
            ),
            3,
            |event| {
                seen = Some(event);
                Ok(())
            },
        );
        assert!(flag.load(Ordering::Acquire));
        assert_eq!(dropped.load(Ordering::Relaxed), 0);
        match seen {
            Some(FpssEventInternal::Control(StreamControl::ReconnectsExhausted {
                reason,
                cause,
                attempts,
            })) => {
                assert_eq!(reason, RemoveReason::AccountAlreadyConnected);
                assert_eq!(cause, DisconnectCause::ServerSent);
                assert_eq!(attempts, 3);
            }
            other => panic!("expected a ReconnectsExhausted event, got {other:?}"),
        }
    }
}
