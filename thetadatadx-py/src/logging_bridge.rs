//! Forward Rust `tracing` events to Python's stdlib `logging`.
//!
//! Vendor parity: the upstream vendor Python SDK installs a
//! `logging.NullHandler` at import time so Rust-side `tracing::info!` /
//! `warn!` calls emitted by `thetadatadx` can flow into user-configured
//! handlers. With this bridge installed, callers can write:
//!
//! ```python
//! import logging
//! logging.getLogger("thetadatadx").setLevel(logging.DEBUG)
//! # Rust-side tracing events now flow into the configured handlers.
//! ```
//!
//! # Cost when disabled
//!
//! Asking Python whether a level is enabled needs the GIL, and a blocking
//! SDK call emits enough events that asking per event reacquired the GIL
//! about a hundred and thirty times on a thread that had deliberately
//! released it. That is invisible on an idle interpreter and turns a
//! hundred-millisecond market-data call into most of a second next to one
//! CPU-bound Python thread.
//!
//! So the threshold each target's logger reports is cached for
//! `LEVEL_CACHE_TTL` and compared before the GIL. An event below it costs an
//! uncontended mutex and an integer compare: no GIL, no `format!`
//! allocation, no visitor walk. A level a caller changes takes effect within
//! that window rather than on the very next event.
//!
//! # Threading model
//!
//! `tracing` events fire from any thread. Python's stdlib `logging` is
//! GIL-safe; we acquire the GIL via `Python::try_attach(|py| ...)` to emit,
//! so concurrent Rust workers can all drive the Python loggers
//! simultaneously. The GIL is released between events, and an event the
//! cache can answer for never takes it at all.
//!
//! `try_attach` (rather than `attach`) deliberately: a background Rust
//! thread can emit a `tracing` event during interpreter finalization on
//! Python 3.13+, and the plain `attach` path would panic inside the
//! pyo3 GIL-acquisition path, bringing the whole process down mid-exit.
//! `try_attach` returns `None` when the interpreter is unavailable, so
//! we silently drop the event. Shutdown-time event loss is an
//! acceptable tradeoff vs. a crash during interpreter exit.
//!
//! # Logger-name normalization
//!
//! Rust `tracing` targets are `::`-separated module paths
//! (`thetadatadx::auth::nexus`). Python's stdlib `logging` hierarchy is
//! `.`-separated. The bridge rewrites `::` → `.` before calling
//! `logging.getLogger(...)` so `logging.getLogger("thetadatadx")
//! .setLevel(DEBUG)` propagates down the tree the way the Python
//! logging docs describe. Without the rewrite,
//! `logging.getLogger("thetadatadx::auth::nexus")` is an unrelated
//! sibling of `logging.getLogger("thetadatadx")` with no parent-level
//! propagation.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use pyo3::prelude::*;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// Stdlib `logging` numeric levels (mirrored from `logging.py`):
///
/// ```text
/// CRITICAL = 50
/// ERROR    = 40
/// WARNING  = 30
/// INFO     = 20
/// DEBUG    = 10
/// NOTSET   = 0
/// ```
fn tracing_to_logging_level(level: &Level) -> u32 {
    match *level {
        Level::ERROR => 40,
        Level::WARN => 30,
        Level::INFO => 20,
        Level::DEBUG => 10,
        Level::TRACE => 5, // Below DEBUG — matches the common "SPAM" custom level.
    }
}

/// Visitor that concatenates every `tracing` field into a single message
/// string (matching the shape Python's stdlib `logging` expects). Fields
/// are rendered as `key=value` with space separators; the bare `message`
/// field is treated as the primary record text.
#[derive(Default)]
struct EventFormatter {
    message: String,
    fields: String,
}

impl Visit for EventFormatter {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            let _ = write!(self.fields, " {}={:?}", field.name(), value);
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            let _ = write!(self.fields, " {}={:?}", field.name(), value);
        }
    }
}

impl EventFormatter {
    fn into_message(self) -> String {
        if self.fields.is_empty() {
            self.message
        } else {
            format!("{}{}", self.message, self.fields)
        }
    }
}

/// `tracing_subscriber::Layer` that forwards each event to
/// `logging.getLogger(target).log(level, message)`. Constructed once at
/// module init; owns no state other than the cached `logging.getLogger`
/// callable (resolved lazily on first use per logger target to avoid a
/// cold-start import cycle).
pub struct PythonLoggingLayer;

/// How long a target's cached Python level is trusted before the bridge
/// asks again.
///
/// A level a caller sets takes effect within this window rather than on the
/// very next event. Short enough that an interactive `setLevel(DEBUG)` looks
/// immediate, long enough that a busy target asks Python a handful of times a
/// second instead of thousands.
const LEVEL_CACHE_TTL: Duration = Duration::from_millis(250);

/// The Python level each `tracing` target was last seen to be enabled for.
///
/// The key is the `tracing` target, which is `&'static str` from the call
/// site, so the map holds no owned strings and never grows past the number of
/// modules that log.
static LEVEL_CACHE: Mutex<Option<HashMap<&'static str, CachedLevel>>> = Mutex::new(None);

/// One target's cached threshold and when it was read.
#[derive(Clone, Copy)]
struct CachedLevel {
    /// `logging.Logger.getEffectiveLevel()`: the lowest level this logger
    /// passes. An event below it is dropped by Python anyway.
    effective: i64,
    read_at: Instant,
}

/// Whether `level` on `target` is worth acquiring the GIL for.
///
/// `None` means the answer is not cached or has expired, so the caller must
/// attach and ask.
///
/// The answer is only as fresh as `LEVEL_CACHE_TTL`, and it is wrong in both
/// directions for that long: an event is skipped for up to that window after
/// a caller lowers a level, and an event that passes costs one wasted GIL
/// acquisition for up to that window after a caller raises one. The second
/// direction cannot leak a record, because `Logger.log` re-checks
/// `isEnabledFor` itself; the first is the settling time the module doc
/// states.
fn cached_verdict(target: &'static str, level: u32) -> Option<bool> {
    let guard = LEVEL_CACHE.lock().ok()?;
    let entry = guard.as_ref()?.get(target).copied()?;
    (entry.read_at.elapsed() < LEVEL_CACHE_TTL).then_some(i64::from(level) >= entry.effective)
}

/// Record the threshold `target`'s Python logger reports now.
fn remember_level(target: &'static str, effective: i64) {
    if let Ok(mut guard) = LEVEL_CACHE.lock() {
        guard.get_or_insert_with(HashMap::new).insert(
            target,
            CachedLevel {
                effective,
                read_at: Instant::now(),
            },
        );
    }
}

impl<S> Layer<S> for PythonLoggingLayer
where
    S: Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    /// The bridge forwards events only, so spans need not be recorded.
    fn enabled(&self, metadata: &Metadata<'_>, _ctx: Context<'_, S>) -> bool {
        !metadata.is_span()
    }

    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        let target = meta.target();
        // Reason: Rust `tracing` targets are `::`-separated module paths
        // (`thetadatadx::auth::nexus`, `thetadatadx::fpss::io_loop`, …).
        // Python's stdlib `logging` hierarchy is `.`-separated, so an
        // un-normalized `thetadatadx::auth::nexus` target has NO
        // parent-level relationship to `logging.getLogger("thetadatadx")`
        // — Python treats it as an unrelated top-level logger.
        // Normalize to the Python shape before dispatching so
        // `logging.getLogger("thetadatadx").setLevel(DEBUG)` propagates
        // through the stdlib `logging` hierarchy as documented.
        let level = tracing_to_logging_level(meta.level());

        // Ask the cache before the GIL. A target below its Python threshold
        // is the overwhelmingly common case.
        if cached_verdict(target, level) == Some(false) {
            return;
        }
        let python_target = target.replace("::", ".");

        // Reason: `Python::attach` panics if the interpreter is
        // mid-finalization (documented pyo3 0.28 behavior, especially
        // sharp on Python 3.13+ which tightens shutdown semantics). A
        // background Rust thread emitting a `tracing` event during
        // teardown would take the whole process down before the
        // existing `Err(_) => return` guard below could run. Switch to
        // `Python::try_attach` which returns `None` when the
        // interpreter is not available (finalizing, not initialized,
        // mid-GC traversal) and let us silently drop the event instead.
        // Shutdown-time event loss is an acceptable tradeoff vs. a
        // crash during interpreter exit.
        //
        // Filter before formatting — the visitor walk allocates, and the
        // common case (default WARN threshold with an INFO event) should
        // pay as close to zero as we can manage.
        let _ = Python::try_attach(|py| {
            let logger = match get_logger(py, &python_target) {
                Ok(l) => l,
                // A logging module that can't produce loggers means the
                // interpreter is mid-teardown from a different angle
                // (import system tearing down before finalization); the
                // `try_attach` guard above caught the common case, this
                // handles the residual.
                Err(_) => return,
            };

            // Read the threshold rather than a per-level bool, so one call
            // answers this event and caches the answer for every other level
            // on the same target.
            match logger
                .call_method0("getEffectiveLevel")
                // Signed: Python accepts any integer as a level, negatives
                // included, and every standard level passes a negative one.
                .and_then(|r| r.extract::<i64>())
            {
                Ok(effective) => {
                    remember_level(target, effective);
                    if i64::from(level) < effective {
                        return;
                    }
                }
                Err(_) => return,
            }

            let mut formatter = EventFormatter::default();
            event.record(&mut formatter);
            let message = formatter.into_message();

            // `logger.log(level, msg)` — Python's stdlib logging entry
            // point. Errors from the log call itself are silently
            // dropped (the alternative is to spam stderr and break tests
            // that mute stderr to trace the harness).
            //
            // Build the args tuple via the heterogeneous `call_method1`
            // path: pyo3 erases the element types into `Py<PyAny>` inside
            // the tuple converter so we don't have to juggle
            // `Option<Bound<PyInt>>` and `Option<Bound<PyString>>` into a
            // common type.
            let _ = logger.call_method1("log", (level, message));
        });
    }
}

/// Resolve `logging.getLogger(target)` — pyo3 will cache the import site.
/// Small string allocation per call is acceptable; the filter cost
/// dominates.
fn get_logger<'py>(py: Python<'py>, target: &str) -> PyResult<Bound<'py, PyAny>> {
    let logging = py.import("logging")?;
    logging.call_method1("getLogger", (target,))
}

/// Install the `PythonLoggingLayer` as a global tracing subscriber.
///
/// Idempotent: repeated calls (e.g. from test harnesses) are no-ops after
/// the first successful install. Uses `tracing::subscriber::set_global_default`,
/// which returns `Err` once a global subscriber is already set — we swallow
/// that error on purpose so the module init doesn't fail when the host
/// application (e.g. a Rust binary embedding CPython) already installed
/// its own subscriber.
pub fn install_logging_bridge() {
    use tracing_subscriber::layer::SubscriberExt;

    let subscriber = tracing_subscriber::Registry::default().with(PythonLoggingLayer);
    // Only sets the default if none exists. If the host Rust program has
    // already configured `tracing`, we defer to it — the Python caller
    // can still drive per-logger levels through stdlib `logging` and
    // read back the Rust events that the host happens to forward.
    let _ = tracing::subscriber::set_global_default(subscriber);
}

#[cfg(test)]
mod tests {
    //! Level-filter tests for the tracing → logging bridge. The end-to-end
    //! forward path (Rust tracing → Python logger.log) needs a live session
    //! to emit anything, so it is covered by `tests/test_logging_bridge.py`
    //! against the built wheel; here we cover the level mapping and the
    //! cache that decides whether an event is worth the GIL.

    use super::*;

    /// The cache answers only for a target it has seen, and only while the
    /// answer is fresh. Both halves matter: an answer for an unseen target
    /// would drop events nobody has asked Python about, and an answer that
    /// never expires would pin the level a caller set at import time.
    #[test]
    fn the_level_cache_answers_only_for_a_fresh_known_target() {
        // Distinct targets per assertion: the cache is process-global and
        // the test binary runs its tests in one process.
        assert_eq!(cached_verdict("probe::unseen", 40), None);

        remember_level("probe::warn_only", 30);
        assert_eq!(
            cached_verdict("probe::warn_only", 10),
            Some(false),
            "debug is below the logger's threshold"
        );
        assert_eq!(
            cached_verdict("probe::warn_only", 30),
            Some(true),
            "warning is at the threshold"
        );
        assert_eq!(
            cached_verdict("probe::warn_only", 40),
            Some(true),
            "error is above it"
        );

        remember_level("probe::expiring", 30);
        std::thread::sleep(LEVEL_CACHE_TTL + Duration::from_millis(20));
        assert_eq!(
            cached_verdict("probe::expiring", 10),
            None,
            "a stale answer sends the caller back to Python"
        );
    }

    #[test]
    fn the_bridge_enables_events_and_not_spans() {
        use tracing_subscriber::layer::SubscriberExt;

        let subscriber = tracing_subscriber::Registry::default().with(PythonLoggingLayer);
        tracing::subscriber::with_default(subscriber, || {
            assert!(tracing::event_enabled!(Level::TRACE));
            assert!(tracing::enabled!(Level::TRACE));
            assert!(!tracing::span_enabled!(Level::ERROR));
        });
    }

    #[test]
    fn error_level_maps_to_logging_40() {
        assert_eq!(tracing_to_logging_level(&Level::ERROR), 40);
    }

    #[test]
    fn warn_level_maps_to_logging_30() {
        assert_eq!(tracing_to_logging_level(&Level::WARN), 30);
    }

    #[test]
    fn info_level_maps_to_logging_20() {
        assert_eq!(tracing_to_logging_level(&Level::INFO), 20);
    }

    #[test]
    fn debug_level_maps_to_logging_10() {
        assert_eq!(tracing_to_logging_level(&Level::DEBUG), 10);
    }

    #[test]
    fn trace_level_maps_below_debug() {
        // Below stdlib DEBUG (10) so `logging.getLogger(...).setLevel(DEBUG)`
        // does NOT include TRACE events by default. Matches tracing
        // semantics — TRACE is intended for per-iteration tight loops
        // that consumers have to explicitly opt into.
        let lvl = tracing_to_logging_level(&Level::TRACE);
        assert!(
            lvl < 10,
            "TRACE should sit below logging.DEBUG (10); got {lvl}"
        );
    }

    #[test]
    fn empty_event_formatter_returns_empty_message() {
        // Baseline: a visitor that observes no fields renders an empty
        // string. Non-empty paths are exercised end-to-end when the
        // wheel is loaded; `tracing::field::Field` has no public
        // constructor in the public API so we can't easily drive the
        // visitor by hand.
        let formatter = EventFormatter::default();
        assert_eq!(formatter.into_message(), "");
    }
}
