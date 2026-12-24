//! Shared application state for the REST + WebSocket server.
//!
//! Holds the unified `Client` client, connection flags, per-client
//! WebSocket channels, and shutdown plumbing. All fields are `Send + Sync`
//! behind `Arc` so axum can cheaply clone state into each handler.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use axum::extract::ws::Utf8Bytes;
use thetadatadx::{Client, MarketDataClient};
use tokio::sync::mpsc;

/// Default per-client channel capacity. Matches the old `broadcast::channel(4096)`.
///
/// At ~10k events/sec peak (market open), 4096 gives ~400ms of headroom
/// before a slow WebSocket consumer starts dropping events.
///
/// An operator can override this with the `THETADATADX_WS_CLIENT_CAPACITY`
/// env var (see [`ws_client_capacity`]) — a larger buffer trades memory for
/// more headroom against a slow consumer on a high-rate stream.
const WS_CLIENT_CAPACITY: usize = 4096;

/// Environment variable that overrides the per-client WS channel capacity.
const ENV_WS_CLIENT_CAPACITY: &str = "THETADATADX_WS_CLIENT_CAPACITY";

/// Resolve the per-client WS channel capacity from the environment, falling
/// back to [`WS_CLIENT_CAPACITY`] when `THETADATADX_WS_CLIENT_CAPACITY` is
/// unset, unparseable, or zero. A zero-capacity bounded `mpsc::channel`
/// would reject every `try_send`, so it is treated as invalid and ignored.
fn ws_client_capacity() -> usize {
    ws_client_capacity_from(std::env::var(ENV_WS_CLIENT_CAPACITY).ok().as_deref())
}

/// Pure core of [`ws_client_capacity`], split out so the override and the
/// fallback-on-invalid behaviour can be tested without touching env state.
fn ws_client_capacity_from(raw: Option<&str>) -> usize {
    raw.and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(WS_CLIENT_CAPACITY)
}

/// WebSocket option-`strike` wire encoding.
///
/// `Terminal` emits and accepts the JVM terminal's 1/10-cent integer (a
/// `$570` strike is `570000`) — the exact drop-in wire form. `Dollars`
/// emits and accepts a dollar value (`570`), the SDK's convenience form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum StrikeFormat {
    /// The JVM terminal's 1/10-cent integer (a `$570` strike is `570000`).
    Terminal,
    /// A dollar value (a `$570` strike is `570`).
    Dollars,
}

/// FPSS (streaming) channel health, mirroring the JVM terminal's four
/// reported states (`/v3/terminal/fpss/status` and the WS STATUS heartbeat).
///
/// Stored as an [`AtomicU8`] on [`Inner`], written from the FPSS event
/// callback and read on every heartbeat and status request. The discriminants
/// are the stored byte values; only [`AppState::set_fpss_status`] ever writes
/// them, so a load always round-trips a known variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FpssStatus {
    /// Socket ack received (code 4), login not yet confirmed — terminal `UNVERIFIED`.
    Unverified = 0,
    /// Authenticated and live — terminal `CONNECTED`.
    Connected = 1,
    /// Server dropped the connection — terminal `DISCONNECTED`.
    Disconnected = 2,
    /// Server or protocol error — terminal `ERROR`.
    Error = 3,
}

impl FpssStatus {
    const fn as_u8(self) -> u8 {
        self as u8
    }

    fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::Unverified,
            1 => Self::Connected,
            3 => Self::Error,
            // `2` and any unreachable byte (only our setter writes) map to
            // the pre-connection default.
            _ => Self::Disconnected,
        }
    }

    /// The one-word terminal status token for this state.
    fn as_terminal_str(self) -> &'static str {
        match self {
            Self::Unverified => "UNVERIFIED",
            Self::Connected => "CONNECTED",
            Self::Disconnected => "DISCONNECTED",
            Self::Error => "ERROR",
        }
    }
}

/// Close signal of the currently active WebSocket session, if any.
///
/// Single-client semantics with REPLACEMENT: when a new client connects,
/// the previous session's `Notify` fires and that session closes its
/// socket. The terminal also serves the newest client alone, but leaves the
/// one before it connected without data. A plain `Mutex` (never held across
/// `.await`) is sufficient; the critical sections are pointer swaps.
#[derive(Default)]
struct WsSessionSlot(std::sync::Mutex<Option<Arc<tokio::sync::Notify>>>);

impl WsSessionSlot {
    /// See [`AppState::begin_ws_session`].
    fn begin(&self) -> Arc<tokio::sync::Notify> {
        let session = Arc::new(tokio::sync::Notify::new());
        let previous = self
            .0
            .lock()
            .expect("ws session lock is never poisoned: critical sections cannot panic")
            .replace(Arc::clone(&session));
        if let Some(previous) = previous {
            tracing::info!("new WebSocket client connected; closing the existing session");
            previous.notify_one();
        }
        session
    }

    /// See [`AppState::end_ws_session`].
    fn end(&self, session: &Arc<tokio::sync::Notify>) {
        let mut slot = self
            .0
            .lock()
            .expect("ws session lock is never poisoned: critical sections cannot panic");
        if slot
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, session))
        {
            *slot = None;
        }
    }
}

/// Shared server state, cloned into every axum handler.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

struct Inner {
    /// Unified client (market-data via Deref to MarketDataClient, streaming via start_streaming).
    client: Client,
    /// Whether MDDS is connected (true after successful init).
    mdds_connected: AtomicBool,
    /// FPSS channel health (set by the FPSS bridge callback from stream
    /// control events). Holds a [`FpssStatus`] discriminant.
    fpss_status: AtomicU8,
    /// Per-client channels: FPSS events -> WebSocket clients (zero-copy fan-out).
    /// Never held across an await, so the event-dispatch thread and the
    /// sessions share it.
    ws_clients: RwLock<Vec<mpsc::Sender<Utf8Bytes>>>,
    /// Shutdown signal.
    shutdown: tokio::sync::Notify,
    /// The currently active WebSocket session (see [`WsSessionSlot`]).
    ws_session: WsSessionSlot,
    /// Per-client WS-send drops: a slow client whose bounded mpsc channel is
    /// full when [`AppState::broadcast_ws`] tries to fan an event to it.
    /// The warning it drives is rate-limited, so one lagged client under a
    /// firehose cannot flood stderr with a warning per event.
    ws_client_dropped: AtomicU64,
    /// WebSocket option-`strike` wire encoding (see [`StrikeFormat`]).
    strike_format: StrikeFormat,
}

/// Emit one rate-limited warning per this many drops so a sustained overrun
/// stays visible without a per-event log flood.
const WS_DROP_WARN_EVERY_N: u64 = 1024;

impl AppState {
    /// Create new app state wrapping a connected `Client`.
    pub fn new(client: Client, strike_format: StrikeFormat) -> Self {
        Self {
            inner: Arc::new(Inner {
                client,
                mdds_connected: AtomicBool::new(true),
                fpss_status: AtomicU8::new(FpssStatus::Disconnected.as_u8()),
                ws_clients: RwLock::new(Vec::new()),
                shutdown: tokio::sync::Notify::new(),
                ws_session: WsSessionSlot::default(),
                ws_client_dropped: AtomicU64::new(0),
                strike_format,
            }),
        }
    }

    /// The WebSocket option-`strike` wire encoding this server serves.
    pub fn strike_format(&self) -> StrikeFormat {
        self.inner.strike_format
    }

    /// Borrow the unified `Client` client.
    pub fn client(&self) -> &Client {
        &self.inner.client
    }

    /// MDDS connection status string matching the JVM terminal.
    ///
    /// Always `CONNECTED` once init succeeds: MDDS is a per-request gRPC
    /// channel with no persistent connection to lose, and the server only
    /// runs if MDDS auth succeeded at startup. There is no live event that
    /// would flip it, so it stays a bool (unlike the four-state FPSS status).
    pub fn mdds_status(&self) -> &'static str {
        if self.inner.mdds_connected.load(Ordering::Acquire) {
            "CONNECTED"
        } else {
            "DISCONNECTED"
        }
    }

    /// FPSS connection status string matching the JVM terminal: one of
    /// `CONNECTED` / `UNVERIFIED` / `DISCONNECTED` / `ERROR`.
    pub fn fpss_status(&self) -> &'static str {
        self.fpss_status_kind().as_terminal_str()
    }

    /// The current FPSS status as the typed enum (the `&str` terminal token
    /// form is [`AppState::fpss_status`]).
    pub fn fpss_status_kind(&self) -> FpssStatus {
        FpssStatus::from_u8(self.inner.fpss_status.load(Ordering::Acquire))
    }

    /// Set the FPSS channel health, driven by the stream control events in
    /// the FPSS bridge callback.
    pub fn set_fpss_status(&self, status: FpssStatus) {
        self.inner
            .fpss_status
            .store(status.as_u8(), Ordering::Release);
    }

    /// Register a new WS client, returning the receiver half of its channel.
    pub fn register_ws_client(&self) -> mpsc::Receiver<Utf8Bytes> {
        let (tx, rx) = mpsc::channel(ws_client_capacity());
        self.clients_mut().push(tx);
        rx
    }

    fn clients_mut(&self) -> std::sync::RwLockWriteGuard<'_, Vec<mpsc::Sender<Utf8Bytes>>> {
        // No critical section can panic, so a poisoned lock holds a whole list.
        self.inner
            .ws_clients
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Fan out an event's JSON, written by `write` only when a WebSocket client
    /// is connected, to every connected client (zero-copy).
    ///
    /// Called on the event-dispatch thread, so it never blocks: a client whose
    /// channel is full loses the event and the server logs a rate-limited
    /// warning (one per [`WS_DROP_WARN_EVERY_N`] drops); a closed client is
    /// pruned.
    pub fn broadcast_ws(&self, write: impl FnOnce() -> Option<String>) {
        let mut saw_closed = false;
        {
            let clients = self
                .inner
                .ws_clients
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            if clients.is_empty() {
                return;
            }
            let Some(json) = write() else { return };
            let event = Utf8Bytes::from(json);
            for tx in clients.iter() {
                match tx.try_send(event.clone()) {
                    Ok(()) => {}
                    Err(mpsc::error::TrySendError::Full(_)) => {
                        let dropped = self
                            .inner
                            .ws_client_dropped
                            .fetch_add(1, Ordering::Relaxed)
                            .wrapping_add(1);
                        if dropped.is_multiple_of(WS_DROP_WARN_EVERY_N) {
                            tracing::warn!(
                                dropped_total = dropped,
                                warn_every_n = WS_DROP_WARN_EVERY_N,
                                "WebSocket client lagged, dropping events"
                            );
                        }
                    }
                    Err(mpsc::error::TrySendError::Closed(_)) => {
                        saw_closed = true;
                    }
                }
            }
        }
        if saw_closed {
            self.cleanup_ws_clients();
        }
    }

    /// Remove senders whose receivers have been dropped (client disconnected).
    pub fn cleanup_ws_clients(&self) {
        self.clients_mut().retain(|tx| !tx.is_closed());
    }

    /// Begin a WebSocket session, atomically replacing any active one.
    ///
    /// Returns the close signal for the NEW session. If another session
    /// was active, its close signal fires so that session sends a Close
    /// frame and exits. `Notify::notify_one` stores a permit when the previous
    /// session has not reached its `notified().await` yet, so the
    /// replacement signal can never be lost to a race.
    pub fn begin_ws_session(&self) -> Arc<tokio::sync::Notify> {
        self.inner.ws_session.begin()
    }

    /// End a WebSocket session previously begun with
    /// [`Self::begin_ws_session`].
    ///
    /// Clears the active slot only when `session` is still the current
    /// one — a replaced session exiting late must not evict its
    /// replacement.
    pub fn end_ws_session(&self, session: &Arc<tokio::sync::Notify>) {
        self.inner.ws_session.end(session);
    }

    /// Signal graceful server shutdown. Stops FPSS streaming if active.
    pub fn shutdown(&self) {
        // Stopping waits for a start under way, which may be trying hosts that
        // do not answer.
        let stream = self.inner.client.stream();
        if stream.is_streaming() {
            stream.stop_streaming();
        }
        self.inner.shutdown.notify_waiters();
    }

    /// Wait for the shutdown signal.
    pub async fn shutdown_signal(&self) {
        self.inner.shutdown.notified().await;
    }
}

/// The market-data client the flat-file routes stream through.
impl AsRef<MarketDataClient> for AppState {
    fn as_ref(&self) -> &MarketDataClient {
        self.client().market_data()
    }
}

#[cfg(test)]
mod tests {
    use super::{FpssStatus, WS_CLIENT_CAPACITY, WsSessionSlot, ws_client_capacity_from};

    /// Every `FpssStatus` maps to its exact terminal token and round-trips
    /// through its stored `u8` discriminant — the four states the WS
    /// heartbeat and `/v3/terminal/fpss/status` report.
    #[test]
    fn fpss_status_tokens_and_roundtrip() {
        for (status, token) in [
            (FpssStatus::Unverified, "UNVERIFIED"),
            (FpssStatus::Connected, "CONNECTED"),
            (FpssStatus::Disconnected, "DISCONNECTED"),
            (FpssStatus::Error, "ERROR"),
        ] {
            assert_eq!(status.as_terminal_str(), token);
            assert_eq!(FpssStatus::from_u8(status.as_u8()), status);
        }
    }

    /// Unset env falls back to the compiled-in default capacity.
    #[test]
    fn ws_capacity_defaults_when_env_unset() {
        assert_eq!(ws_client_capacity_from(None), WS_CLIENT_CAPACITY);
    }

    /// A valid override is read verbatim.
    #[test]
    fn ws_capacity_reads_env_override() {
        assert_eq!(ws_client_capacity_from(Some("8192")), 8192);
        assert_eq!(ws_client_capacity_from(Some("  256  ")), 256);
    }

    /// Unparseable or zero values fall back to the default rather than
    /// producing a useless zero-capacity channel.
    #[test]
    fn ws_capacity_invalid_falls_back_to_default() {
        assert_eq!(ws_client_capacity_from(Some("0")), WS_CLIENT_CAPACITY);
        assert_eq!(
            ws_client_capacity_from(Some("not-a-number")),
            WS_CLIENT_CAPACITY
        );
        assert_eq!(ws_client_capacity_from(Some("")), WS_CLIENT_CAPACITY);
    }

    /// A second session begin fires the first session's close signal —
    /// the replacement contract the WS handler's select loop relies on.
    #[tokio::test]
    async fn second_session_fires_first_sessions_close_signal() {
        let slot = WsSessionSlot::default();
        let first = slot.begin();
        let _second = slot.begin();

        // `notify_one` stores a permit, so the displaced session
        // observes the signal even though it subscribes after the swap.
        tokio::time::timeout(std::time::Duration::from_secs(1), first.notified())
            .await
            .expect("displaced session must observe its close signal");
    }

    /// A replaced session exiting late must not evict its replacement
    /// from the active slot: the next client must still close it.
    #[tokio::test]
    async fn stale_session_end_does_not_evict_replacement() {
        let slot = WsSessionSlot::default();
        let first = slot.begin();
        let second = slot.begin();

        slot.end(&first);
        let _third = slot.begin();
        tokio::time::timeout(std::time::Duration::from_secs(1), second.notified())
            .await
            .expect("the replacement session must still be the active one");
    }

    #[tokio::test]
    async fn first_session_begin_fires_no_signal() {
        let slot = WsSessionSlot::default();
        let only = slot.begin();
        let waited =
            tokio::time::timeout(std::time::Duration::from_millis(50), only.notified()).await;
        assert!(
            waited.is_err(),
            "a lone session must not receive a close signal"
        );
    }
}
