//! Python bindings over the Rust `thetadatadx` core. Every call crosses the
//! PyO3 boundary into the same Rust code path used by the CLI and FFI.

// A `#[pymethods]` signature is the Python call signature: every keyword
// argument is its own parameter, so the generated tick constructors take one
// per column.
#![expect(clippy::too_many_arguments)]
// The endpoint table expands through nested macros deeper than the default limit.
#![recursion_limit = "256"]

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use std::sync::OnceLock;
use std::sync::{Arc, Mutex};
use thetadatadx as tick;
use thetadatadx::auth;
use thetadatadx::config;
use thetadatadx::fpss;

mod async_runtime;
#[cfg(feature = "bench")]
mod bench_streaming;
mod coerce;
mod errors;
mod fluent;
mod fpss_client;
mod logging_bridge;
mod mdds_client;
mod streaming_batches;

// These imports look unused at source level: the `market_data` module
// references these names without its own `use` declarations.
use async_runtime::spawn_awaitable;
use coerce::{PyDateArg, PyStringArg, PySymbols, PyTimeArg};
use errors::{config_err, to_py_err};

/// Shared tokio runtime for running async Rust from sync Python.
///
/// The `pyo3-async-runtimes` layer consumes the same runtime handle via
/// `pyo3_async_runtimes::tokio::init_with_runtime(...)`. No second runtime
/// is ever constructed, so the sync and async code paths share worker
/// threads, connection pools, and the request semaphore on the underlying
/// `MarketDataClient`.
///
/// The runtime is process-global and built exactly once. The first client
/// connected in the process seeds it from that client's `config.runtime`
/// via [`runtime_from_config`], so `Config.worker_threads` takes effect
/// for the first client created in the process. The runtime is built
/// lazily — never at module import — so a `worker_threads` value set on
/// the config before the first connect is honoured.
static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

/// Teach `pyo3-async-runtimes` to reuse our runtime, exactly once, the
/// first time the runtime is resolved. Guarded by `Once` so the cost is
/// paid a single time and the registration lands before any
/// `future_into_py` runs on the async path.
fn register_async_runtime(rt: &'static tokio::runtime::Runtime) {
    static REGISTERED: std::sync::Once = std::sync::Once::new();
    REGISTERED.call_once(|| {
        let _ = pyo3_async_runtimes::tokio::init_with_runtime(rt);
    });
}

/// Build (or return the already-built) process-global runtime, sizing the
/// worker pool from the first client's [`thetadatadx::RuntimeConfig`].
///
/// The first connect in the process seeds the pool from its
/// `config.runtime`; later connects share the already-built runtime, so
/// their `runtime` config is a no-op by design.
fn runtime_from_config(cfg: &thetadatadx::RuntimeConfig) -> &'static tokio::runtime::Runtime {
    let rt = RT.get_or_init(|| cfg.build_runtime().expect("failed to create tokio runtime"));
    register_async_runtime(rt);
    rt
}

/// Return the process-global runtime, building it with tokio default
/// sizing if no client has seeded it from config yet.
///
/// Connect constructors seed the pool via [`runtime_from_config`] before
/// their first `run_blocking`; this accessor resolves the already-built
/// runtime for every subsequent call.
fn runtime() -> &'static tokio::runtime::Runtime {
    let rt = RT.get_or_init(|| {
        thetadatadx::RuntimeConfig::default()
            .build_runtime()
            .expect("failed to create tokio runtime")
    });
    register_async_runtime(rt);
    rt
}

/// Run an async future to completion while periodically honoring Python's
/// signal handlers. A blocking runtime execution inside `py.detach`
/// otherwise starves `KeyboardInterrupt` because the GIL is released and
/// signals can never be delivered.
///
/// Polls `Python::check_signals()` every 20ms. On Ctrl+C, returns the
/// `PyErr` raised by Python (typically `KeyboardInterrupt`); the in-flight
/// future is dropped and its gRPC channel is cancelled.
///
/// # Errors
///
/// Returns the future's `thetadatadx::Error` mapped via [`to_py_err`], or
/// the `PyErr` raised by a pending Python signal (e.g. `KeyboardInterrupt`).
///
/// The 20 ms cadence reduces first-tick jitter on sub-100 ms endpoint
/// calls — an extra Python `check_signals()` call is ~1 µs, so driving
/// the ticker more often has negligible steady-state cost but collapses
/// the worst-case select-wait on short calls to ~20 ms. Long-running
/// endpoints see no behavioural change beyond a slightly finer-grained
/// Ctrl+C cancellation window.
pub(crate) fn run_blocking<F, T>(py: Python<'_>, fut: F) -> PyResult<T>
where
    F: std::future::Future<Output = Result<T, thetadatadx::Error>> + Send,
    T: Send,
{
    // A synchronous market-data call made from inside a Python streaming
    // delivery handler re-enters here on the same thread: a nested `block_on`
    // aborts the runtime (sync `.stream()`), and the async `.stream_async()`
    // handler — driven on a `spawn_blocking` thread — holds the request permit
    // this call would wait on. Neither can make progress, so reject it fast
    // with the same guidance the core reentrancy guard gives.
    if in_delivery_handler_thread() {
        // Same type as `to_py_err(HandlerReentrancy)` (base `ThetaDataError`), but
        // the core's "use a second client" advice is wrong for this thread-scoped guard.
        return Err(crate::errors::ThetaDataError::new_err(
            "a synchronous market-data call was made from inside a Python streaming \
             delivery handler, which would deadlock; issue the request from a \
             background thread instead (a second client on the delivery thread is \
             rejected the same way)",
        ));
    }
    py.detach(|| {
        // VOCAB-OK: tokio Runtime::block_on in PyO3 bridge, not PyO3 allow_threads GIL-hold pattern
        runtime().block_on(async move {
            tokio::pin!(fut);
            loop {
                tokio::select! {
                    out = &mut fut => return out.map_err(to_py_err),
                    _ = tokio::time::sleep(std::time::Duration::from_millis(20)) => {
                        Python::attach(|py| py.check_signals())?;
                    }
                }
            }
        })
    })
}

thread_local! {
    /// Non-zero while this thread is executing a Python streaming delivery
    /// handler. Guards against a synchronous same-thread re-entry into
    /// [`run_blocking`], which would deadlock (async stream) or abort the
    /// runtime (sync stream). Set by [`DeliveryHandlerGuard`] around every
    /// user-handler invocation in the generated stream deliverers.
    static DELIVERY_HANDLER_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// RAII marker: the current thread is running a Python delivery handler for
/// as long as this guard is alive.
pub(crate) struct DeliveryHandlerGuard;

impl DeliveryHandlerGuard {
    pub(crate) fn enter() -> Self {
        DELIVERY_HANDLER_DEPTH.with(|d| d.set(d.get() + 1));
        Self
    }
}

impl Drop for DeliveryHandlerGuard {
    fn drop(&mut self) {
        DELIVERY_HANDLER_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Whether this thread is currently inside a Python delivery handler.
fn in_delivery_handler_thread() -> bool {
    DELIVERY_HANDLER_DEPTH.with(std::cell::Cell::get) != 0
}

#[cfg(test)]
mod delivery_guard_tests {
    use super::{DeliveryHandlerGuard, in_delivery_handler_thread};

    #[test]
    fn guard_marks_thread_and_nests() {
        assert!(!in_delivery_handler_thread());
        let outer = DeliveryHandlerGuard::enter();
        assert!(in_delivery_handler_thread());
        {
            let _inner = DeliveryHandlerGuard::enter();
            assert!(in_delivery_handler_thread());
        }
        // Dropping the inner (cross-client) scope must not clear the outer.
        assert!(in_delivery_handler_thread());
        drop(outer);
        assert!(!in_delivery_handler_thread());
    }
}

// ── Credentials ──
// Lifecycle: intentionally hand-written (language-specific constructor semantics).
//
// `skip_from_py_object` matches every generated pyclass: these are constructed
// on the Python side and passed to Rust by reference (`&Credentials` in
// `Client::new`), never extracted by value, so the auto-derived
// `FromPyObject` impl is dead weight (and deprecated for `Clone` pyclasses in
// pyo3 0.28+).

#[pyclass(module = "thetadatadx", frozen, skip_from_py_object)]
#[derive(Clone)]
struct Credentials {
    pub(crate) inner: auth::Credentials,
}

#[pymethods]
impl Credentials {
    /// Create credentials from email and password.
    #[new]
    fn new(email: String, password: String) -> Self {
        Self {
            inner: auth::Credentials::new(email, password),
        }
    }

    /// Load credentials from a file (line 1 = email, line 2 = password).
    #[staticmethod]
    fn from_file(path: &str) -> PyResult<Self> {
        let inner = auth::Credentials::from_file(path).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    /// Authenticate with an API key instead of an email + password.
    ///
    /// The key is trimmed and held as secret material; the repr never
    /// exposes it.
    #[staticmethod]
    fn from_api_key(api_key: String) -> Self {
        Self {
            inner: auth::Credentials::api_key(api_key),
        }
    }

    /// Authenticate with an API key paired with an account email.
    ///
    /// The email is lowercased and trimmed; an empty email is dropped.
    /// The key is trimmed and held as secret material.
    #[staticmethod]
    fn from_api_key_with_email(email: String, api_key: String) -> Self {
        Self {
            inner: auth::Credentials::api_key_with_email(email, api_key),
        }
    }

    /// Source credentials strictly from the ``THETADATA_API_KEY``
    /// environment variable.
    ///
    /// Strict: an unset or whitespace-only value raises
    /// ``InvalidParameterError`` (a ``ThetaDataError`` / ``ValueError``
    /// subclass) rather than falling back, and there is no ``creds.txt`` file
    /// fallback. Use :meth:`from_env_or_file` when a file fallback is
    /// wanted instead.
    #[staticmethod]
    fn from_env() -> PyResult<Self> {
        let inner = auth::Credentials::from_env().map_err(to_py_err)?;
        Ok(Self { inner })
    }

    /// Source credentials from the environment, falling back to a
    /// credentials file.
    ///
    /// When ``THETADATA_API_KEY`` is set and non-empty an API key is
    /// used; otherwise the two-line ``creds.txt`` file at ``path`` is
    /// read.
    #[staticmethod]
    fn from_env_or_file(path: &str) -> PyResult<Self> {
        let inner = auth::Credentials::from_env_or_file(path).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    /// Source credentials from a ``.env``-format file.
    ///
    /// The file uses the common ``.env`` grammar (one ``KEY=VALUE`` per
    /// line, optional ``export`` prefix, ``#`` comments, optional quotes).
    /// ``THETADATA_API_KEY`` selects an API key; otherwise
    /// ``THETADATA_EMAIL`` + ``THETADATA_PASSWORD`` build email +
    /// password credentials.
    #[staticmethod]
    fn from_dotenv(path: &str) -> PyResult<Self> {
        let inner = auth::Credentials::from_dotenv(path).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    fn __repr__(&self) -> String {
        // Match the redacted Rust `Debug` impl on `auth::Credentials`
        // (`thetadatadx-rs/src/auth/creds.rs`). Never interpolate
        // `self.inner.email` here: a repr that prints the email leaks it
        // into Jupyter `repr()`, tracebacks, and any structured logger
        // that captures pyclass reprs.
        "Credentials(email=<redacted>)".to_string()
    }
}

// ── Config ──
// Lifecycle: intentionally hand-written (language-specific constructor semantics).
//
// `frozen` + `skip_from_py_object` matches every generated pyclass: the
// outer handle is immutable from Rust's perspective (no `&mut self` across
// the GIL), while the inner `DirectConfig` is guarded by a `Mutex` so
// Python-side setters (`config.reconnect_policy = "auto"`) still mutate the
// underlying nested `DirectConfig` in
// place. Python-side semantics are unchanged.

#[pyclass(module = "thetadatadx", frozen, skip_from_py_object)]
struct Config {
    inner: Mutex<config::DirectConfig>,
}

impl Config {
    fn from_direct(inner: config::DirectConfig) -> Self {
        Self {
            inner: Mutex::new(inner),
        }
    }
}

#[pymethods]
impl Config {
    /// Production configuration (ThetaData NJ datacenter).
    #[staticmethod]
    fn production() -> PyResult<Self> {
        Ok(Self::from_direct(
            config::DirectConfig::try_production().map_err(to_py_err)?,
        ))
    }

    /// Dev streaming configuration (port 20200, infinite historical replay).
    #[staticmethod]
    fn dev() -> PyResult<Self> {
        Ok(Self::from_direct(
            config::DirectConfig::try_production()
                .map_err(to_py_err)?
                .with_streaming_environment(config::StreamingEnvironment::Dev),
        ))
    }

    /// Market-data-staging configuration (market-data staging cluster + auth marker;
    /// streaming stays on production). Testing, unstable.
    #[staticmethod]
    fn stage() -> PyResult<Self> {
        Ok(Self::from_direct(
            config::DirectConfig::try_production()
                .map_err(to_py_err)?
                .with_market_data_environment(config::MarketDataEnvironment::Stage),
        ))
    }

    /// Source the target environment from a ``.env``-format file.
    ///
    /// Starts from the production configuration and applies the cluster
    /// keys carried by the file: ``THETADATA_MARKET_DATA_TYPE`` (``PROD`` /
    /// ``STAGE``, case-insensitive) selects the environment, and the
    /// optional ``THETADATA_MARKET_DATA_HOST`` / ``THETADATA_STREAMING_HOST``
    /// keys override the hosts (an explicit host wins over the environment
    /// default).
    ///
    /// This reads the same file format and keys as
    /// :meth:`Credentials.from_dotenv`, so a single ``.env`` file can carry
    /// both ``THETADATA_API_KEY`` and ``THETADATA_MARKET_DATA_TYPE``.
    #[staticmethod]
    fn from_dotenv(path: &str) -> PyResult<Self> {
        let inner = config::DirectConfig::from_dotenv(path).map_err(to_py_err)?;
        Ok(Self::from_direct(inner))
    }

    /// Set the streaming reconnect policy.
    ///
    /// - "auto" (default): auto-reconnect with split per-class attempt
    ///   budgets ([`config::ReconnectAttemptLimits`] defaults — 30
    ///   attempts for generic transients, 100 for rate-limited).
    /// - "manual": no auto-reconnect, user calls reconnect explicitly.
    ///
    /// Per-class attempt budgets and the stable-window timer are
    /// configured via the dedicated `reconnect_max_attempts`,
    /// `reconnect_max_rate_limited_attempts`, and
    /// `reconnect_stable_window_secs` setters.
    #[setter]
    fn set_reconnect_policy(&self, policy: &str) -> PyResult<()> {
        let parsed = match policy.to_lowercase().as_str() {
            "manual" => config::ReconnectPolicy::Manual,
            "auto" => config::ReconnectPolicy::Auto(config::ReconnectAttemptLimits::default()),
            other => {
                return Err(errors::invalid_parameter_err(format!(
                    "unknown reconnect_policy: {other:?} (expected \"auto\" or \"manual\")"
                )));
            }
        };
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.reconnect.policy = parsed;
        Ok(())
    }

    /// Get the current reconnect policy as a string.
    #[getter]
    fn get_reconnect_policy(&self) -> &'static str {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.reconnect.policy.as_str()
    }

    /// Install a custom reconnect policy driven by a Python callable.
    ///
    /// ``callback(reason: int, attempt: int)`` is invoked on an SDK
    /// streaming thread after each retriable involuntary
    /// disconnect; return the reconnect delay in milliseconds, or
    /// ``None`` to stop reconnecting (the stream then emits the
    /// terminal ``ReconnectsExhausted`` event). Permanent disconnect
    /// reasons (bad credentials, account conflicts) never reach the
    /// callable. Pass ``None`` to restore the default ``Auto`` policy.
    /// ``thetadatadx.util.reconnect_reason_name(reason)`` names the code.
    ///
    /// The callable runs off the main thread: it must be thread-safe
    /// and should return quickly — the I/O thread performs the actual
    /// delay sleep after the callable returns, without holding the
    /// interpreter lock.
    #[setter]
    fn set_reconnect_callback(&self, callback: Option<Py<PyAny>>) -> PyResult<()> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(callback) = callback else {
            guard.reconnect.policy =
                config::ReconnectPolicy::Auto(config::ReconnectAttemptLimits::default());
            return Ok(());
        };
        // Reject a non-callable up front: otherwise the stored policy fails at
        // reconnect time on a streaming thread, where the error is unraisable.
        if !Python::attach(|py| callback.bind(py).is_callable()) {
            return Err(errors::invalid_parameter_err(
                "reconnect_callback must be callable",
            ));
        }
        guard.reconnect.policy =
            config::ReconnectPolicy::Custom(std::sync::Arc::new(move |reason, attempt| {
                Python::attach(|py| {
                    let result = callback.call1(py, (reason as i32, attempt));
                    match result {
                        Ok(value) => {
                            if value.is_none(py) {
                                return None;
                            }
                            match value.extract::<u64>(py) {
                                Ok(ms) => Some(std::time::Duration::from_millis(ms)),
                                Err(e) => {
                                    e.write_unraisable(py, None);
                                    None
                                }
                            }
                        }
                        Err(e) => {
                            // A raising callback cannot decide a delay;
                            // surface via the unraisable hook and stop
                            // reconnecting rather than looping silently.
                            e.write_unraisable(py, None);
                            None
                        }
                    }
                })
            }));
        Ok(())
    }

    // ── Streaming transport knobs ─────────────────────────────────────
    //
    // Scalar tuning on ``DirectConfig.streaming`` mirroring the FFI /
    // C++ / TypeScript surface. Out-of-range values are rejected by the
    // core validator at connect time.

    /// Set the streaming event ring buffer size (slots). Must be a power
    /// of two from ``64`` to ``2**24`` (rejected at connect otherwise).
    /// Default ``524_288``.
    #[setter]
    fn set_streaming_ring_size(&self, n: usize) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.streaming.ring_size = n;
    }

    /// Set the async worker-thread count for embedded bindings that own
    /// their runtime (Python / FFI / napi). ``None`` (the default)
    /// defers to the default sizing (one worker per logical CPU);
    /// ``Some(n)`` pins the worker pool to ``n``. ``Some(0)`` is
    /// preserved across the binding boundary and clamps to ``1`` so the
    /// runtime always has at least one worker.
    ///
    /// The async worker pool is process-global: it is built once, from the
    /// config of the first client connected in the process. This setting
    /// is therefore honoured when the first client in the process is
    /// created; clients connected later share the already-built pool, so
    /// setting it on a subsequent ``Config`` has no effect.
    #[setter]
    fn set_worker_threads(&self, n: Option<usize>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.runtime.tokio_worker_threads = n;
    }

    /// Current ``worker_threads`` setting (``None`` = auto).
    #[getter]
    fn get_worker_threads(&self) -> Option<usize> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.runtime.tokio_worker_threads
    }

    /// Target market-data environment carried by this configuration:
    /// ``"PROD"`` for the production cluster or ``"STAGE"`` for staging.
    /// The market-data and streaming channels are selected independently;
    /// :meth:`Config.production` / :meth:`Config.stage` (and the
    /// ``THETADATA_MARKET_DATA_TYPE`` key on :meth:`Config.from_dotenv`) set the
    /// market-data channel, and this is the readback of that selection.
    /// Mirrors the ``market_data_type`` string the inline ``Client`` constructor
    /// accepts.
    #[getter]
    fn get_market_data_environment(&self) -> &'static str {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.market_data_environment().as_str()
    }

    /// Target streaming environment carried by this configuration:
    /// ``"PROD"`` for the production cluster, ``"STAGE"`` for the staging
    /// cluster, or ``"DEV"`` for the dev
    /// cluster. The streaming and market-data channels are selected
    /// independently; :meth:`Config.production` / :meth:`Config.dev` (and
    /// the ``THETADATA_STREAMING_TYPE`` key on :meth:`Config.from_dotenv`) set
    /// the streaming channel, and this is the readback of that selection.
    /// Mirrors the ``streaming_type`` string the inline ``Client`` constructor
    /// accepts.
    #[getter]
    fn get_streaming_environment(&self) -> &'static str {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.streaming_environment().as_str()
    }

    /// Set the CPU core to pin the streaming consumer thread to, or
    /// ``None`` to leave it under the OS scheduler (default).
    ///
    /// Pinning the tick-consumer thread to an isolated core gives
    /// deterministic, low-jitter delivery. An out-of-range or offline
    /// core is a best-effort no-op rather than an error.
    #[setter]
    fn set_consumer_cpu(&self, core: Option<usize>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.streaming.consumer_cpu = core;
    }

    /// Current streaming consumer-thread CPU pin, or ``None`` if
    /// unpinned.
    #[getter]
    fn get_consumer_cpu(&self) -> Option<usize> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.streaming.consumer_cpu
    }

    fn __repr__(&self) -> String {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        format!(
            "Config(market_data={}:{}, streaming_hosts={})",
            guard.market_data_host(),
            guard.market_data.port,
            guard.streaming_hosts().len()
        )
    }
}

// The properties that read or write one configuration value, expanded from
// the core config table in a second `#[pymethods] impl Config` block
// (`multiple-pymethods`). The accessors above have their own logic.
mod config_accessors;

// ── Tick row classes, expanded from the core tick table ──
//
// The primary return path of every market-data endpoint, with the
// `StringList` wrapper and the zero-copy handoff to pyarrow.

mod ticks;
pub(crate) use ticks::*;

#[pyfunction]
fn condition_name(code: i32) -> &'static str {
    thetadatadx::utils::conditions::condition_name(code)
}

#[pyfunction]
fn condition_description(code: i32) -> &'static str {
    thetadatadx::utils::conditions::condition_description(code)
}

#[pyfunction]
fn is_cancel(code: i32) -> bool {
    thetadatadx::utils::conditions::is_cancel(code)
}

#[pyfunction]
fn updates_volume(code: i32) -> bool {
    thetadatadx::utils::conditions::updates_volume(code)
}

#[pyfunction]
fn quote_condition_name(code: i32) -> &'static str {
    thetadatadx::utils::conditions::quote_condition_name(code)
}

#[pyfunction]
fn quote_condition_description(code: i32) -> &'static str {
    thetadatadx::utils::conditions::quote_condition_description(code)
}

#[pyfunction]
fn is_firm(code: i32) -> bool {
    thetadatadx::utils::conditions::is_firm(code)
}

#[pyfunction]
fn is_halted(code: i32) -> bool {
    thetadatadx::utils::conditions::is_halted(code)
}

#[pyfunction]
fn exchange_name(code: i32) -> &'static str {
    thetadatadx::utils::exchange::exchange_name(code)
}

#[pyfunction]
fn exchange_symbol(code: i32) -> &'static str {
    thetadatadx::utils::exchange::exchange_symbol(code)
}

/// Vendor vocabulary text for a calendar-day `status` code (`0` ->
/// `"open"`, `1` -> `"early_close"`, `2` -> `"full_close"`, `3` ->
/// `"weekend"`). Returns the literal `"UNKNOWN"` for codes outside the
/// table. Mirrors the C++ `thetadatadx::calendar_status_name` and the C ABI
/// `thetadatadx_calendar_status_name`.
#[pyfunction]
fn calendar_status_name(code: i32) -> &'static str {
    thetadatadx::CalendarStatus::from_code(code)
        .map_or("UNKNOWN", thetadatadx::CalendarStatus::as_str)
}

/// Name of the disconnect `reason` a reconnect callback receives (`12` ->
/// `"TooManyRequests"`), the name a disconnect event's `reason_name` gives
/// the same code. Returns `"Unspecified"` for codes outside the table.
/// Mirrors the C++ `thetadatadx::reconnect_reason_name` and the C ABI
/// `thetadatadx_reconnect_reason_name`.
#[pyfunction]
fn reconnect_reason_name(code: i32) -> &'static str {
    thetadatadx::RemoveReason::name_for_code(code)
}

/// Combine an Eastern-Time `YYYYMMDD` date and milliseconds-of-day into
/// Unix epoch milliseconds (UTC, DST-aware). Usable with any
/// `(date, *_ms_of_day)` pair on the tick structs. Returns `None` when
/// `date` is absent (`0`) or either input is out of domain, the same
/// `std::nullopt` contract the C++ `thetadatadx::timestamp_ms` returns (the C
/// ABI `thetadatadx_timestamp_ms` encodes that absence as the `-1` sentinel).
#[pyfunction]
fn timestamp_ms(date: i32, ms_of_day: i32) -> Option<i64> {
    thetadatadx::time::date_ms_to_epoch_ms(date, ms_of_day)
}

/// Convert a signed wire-encoded trade-sequence value to its unsigned
/// monotonic form. `signed_value` must lie in the i32 wire range
/// (`-2_147_483_648 ..= 2_147_483_647`): the upstream terminal encodes
/// trade sequences as i32, so a value outside that domain is not a wire
/// sequence and is rejected with `ValueError` rather than silently
/// reinterpreted into a look-correct-but-wrong id. A value that does not
/// fit the `i64` parameter type still surfaces as the built-in
/// `OverflowError` from argument coercion, unchanged.
#[pyfunction]
fn sequence_signed_to_unsigned(signed_value: i64) -> PyResult<u64> {
    if !(thetadatadx::utils::sequences::SEQUENCE_MIN..=thetadatadx::utils::sequences::SEQUENCE_MAX)
        .contains(&signed_value)
    {
        return Err(PyValueError::new_err(format!(
            "sequence_signed_to_unsigned: {signed_value} is outside the i32 wire range \
             (-2_147_483_648 ..= 2_147_483_647)"
        )));
    }
    Ok(thetadatadx::utils::sequences::signed_to_unsigned(
        signed_value,
    ))
}

/// Convert an unsigned monotonic trade-sequence value back to its signed
/// wire encoding. `unsigned_value` must lie in the unsigned wire range
/// (`0 ..= 2^32 - 1`): the monotonic sequence id is never wider than one
/// i32 cycle, so a value above that domain is rejected with `ValueError`
/// rather than silently reinterpreted. A negative argument still
/// surfaces as the built-in `OverflowError` from `u64` coercion,
/// unchanged.
#[pyfunction]
fn sequence_unsigned_to_signed(unsigned_value: u64) -> PyResult<i64> {
    if unsigned_value > u64::from(u32::MAX) {
        return Err(PyValueError::new_err(format!(
            "sequence_unsigned_to_signed: {unsigned_value} is above the unsigned wire range \
             (0 ..= 2^32 - 1)"
        )));
    }
    Ok(thetadatadx::utils::sequences::unsigned_to_signed(
        unsigned_value,
    ))
}

/// Register the `thetadatadx.util` submodule on the parent module.
///
/// All functions are added to a child PyModule named `util`, then that
/// child is registered both as a submodule of the parent and (so
/// `import thetadatadx.util` works) inserted into `sys.modules` under
/// the dotted name. This is the standard pyo3 idiom for native Python
/// submodules.
pub(crate) fn register_util_submodule(parent: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = parent.py();
    let util = PyModule::new(py, "util")?;
    util.add_function(wrap_pyfunction!(condition_name, &util)?)?;
    util.add_function(wrap_pyfunction!(condition_description, &util)?)?;
    util.add_function(wrap_pyfunction!(is_cancel, &util)?)?;
    util.add_function(wrap_pyfunction!(updates_volume, &util)?)?;
    util.add_function(wrap_pyfunction!(quote_condition_name, &util)?)?;
    util.add_function(wrap_pyfunction!(quote_condition_description, &util)?)?;
    util.add_function(wrap_pyfunction!(is_firm, &util)?)?;
    util.add_function(wrap_pyfunction!(is_halted, &util)?)?;
    util.add_function(wrap_pyfunction!(exchange_name, &util)?)?;
    util.add_function(wrap_pyfunction!(exchange_symbol, &util)?)?;
    util.add_function(wrap_pyfunction!(calendar_status_name, &util)?)?;
    util.add_function(wrap_pyfunction!(reconnect_reason_name, &util)?)?;
    util.add_function(wrap_pyfunction!(timestamp_ms, &util)?)?;
    util.add_function(wrap_pyfunction!(sequence_signed_to_unsigned, &util)?)?;
    util.add_function(wrap_pyfunction!(sequence_unsigned_to_signed, &util)?)?;

    // Insert under the dotted name so `import thetadatadx.util` works
    // identically to a pure-Python submodule.
    let sys_modules = py.import("sys")?.getattr("modules")?;
    sys_modules.set_item("thetadatadx.util", &util)?;

    parent.add_submodule(&util)?;
    Ok(())
}

// ── Streaming client ──

// ── Unified Client client ──

/// Unified ThetaData client — single connection for both market-data and streaming.
///
/// This is the recommended entry point. Connects the market-data channel (gRPC over
/// HTTP/2 + TLS) with a single authentication. Real-time streaming
/// starts lazily via ``start_streaming(callback)``.
///
/// Usage::
///
///     client = Client(creds, config)
///     eod = client.market_data.stock_history_eod("AAPL", "20240101", "20240301")
///
///     def on_event(event):
///         print(event.kind, event)
///
///     client.stream.start_streaming(callback=on_event)
///     client.stream.subscribe(Contract.stock("AAPL").quote())
///     # ... events arrive on the dispatcher's drain thread ...
///     client.stream.stop_streaming()
// `frozen` — every `#[pymethods]` entry on this pyclass takes
// `&self` (never `&mut self`). The inner `client: Arc<...>` carries its
// own mutex / atomic state for transient surfaces; the pyclass shell
// is immutable from Rust's perspective, which lets PyO3 elide the
// `RefCell` borrow-check overhead on every attribute / method
// dispatch under the free-threaded interpreter. A future `&mut self`
// regression surfaces as a `cargo check` failure rather than slipping
// silently through.
/// Resolve the inline authentication kwargs into a single
/// [`auth::Credentials`], enforcing that exactly one source was given.
///
/// The API key is first-class and mutually exclusive with the email +
/// password pair and with a pre-built `credentials` handle. Conflicts and
/// the empty case raise `ConfigError` before any network round-trip, so a
/// bad call fails fast and locally.
fn resolve_credentials(
    credentials: Option<&Credentials>,
    api_key: Option<String>,
    email: Option<String>,
    password: Option<String>,
) -> PyResult<auth::Credentials> {
    // Count the distinct auth methods supplied. `email` + `password`
    // together count as the single "email/password" method.
    let has_api_key = api_key.is_some();
    let has_email_pw = email.is_some() || password.is_some();
    let has_credentials = credentials.is_some();
    let set_count = u8::from(has_api_key) + u8::from(has_email_pw) + u8::from(has_credentials);

    if set_count == 0 {
        return Err(config_err(
            "no authentication argument given — pass api_key=..., the email=... and \
             password=... pair, or credentials=...",
        ));
    }
    if set_count > 1 {
        return Err(config_err(
            "conflicting authentication arguments — pass exactly one of api_key, the \
             email/password pair, or credentials",
        ));
    }

    if let Some(key) = api_key {
        return Ok(auth::Credentials::api_key(key));
    }
    if has_email_pw {
        match (email, password) {
            (Some(email), Some(password)) => return Ok(auth::Credentials::new(email, password)),
            _ => {
                return Err(config_err(
                    "email/password authentication needs both email= and password=",
                ));
            }
        }
    }
    // Exactly one source remained: the pre-built credentials handle.
    Ok(credentials
        .expect("set_count == 1 with no api_key / email-password leaves credentials")
        .inner
        .clone())
}

/// Resolve the environment selection into a [`config::DirectConfig`].
///
/// A full `config` handle wins (its environments and hosts are taken
/// verbatim). Otherwise the market-data and streaming
/// channels are selected independently on top of the production defaults:
/// `market_data_type` (`"PROD"` / `"STAGE"`, case-insensitive) selects the
/// market-data channel and `streaming_type` (`"PROD"` / `"STAGE"` / `"DEV"`,
/// case-insensitive) the streaming channel. Either absent keeps that
/// channel on production. An unrecognized value raises ``ValueError``
/// naming the valid set, never a silent fallback.
fn resolve_direct_config(
    config: Option<&Config>,
    market_data_type: Option<&str>,
    streaming_type: Option<&str>,
) -> PyResult<config::DirectConfig> {
    if let Some(cfg) = config {
        // Snapshot under the mutex — connect() takes ownership and the
        // outer handle may still be mutated Python-side afterward.
        let guard = cfg.inner.lock().unwrap_or_else(|e| e.into_inner());
        return Ok(guard.clone());
    }
    apply_env_overrides(
        config::DirectConfig::try_production().map_err(to_py_err)?,
        market_data_type,
        streaming_type,
    )
}

/// Apply the optional `market_data_type` / `streaming_type` channel selectors
/// on top of a base config, leaving each channel the base already carries when
/// its selector is absent. An unrecognized value raises `ValueError`.
fn apply_env_overrides(
    mut direct: config::DirectConfig,
    market_data_type: Option<&str>,
    streaming_type: Option<&str>,
) -> PyResult<config::DirectConfig> {
    if let Some(raw) = market_data_type {
        let environment = config::MarketDataEnvironment::parse(raw).ok_or_else(|| {
            config_err(format!(
                "market_data_type must be \"PROD\" or \"STAGE\" (case-insensitive); got {raw:?}"
            ))
        })?;
        direct = direct.with_market_data_environment(environment);
    }
    if let Some(raw) = streaming_type {
        let environment = config::StreamingEnvironment::parse(raw).ok_or_else(|| {
            config_err(format!(
                "streaming_type must be \"PROD\", \"STAGE\" or \"DEV\" (case-insensitive); got {raw:?}"
            ))
        })?;
        direct = direct.with_streaming_environment(environment);
    }
    Ok(direct)
}

#[pyclass(frozen)]
struct Client {
    /// The underlying Rust unified client (Deref to MarketDataClient for market-data access).
    ///
    /// Held as `Option` behind a `Mutex` so `close()` can DETERMINISTICALLY
    /// RELEASE the handle: closing takes the `Arc<Client>` out of the slot and
    /// drops it, so the market-data gRPC channel pool is freed once the last
    /// co-owning surface (a `MarketDataView` / `StreamView` / builder /
    /// flat-files namespace vended before close) is also gone — matching the
    /// C++ wrapper, where `close()` resets the handle. A closed slot (`None`)
    /// makes every access via [`Client::client_arc`] raise "client is closed",
    /// so the client is UNUSABLE after close and a second close is a no-op.
    ///
    /// The inner `thetadatadx::Client` is not `Clone` — its streaming mutex and
    /// subscription-tier state forbid it — so surfaces co-own a cheap
    /// `Arc<Client>` clone (surviving past a parent close, exactly as the C++
    /// `MarketData` / `Stream` views co-own the `shared_ptr`).
    ///
    /// Deadlock-safe drop: the core streaming service's drop runs the DETACHED streaming
    /// quiesce (never a GIL-reacquiring join), so dropping the taken `Arc` on
    /// the calling thread — even with the GIL held — cannot deadlock.
    /// `close()` still stops streaming and drains synchronously (GIL released)
    /// before the drop. The `with client.streaming(cb)` context manager
    /// pairs `start_streaming(cb)` with
    /// `stop_streaming() + await_drain(20000)` on exit to enforce this
    /// ordering automatically.
    client: std::sync::Mutex<Option<std::sync::Arc<thetadatadx::Client>>>,
    /// User-registered Python callable that receives every streaming
    /// event after `start_streaming(callback)` succeeds. The dispatcher's
    /// drain thread acquires the GIL via `Python::attach` to invoke
    /// `callback(event)`; the streaming reader thread itself never
    /// touches Python. `None` before any `start_streaming` and after
    /// every `stop_streaming` / `shutdown`. `reconnect()` re-uses the
    /// stored handle so callers do not have to re-pass the callable.
    ///
    /// `Arc<Mutex<...>>` so the same callback slot can be shared with the
    /// [`StreamView`] returned by `client.stream`: both the `Client` shell
    /// and every `StreamView` handle observe and mutate one registration,
    /// keeping `start_streaming` / `stop_streaming` / `reconnect`
    /// idempotent regardless of which surface the caller reaches through.
    ///
    /// The callable is held behind an inner `Arc` so a freshly reserved slot
    /// carries a unique identity (`Arc::ptr_eq`): `start_streaming` releases the
    /// lock before its blocking connect, so a concurrent stop + restart can
    /// replace the reservation mid-connect; the failed start must clear ONLY its
    /// own slot, never the newer one.
    callback: Arc<Mutex<Option<Arc<Py<PyAny>>>>>,
}

impl Client {
    /// Connect a resolved credential + config, blocking on the
    /// process-global runtime via [`run_blocking`] so a hung handshake
    /// stays cancellable via Ctrl+C. Shared by every Python constructor
    /// (`__new__`, `from_file`, `from_env`, `from_dotenv`).
    fn connect_blocking(
        py: Python<'_>,
        creds: auth::Credentials,
        direct_config: config::DirectConfig,
    ) -> PyResult<Self> {
        // Seed the process-global runtime from this client's runtime
        // config before the first `run_blocking` resolves it, so
        // `worker_threads` takes effect on the first connect.
        runtime_from_config(&direct_config.runtime);
        let client = run_blocking(py, async move {
            thetadatadx::Client::connect(&creds, direct_config).await
        })?;
        Ok(Self {
            client: std::sync::Mutex::new(Some(std::sync::Arc::new(client))),
            callback: Arc::new(Mutex::new(None)),
        })
    }

    /// The live core client handle, or a "client is closed" error.
    ///
    /// Every surface the client vends (`market_data` / `stream`)
    /// resolves the handle through here, so once `close()` has taken it the
    /// client is uniformly unusable. Returns a cheap `Arc` clone the caller
    /// co-owns.
    pub(crate) fn client_arc(&self) -> PyResult<Arc<thetadatadx::Client>> {
        self.client
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| {
                PyRuntimeError::new_err(
                    "client is closed; construct a new client to make further calls",
                )
            })
    }
}

/// User-facing market-data sub-namespace returned by
/// `client.market_data`.
///
/// Holds a cheap `Arc` clone of the inner unified client; constructing it
/// performs no auth round-trip and mutates no streaming state. Every
/// market-data endpoint method (sync, `*_async`, and `*_builder`) is
/// expanded onto this view from the endpoint table, so the surface
/// stays a single generated source of truth.
#[pyclass(frozen)]
struct MarketDataView {
    client: std::sync::Arc<thetadatadx::Client>,
}

/// User-facing real-time-streaming sub-namespace returned by
/// `client.stream`.
///
/// Shares the parent client's streaming service and the parent's
/// `Arc<Mutex<Option<Arc<Py<PyAny>>>>>` callback slot, so `start_streaming`,
/// `stop_streaming`, `reconnect`, and the subscription methods observe the
/// same registration the unified client does. Constructing it is a pair of
/// `Arc::clone`s — no auth round-trip, no streaming state mutation.
#[pyclass(frozen)]
struct StreamView {
    stream: Arc<thetadatadx::StreamService>,
    callback: Arc<Mutex<Option<Arc<Py<PyAny>>>>>,
}

/// Clears a freshly reserved `start_streaming` callback slot on any non-success
/// exit -- the `?` error return AND a panic between reserving the slot and
/// completing the connect.
///
/// `start_streaming` must drop the callback lock before its blocking `py.detach`
/// connect (holding it across the GIL-releasing connect deadlocks against a
/// `close()` that parks on the same mutex with the GIL held). Dropping the guard
/// opens a window where a concurrent stop + restart replaces the reservation, so
/// clearing unconditionally would wipe the newer callback and strand a live
/// session with no registration. `Arc::ptr_eq` gives each start a unique
/// identity, so this clears ONLY when the slot still holds this reservation.
/// Disarmed by [`Self::disarm`] once the connect succeeds.
struct CallbackReservation<'a> {
    slot: &'a Mutex<Option<Arc<Py<PyAny>>>>,
    reserved: &'a Arc<Py<PyAny>>,
    armed: bool,
}

impl<'a> CallbackReservation<'a> {
    fn armed(slot: &'a Mutex<Option<Arc<Py<PyAny>>>>, reserved: &'a Arc<Py<PyAny>>) -> Self {
        Self {
            slot,
            reserved,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for CallbackReservation<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if slot
            .as_ref()
            .is_some_and(|cb| Arc::ptr_eq(cb, self.reserved))
        {
            *slot = None;
        }
    }
}

#[pymethods]
impl Client {
    // Lifecycle: intentionally hand-written (language-specific constructor semantics).

    /// Connect to ThetaData (market-data only -- streaming is NOT started).
    ///
    /// Authenticates once, opens gRPC channel. Call
    /// ``start_streaming(callback)`` to begin real-time streaming —
    /// the dispatcher invokes ``callback(event)`` under the GIL for
    /// every typed event.
    ///
    /// Routed through [`run_blocking`] so a hung TLS handshake or slow
    /// auth round-trip stays cancellable via Ctrl+C — a plain
    /// runtime-driven `connect()` would swallow `SIGINT` until
    /// the network returned (signals can't fire while the GIL is
    /// released inside the runtime executor).
    ///
    /// The API key is a first-class, directly-passed argument:
    /// ``Client(api_key="td1_...")`` and ``Client(api_key="td1_...",
    /// market_data_type="STAGE")`` select the credential and the environment
    /// inline. Email + password is the parallel method:
    /// ``Client(email="user@example.com", password="secret")``. The
    /// lower-level typed path stays a clean superset:
    /// ``Client(credentials=creds, config=cfg)`` (and the original
    /// positional ``Client(creds, config)``) still work.
    ///
    /// Exactly one authentication argument must be given — ``api_key``,
    /// the ``email`` + ``password`` pair, or ``credentials``. Passing
    /// none, or two different ones, raises ``ConfigError`` before any
    /// network round-trip. ``market_data_type`` (``"PROD"`` / ``"STAGE"``,
    /// case-insensitive) selects the market-data environment and
    /// ``streaming_type`` (``"PROD"`` / ``"STAGE"`` / ``"DEV"``, case-insensitive) the
    /// streaming environment, independently; ``config`` supplies a full
    /// :class:`Config` whose environments and hosts win.
    #[new]
    #[pyo3(signature = (
        credentials=None,
        config=None,
        *,
        api_key=None,
        email=None,
        password=None,
        market_data_type=None,
        streaming_type=None,
    ))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: Python<'_>,
        credentials: Option<&Credentials>,
        config: Option<&Config>,
        api_key: Option<String>,
        email: Option<String>,
        password: Option<String>,
        market_data_type: Option<&str>,
        streaming_type: Option<&str>,
    ) -> PyResult<Self> {
        let creds = resolve_credentials(credentials, api_key, email, password)?;
        let direct_config = resolve_direct_config(config, market_data_type, streaming_type)?;
        Self::connect_blocking(py, creds, direct_config)
    }

    /// Connect with the API key sourced strictly from the environment
    /// (``THETADATA_API_KEY``).
    ///
    /// Strict, with no file fallback: an unset or whitespace-only
    /// ``THETADATA_API_KEY`` raises ``InvalidParameterError`` before any
    /// network round-trip, mirroring the Rust ``ClientBuilder::api_key_from_env``
    /// and the C++ ``ClientBuilder::api_key_from_env`` so the same-named
    /// capability behaves identically across bindings. For the
    /// env-or-file convenience read a ``.env`` file with
    /// :meth:`from_dotenv` instead.
    ///
    /// ``market_data_type`` selects the market-data environment (``"PROD"`` /
    /// ``"STAGE"``) and ``streaming_type`` the streaming environment (``"PROD"``
    /// / ``"DEV"``), independently; ``config`` supplies a full
    /// :class:`Config` whose environments and hosts win. The key is read
    /// once, immediately before the network round-trip.
    #[staticmethod]
    #[pyo3(signature = (config=None, *, market_data_type=None, streaming_type=None))]
    fn from_env(
        py: Python<'_>,
        config: Option<&Config>,
        market_data_type: Option<&str>,
        streaming_type: Option<&str>,
    ) -> PyResult<Self> {
        let creds = auth::Credentials::from_env().map_err(to_py_err)?;
        let direct_config = resolve_direct_config(config, market_data_type, streaming_type)?;
        Self::connect_blocking(py, creds, direct_config)
    }

    /// Connect with the credential (and optionally the environment)
    /// sourced from a ``.env``-format file.
    ///
    /// ``THETADATA_API_KEY`` selects an API key; otherwise
    /// ``THETADATA_EMAIL`` + ``THETADATA_PASSWORD`` build email +
    /// password credentials. When ``config`` is omitted the same file is
    /// also read for ``THETADATA_MARKET_DATA_TYPE`` and ``THETADATA_STREAMING_TYPE``,
    /// so one ``.env`` can carry both the credential and the
    /// environments. An explicit ``config``, ``market_data_type``, or
    /// ``streaming_type`` overrides the file's environment selection.
    #[staticmethod]
    #[pyo3(signature = (path, config=None, *, market_data_type=None, streaming_type=None))]
    fn from_dotenv(
        py: Python<'_>,
        path: &str,
        config: Option<&Config>,
        market_data_type: Option<&str>,
        streaming_type: Option<&str>,
    ) -> PyResult<Self> {
        let creds = auth::Credentials::from_dotenv(path).map_err(to_py_err)?;
        // With no explicit config / market_data_type / streaming_type, read both
        // environment selectors from the same file; otherwise honour the
        // explicit override.
        // An explicit `config` handle wins verbatim; otherwise the file is the
        // base and `market_data_type` / `streaming_type` override only the
        // selectors they name, keeping the file's other environment and host
        // settings instead of resetting to the production defaults.
        let direct_config = if config.is_some() {
            resolve_direct_config(config, market_data_type, streaming_type)?
        } else {
            apply_env_overrides(
                config::DirectConfig::from_dotenv(path).map_err(to_py_err)?,
                market_data_type,
                streaming_type,
            )?
        };
        Self::connect_blocking(py, creds, direct_config)
    }

    /// Convenience constructor: `Client.from_file("creds.txt")`.
    /// Loads credentials from a two-line file and connects with the
    /// supplied `config`, defaulting to `Config.production()`.
    ///
    /// The `config` kwarg is optional: with no kwarg the constructor
    /// targets the production endpoint. Tests and dev / stage
    /// environments reach a single-arg constructor shape via
    /// `Client.from_file("creds.txt", config=Config.dev())`.
    /// Parity with `AsyncClient.from_file()`,
    /// `MarketDataClient.from_file()`, and `StreamingClient.from_file()` — every
    /// Python client exposes the same one-call file-construction shape.
    #[staticmethod]
    #[pyo3(signature = (path, config=None))]
    fn from_file(py: Python<'_>, path: &str, config: Option<&Config>) -> PyResult<Self> {
        let creds = auth::Credentials::from_file(path).map_err(to_py_err)?;
        let direct_config = resolve_direct_config(config, None, None)?;
        Self::connect_blocking(py, creds, direct_config)
    }

    // No per-endpoint `_df` / `_arrow` / `_polars` convenience wrappers.
    // Every market-data endpoint returns `Py<<TickName>List>` (or
    // `Py<StringList>` for list endpoints); chain `.to_polars()` /
    // `.to_pandas()` / `.to_arrow()` / `.to_list()` on the return
    // value for the Arrow-backed conversion. One code path, one SSOT,
    // one place to audit.

    fn __repr__(&self) -> String {
        let Some(client) = self
            .client
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        else {
            return "Client(closed)".to_string();
        };
        let streaming = if client.stream().is_streaming() {
            "streaming=connected"
        } else {
            "streaming=none"
        };
        format!("Client(market_data=connected, {streaming})")
    }

    /// Market-data sub-namespace: `client.market_data.stock_eod(...)`.
    ///
    /// Returns a fresh [`MarketDataView`] over a cheap `Arc` clone of the
    /// inner client. No auth round-trip, no streaming-state mutation;
    /// storing `hist = client.market_data` is identical to calling
    /// `client.market_data.<endpoint>(...)` inline.
    #[getter]
    fn market_data(&self) -> PyResult<MarketDataView> {
        Ok(MarketDataView {
            client: self.client_arc()?,
        })
    }

    /// Real-time-streaming sub-namespace: `client.stream.subscribe(...)`,
    /// `client.stream.start_streaming(cb)`, …
    ///
    /// Returns a fresh [`StreamView`] sharing the inner client and the
    /// parent's callback slot, so the streaming lifecycle observed through
    /// the view is the same one the unified client manages.
    #[getter]
    fn stream(&self) -> PyResult<StreamView> {
        Ok(StreamView {
            stream: Arc::clone(self.client_arc()?.stream_service()),
            callback: Arc::clone(&self.callback),
        })
    }

    /// Deterministically close the client.
    ///
    /// Stops streaming if it is live (idempotent), waits for the streaming
    /// consumer thread to finish firing the registered callback, and drops the
    /// stored callback reference. Safe to call more than once and safe on a
    /// client that only ran market-data queries — those cases are a fast no-op.
    ///
    /// This is the recommended teardown. It runs on the calling thread with the
    /// GIL released around the wait, so the dispatcher can re-acquire the GIL
    /// via ``Python::attach`` to complete an in-flight callback before this
    /// returns — unlike letting the object fall out of scope, which relies on
    /// garbage collection timing. Prefer the context manager
    /// (``with Client(...) as c:``) so close runs on block exit automatically.
    fn close(&self, py: Python<'_>) -> PyResult<()> {
        self.close_impl(py)
    }

    /// Sync context-manager entry: returns ``self`` so
    /// ``with Client(...) as c:`` binds the client.
    fn __enter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    /// Sync context-manager exit: closes the client (stop + drain + drop the
    /// callback). Returns ``False`` so an exception raised inside the ``with``
    /// body is not swallowed.
    #[pyo3(signature = (_exc_type=None, _exc_value=None, _traceback=None))]
    fn __exit__(
        &self,
        py: Python<'_>,
        _exc_type: Option<Py<PyAny>>,
        _exc_value: Option<Py<PyAny>>,
        _traceback: Option<Py<PyAny>>,
    ) -> PyResult<bool> {
        self.close_impl(py)?;
        Ok(false)
    }

    /// Async context-manager entry: returns ``self`` so
    /// ``async with Client(...) as c:`` binds the client.
    fn __aenter__<'py>(slf: Py<Self>, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        pyo3_async_runtimes::tokio::future_into_py(py, async move { Ok(slf) })
            .map(pyo3::Bound::into_any)
    }

    /// Async context-manager exit: closes the client. The blocking stop + drain
    /// runs on a blocking worker, never inline on the event-loop thread, so a
    /// callback that round-trips through the loop cannot wedge the teardown
    /// into its full drain timeout. Resolves to
    /// ``False`` so an exception in the ``async with`` body is not swallowed.
    #[pyo3(signature = (_exc_type=None, _exc_value=None, _traceback=None))]
    fn __aexit__<'py>(
        slf: Py<Self>,
        py: Python<'py>,
        _exc_type: Option<Py<PyAny>>,
        _exc_value: Option<Py<PyAny>>,
        _traceback: Option<Py<PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        pyo3_async_runtimes::tokio::future_into_py(py, async move {
            tokio::task::spawn_blocking(move || Python::attach(|py| slf.borrow(py).close_impl(py)))
                .await
                .map_err(|e| PyRuntimeError::new_err(format!("client close task failed: {e}")))??;
            Ok(false)
        })
        .map(pyo3::Bound::into_any)
    }
}

impl Client {
    /// Shared teardown behind `close` / `__exit__` / `__aexit__`.
    ///
    /// Mirrors the `StreamingSession` context-manager exit and the C ABI
    /// `thetadatadx_client_free` contract: stop streaming, wait on the
    /// post-stop drain barrier so the consumer thread has finished firing the
    /// callback (making the callback closure safe to release), then RELEASE the
    /// core client handle and drop the stored callback. The GIL is released
    /// across both the stop and the drain so the dispatcher's `Python::attach`
    /// can make progress; nothing here blocks the interpreter.
    ///
    /// Idempotent: the handle is taken out of its slot up front, so a second
    /// close finds `None` and returns immediately. Dropping the taken `Arc`
    /// releases the market-data gRPC channel pool once no vended surface still
    /// co-owns it, and runs the core streaming service's drop (the DETACHED streaming
    /// quiesce, never a GIL-reacquiring join) — safe to drop here even with the
    /// GIL held.
    pub(crate) fn close_impl(&self, py: Python<'_>) -> PyResult<()> {
        // Take the handle out of the slot. Idempotent: a second close finds
        // `None`. Holding the `Arc` in a local means the release (drop) happens
        // at the end of this function, AFTER the synchronous stop + drain below.
        let Some(client) = self.client.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return Ok(());
        };
        let drained = py.detach(|| {
            // Snapshot the self-dispatch guard INSIDE the detached region: it
            // takes the dispatcher mutex, and taking that mutex with the GIL
            // held would stall the whole interpreter for a concurrent start's
            // full connect. A `close()` invoked from inside a per-event callback
            // runs ON the dispatcher thread; the drain flag it would wait on
            // flips only after the callback returns, so awaiting it there burns
            // the full timeout on the caller's own frame -- skip the wait on
            // that path, mirroring the core teardown self-join guard.
            //
            // The drain is NOT gated on a pre-stop `is_streaming()` snapshot:
            // that flag flips false the instant `stop_streaming()` runs, so a
            // `close()` after an explicit `stop` would skip the barrier and
            // return while the last callback is still firing. A quiesced or
            // market-data-only client leaves `prev_drained` empty, so `await_drain`
            // returns immediately -- the barrier is vacuously satisfied.
            let self_dispatch = client.stream().current_thread_is_dispatcher();
            client.close();
            if self_dispatch {
                true
            } else {
                client
                    .stream()
                    .await_drain(std::time::Duration::from_millis(
                        streaming_session::EXIT_DRAIN_TIMEOUT_MS,
                    ))
            }
        });
        // Release the stored callback now the consumer is quiesced, matching
        // `stop_streaming`'s explicit-handoff semantics: a closed client holds
        // no captured Python reference past the teardown the caller has seen.
        {
            let mut guard = self.callback.lock().unwrap_or_else(|e| e.into_inner());
            *guard = None;
        }
        if !drained {
            // The streaming pipeline is already stopped; the drain is
            // best-effort observability. Warn (matching the `StreamingSession`
            // context-manager exit) rather than raise, so a `with` body's own
            // exception is never masked by a teardown warning.
            let warnings = py.import("warnings")?;
            let msg = format!(
                "client close drain timed out after {}ms; the streaming consumer \
                 callback may still be firing.",
                streaming_session::EXIT_DRAIN_TIMEOUT_MS,
            );
            let kwargs = pyo3::types::PyDict::new(py);
            kwargs.set_item("stacklevel", 2_u32)?;
            warnings.call_method(
                "warn",
                (msg, py.get_type::<pyo3::exceptions::PyRuntimeWarning>()),
                Some(&kwargs),
            )?;
        }
        Ok(())
    }
}

#[pymethods]
impl StreamView {
    /// Whether the live streaming session is currently authenticated.
    ///
    /// Distinct from :meth:`is_streaming`: the session can be live yet
    /// briefly unauthenticated mid-reconnect (the authenticated flag is
    /// cleared on disconnect and restored on a successful re-auth).
    /// Returns ``False`` before streaming starts and after it stops.
    /// Mirrors the standalone
    /// [`crate::fpss_client::StreamingClient::is_authenticated`] and the
    /// C++ `Stream::is_authenticated()` getter.
    fn is_authenticated(&self) -> bool {
        self.stream.stream().is_authenticated()
    }

    /// Cumulative count of streaming events the TLS reader could not
    /// publish into the bounded ring because the consumer fell behind
    /// and the ring was full.
    ///
    /// Forwarded directly to
    /// [`thetadatadx::Client::dropped_event_count`] so the count
    /// matches every other binding (C ABI, TypeScript, C++). It counts
    /// every session this client has run: `reconnect()` calls
    /// `stop_streaming()` + `start_streaming()` internally, and the drops
    /// the retired session recorded stay in the total.
    ///
    /// Returns 0 before `start_streaming`, and the running total from then
    /// on, including after `stop_streaming`. Consumers should poll this on a
    /// periodic timer and emit a log on any non-zero delta.
    fn dropped_event_count(&self) -> u64 {
        self.stream.stream().dropped_event_count()
    }

    /// Point-in-time count of streaming events published into the
    /// event ring but not yet drained into your callback — the
    /// in-flight depth between the I/O thread and the dispatcher.
    ///
    /// The leading back-pressure signal: :meth:`dropped_event_count`
    /// only moves AFTER data has been lost, while a rising occupancy
    /// that approaches :meth:`ring_capacity` predicts those drops
    /// while there is still time to react. Sampling never blocks the
    /// feed; poll it from your own thread at any cadence.
    ///
    /// Forwarded to
    /// [`thetadatadx::Client::ring_occupancy`] so the value
    /// matches every other binding (C ABI, TypeScript, C++). Returns
    /// 0 before `start_streaming` and after `stop_streaming`.
    fn ring_occupancy(&self) -> usize {
        self.stream.stream().ring_occupancy()
    }

    /// Configured capacity of the streaming event ring in slots (the
    /// ``streaming_ring_size`` setting, a power of two).
    ///
    /// The fixed denominator for :meth:`ring_occupancy`: when the
    /// occupancy sample approaches this value the ring is saturating
    /// and further events will be dropped (counted by
    /// :meth:`dropped_event_count`). Returns 0 before
    /// `start_streaming` and after `stop_streaming`.
    fn ring_capacity(&self) -> usize {
        self.stream.stream().ring_capacity()
    }

    /// Milliseconds since the most recent inbound streaming frame of
    /// any kind (data tick, heartbeat, control), or ``None`` when
    /// streaming has not started or no frame has been received yet.
    ///
    /// The operator-facing staleness clock: a healthy session stays in
    /// the low hundreds of milliseconds (the upstream heartbeats even
    /// when no market data flows), so a steadily growing value is the
    /// earliest external signal of a dead or wedged connection.
    fn millis_since_last_event(&self) -> Option<u64> {
        self.stream.stream().millis_since_last_event()
    }

    /// UNIX-nanosecond receive timestamp of the most recent inbound
    /// streaming frame of any kind. Returns ``0`` when streaming has
    /// not started or no frame has been received yet. Raw feed for
    /// :meth:`millis_since_last_event`, exposed for callers
    /// correlating against their own pipeline timestamps.
    fn last_event_received_at_unix_nanos(&self) -> i64 {
        self.stream.stream().last_event_received_at_unix_nanos()
    }

    /// Address (``host:port``) of the streaming server the current
    /// session is connected to, following the session across
    /// auto-reconnects. ``None`` when streaming has not started.
    fn last_connected_addr(&self) -> Option<String> {
        self.stream.stream().last_connected_addr()
    }

    /// Snapshot of full-stream subscriptions (e.g.
    /// `SecType.OPTION.full_trades()`).
    ///
    /// Returns the same typed `Subscription` values the caller passes
    /// to `subscribe()`. Quote is never a valid full-stream kind on
    /// the streaming wire, so any such row from the core is dropped from
    /// the projection. Raises `NetworkError` when streaming has not started.
    ///
    /// Mirrors the cross-binding contract on the C++
    /// `Stream::active_full_subscriptions` (see
    /// `thetadatadx-cpp/include/thetadatadx.hpp`) and the standalone
    /// [`crate::fpss_client::StreamingClient::active_full_subscriptions`].
    fn active_full_subscriptions(&self) -> pyo3::PyResult<Vec<crate::fluent::PySubscription>> {
        use crate::errors::to_py_err;
        use thetadatadx::fpss::protocol::{FullSubscriptionKind, SubscriptionKind};
        self.stream
            .stream()
            .active_full_subscriptions()
            .map(|subs| {
                subs.into_iter()
                    .filter_map(|(kind, sec_type)| {
                        let full_kind = match kind {
                            SubscriptionKind::Trade => FullSubscriptionKind::Trades,
                            SubscriptionKind::OpenInterest => FullSubscriptionKind::OpenInterest,
                            SubscriptionKind::Quote => return None,
                            _ => return None,
                        };
                        Some(crate::fluent::PySubscription {
                            inner: thetadatadx::fpss::protocol::Subscription::Full {
                                sec_type,
                                kind: full_kind,
                            },
                        })
                    })
                    .collect()
            })
            .map_err(to_py_err)
    }

    /// Cumulative count of user-callback panics caught by the
    /// Disruptor consumer's `catch_unwind` boundary. Mirrors the
    /// `panic_count()` getter on the standalone
    /// [`crate::fpss_client::StreamingClient`] and the upstream
    /// [`thetadatadx::Client::panic_count`].
    fn panic_count(&self) -> u64 {
        self.stream.stream().panic_count()
    }
}

// ── Fluent contract-first API on the unified client ──────────────────────
//
// Polymorphic `subscribe(Subscription)` / `unsubscribe(Subscription)` /
// `subscribe_many([Subscription, ...])`. Routes through the same Rust
// core paths used by the streaming lifecycle methods below, but takes the typed `Subscription` value
// returned by `Contract.quote()` / `SecType.OPTION.full_trades()` —
// no string parsing, no kwarg gymnastics.
//
// Second `#[pymethods]` impl block enabled by the `multiple-pymethods`
// PyO3 feature flag (also used by `streaming_session.rs`).
#[pymethods]
impl StreamView {
    /// Polymorphic subscribe — primary fluent entry point.
    ///
    /// Accepts the `Subscription` value returned by `Contract.quote()`
    /// / `Contract.trade()` / `Contract.open_interest()` (per-contract
    /// scope) or by `SecType.OPTION.full_trades()` /
    /// `SecType.OPTION.full_open_interest()` (full-stream scope).
    ///
    /// ```python
    /// stock  = Contract.stock("AAPL")
    /// option = Contract.option("SPY", expiration="20261218", strike="550", right="C")
    /// client.stream.subscribe(stock.quote())
    /// client.stream.subscribe(option.trade())
    /// client.stream.subscribe(SecType.OPTION.full_trades())
    /// ```
    fn subscribe(&self, py: Python<'_>, sub: &Bound<'_, PyAny>) -> PyResult<()> {
        // `coerce_subscription` reads the Python object, so it runs with
        // the GIL held; the subscribe is a blocking wire write, so the
        // GIL is released across it. Never hold the GIL across blocking
        // network I/O.
        let inner = fluent::coerce_subscription(sub)?;
        py.detach(|| self.stream.stream().subscribe(inner))
            .map_err(to_py_err)
    }

    /// Bulk-subscribe a list / iterable of `Subscription` values.
    ///
    /// Stops at the first error and re-raises it; previously-installed
    /// subscriptions are NOT rolled back (the upstream streaming
    /// protocol does not support batched transactions).
    fn subscribe_many(&self, py: Python<'_>, subs: &Bound<'_, PyAny>) -> PyResult<()> {
        // Coerce the list under the GIL, then release it across the
        // blocking wire writes — never hold the GIL across network I/O.
        let list = fluent::coerce_subscription_list(subs)?;
        py.detach(|| self.stream.stream().subscribe_many(list))
            .map_err(to_py_err)
    }

    /// Polymorphic unsubscribe — fluent counterpart to `subscribe(sub)`.
    fn unsubscribe(&self, py: Python<'_>, sub: &Bound<'_, PyAny>) -> PyResult<()> {
        let inner = fluent::coerce_subscription(sub)?;
        py.detach(|| self.stream.stream().unsubscribe(inner))
            .map_err(to_py_err)
    }

    /// Bulk-unsubscribe a list / iterable of `Subscription` values.
    fn unsubscribe_many(&self, py: Python<'_>, subs: &Bound<'_, PyAny>) -> PyResult<()> {
        let list = fluent::coerce_subscription_list(subs)?;
        py.detach(|| self.stream.stream().unsubscribe_many(list))
            .map_err(to_py_err)
    }
}

// `Client` is THE pyclass name. No alias, no compat wrapper.

// ── AsyncClient: async-only sibling ───────────────────────
//
// A thin wrapper over a `Client` handle. `__getattr__` forwards `*_async`
// names to `client.market_data`, and the synchronous streaming names below
// to `client.stream` or to the client itself; every other name raises, so
// users who opt into the async surface do not accidentally call a blocking
// sync market-data method.

/// The synchronous names [`AsyncClient`] forwards: every method of
/// [`StreamView`], reached through `client.stream`, and [`DIRECT_ON_CLIENT`].
/// The type stub declares the whole `StreamView` surface on `AsyncClient`, and
/// `allowlist_names_exactly_the_methods_it_forwards_to` holds this list to the
/// methods the two classes define.
pub(crate) const ALLOWED_UNIFIED_PROXY_METHODS: &[&str] = &[
    // Subscription management.
    "subscribe",
    "subscribe_many",
    "unsubscribe",
    "unsubscribe_many",
    "active_subscriptions",
    "active_full_subscriptions",
    // Streaming lifecycle.
    "start_streaming",
    "stop_streaming",
    "shutdown",
    "reconnect",
    "streaming",
    "is_streaming",
    "await_drain",
    // Diagnostics.
    "dropped_event_count",
    "panic_count",
    "ring_occupancy",
    "ring_capacity",
    // Session health / liveness — StreamView getters, siblings of the
    // diagnostics above.
    "is_authenticated",
    "millis_since_last_event",
    "last_event_received_at_unix_nanos",
    "last_connected_addr",
    // Arrow RecordBatch reader — StreamView.
    "batches",
];

/// Allowlisted names that stay on `Client` and resolve directly rather
/// than via the `client.stream` [`StreamView`] surface. The stream-view
/// proxy set is [`ALLOWED_UNIFIED_PROXY_METHODS`] minus these, derived
/// inline in `AsyncClient.__getattr__` so the lists cannot drift.
const DIRECT_ON_CLIENT: [&str; 1] = ["streaming"];

#[cfg(test)]
mod async_client_tests {
    use std::collections::BTreeSet;

    use pyo3::prelude::*;
    use pyo3::types::PyType;

    use super::{ALLOWED_UNIFIED_PROXY_METHODS, Client, DIRECT_ON_CLIENT, StreamView};

    fn public_names(class: &Bound<'_, PyType>) -> BTreeSet<String> {
        class
            .dir()
            .unwrap()
            .iter()
            .map(|name| name.extract::<String>().unwrap())
            .filter(|name| !name.starts_with('_'))
            .collect()
    }

    /// A listed name its class lacks raises only when a user reaches for it,
    /// and a `StreamView` method left off the list is one the type stub
    /// declares on `AsyncClient` but `__getattr__` refuses.
    #[test]
    fn allowlist_names_exactly_the_methods_it_forwards_to() {
        Python::initialize();
        Python::attach(|py| {
            let via_stream: BTreeSet<String> = ALLOWED_UNIFIED_PROXY_METHODS
                .iter()
                .filter(|name| !DIRECT_ON_CLIENT.contains(*name))
                .map(|name| (*name).to_string())
                .collect();
            assert_eq!(via_stream, public_names(&py.get_type::<StreamView>()));
            let on_client = public_names(&py.get_type::<Client>());
            for name in DIRECT_ON_CLIENT {
                assert!(
                    ALLOWED_UNIFIED_PROXY_METHODS.contains(&name) && on_client.contains(name),
                    "`{name}` must be allowlisted and a method of Client"
                );
            }
        });
    }
}

/// Async-only sibling of `Client`.
///
/// ```python
/// import asyncio
/// from thetadatadx import AsyncClient, Credentials, Config
///
/// async def main():
///     creds = Credentials.from_file("creds.txt")
///     client = await AsyncClient.connect(creds, Config.production())
///     ticks = await client.stock_history_eod_async("AAPL", "20240101", "20240301")
///     print(ticks.to_pandas().head())
///
/// asyncio.run(main())
/// ```
///
/// Construct with `await AsyncClient.connect(...)` (or
/// `await AsyncClient.connect_from_file("creds.txt")`) from inside a
/// coroutine so the auth + connect handshake resolves off the event loop
/// instead of stalling it. The synchronous `AsyncClient(creds, config)`
/// constructor stays available for building outside a running loop.
///
/// Attribute access is restricted to the `*_async` market-data methods of
/// `Client.market_data`, the methods of `Client.stream` and
/// `Client.streaming`.
#[pyclass(module = "thetadatadx", name = "AsyncClient")]
struct AsyncClient {
    inner: Py<Client>,
}

#[pymethods]
impl AsyncClient {
    /// Synchronous constructor that runs the auth + connect handshake to
    /// completion before returning.
    ///
    /// Suitable for construction OUTSIDE a running event loop (module
    /// import, a worker thread, a `__main__` body before `asyncio.run`).
    /// Inside a coroutine, prefer ``await AsyncClient.connect(...)`` so
    /// the handshake does not stall the event loop.
    #[new]
    fn new(py: Python<'_>, creds: &Credentials, config: &Config) -> PyResult<Self> {
        let direct_config = resolve_direct_config(Some(config), None, None)?;
        let inner = Client::connect_blocking(py, creds.inner.clone(), direct_config)?;
        let client = Py::new(py, inner)?;
        Ok(Self { inner: client })
    }

    /// Awaitable constructor that yields a connected ``AsyncClient``
    /// without stalling the running event loop.
    ///
    /// The auth round-trip and gRPC channel setup resolve off the event
    /// loop, so other coroutines keep running while the connection is
    /// established. This is the preferred way to build an ``AsyncClient``
    /// from inside a coroutine::
    ///
    ///     client = await AsyncClient.connect(creds, config)
    ///
    /// The synchronous ``AsyncClient(creds, config)`` constructor remains
    /// available for construction outside a running loop.
    #[staticmethod]
    fn connect<'py>(
        py: Python<'py>,
        creds: &Credentials,
        config: &Config,
    ) -> PyResult<Bound<'py, PyAny>> {
        // Snapshot the config + credentials under the GIL before handing
        // the connect future to the runtime. `connect()` takes ownership
        // of the `DirectConfig`, and the outer `Config` handle may still
        // be mutated Python-side after this call returns its awaitable.
        let direct_config = {
            let guard = config.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.clone()
        };
        // Seed the process-global runtime from this client's runtime
        // config before the awaitable resolves, so `worker_threads` takes
        // effect when the first client in the process connects.
        runtime_from_config(&direct_config.runtime);
        let inner_creds = creds.inner.clone();
        spawn_awaitable(
            py,
            async move { thetadatadx::Client::connect(&inner_creds, direct_config).await },
            |py, client| {
                let wrapped = Client {
                    client: std::sync::Mutex::new(Some(std::sync::Arc::new(client))),
                    callback: Arc::new(Mutex::new(None)),
                };
                let inner = Py::new(py, wrapped)?;
                Ok(Py::new(py, Self { inner })?.into_any())
            },
        )
    }

    /// Convenience constructor: `AsyncClient.from_file("creds.txt")`.
    /// Accepts an optional `config` kwarg defaulting to
    /// `Config.production()` for non-production environment tests.
    #[staticmethod]
    #[pyo3(signature = (path, config=None))]
    fn from_file(py: Python<'_>, path: &str, config: Option<&Config>) -> PyResult<Self> {
        let creds = auth::Credentials::from_file(path).map_err(to_py_err)?;
        let direct_config = resolve_direct_config(config, None, None)?;
        let inner = Client::connect_blocking(py, creds, direct_config)?;
        let client = Py::new(py, inner)?;
        Ok(Self { inner: client })
    }

    /// Awaitable file constructor that yields a connected ``AsyncClient``
    /// without stalling the running event loop.
    ///
    /// Loads credentials from a two-line file (line 1 = email, line 2 =
    /// password) and connects off the event loop, defaulting to the
    /// production endpoint when no ``config`` is supplied::
    ///
    ///     client = await AsyncClient.connect_from_file("creds.txt")
    #[staticmethod]
    #[pyo3(signature = (path, config=None))]
    fn connect_from_file<'py>(
        py: Python<'py>,
        path: &str,
        config: Option<&Config>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let creds = Credentials::from_file(path)?;
        let owned_default;
        let cfg = match config {
            Some(c) => c,
            None => {
                owned_default = Config::production()?;
                &owned_default
            }
        };
        Self::connect(py, &creds, cfg)
    }

    /// Forward attribute access to the wrapped `Client`.
    /// Async-suffixed methods plus the names in
    /// [`ALLOWED_UNIFIED_PROXY_METHODS`] are reachable; everything else
    /// raises `AttributeError` so callers who picked the async surface stay
    /// on the async path.
    fn __getattr__(&self, py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
        if !name.ends_with("_async") && !ALLOWED_UNIFIED_PROXY_METHODS.contains(&name) {
            return Err(pyo3::exceptions::PyAttributeError::new_err(format!(
                "AsyncClient surfaces only `*_async` market-data methods plus \
                 streaming lifecycle helpers; `{name}` is not on the async surface. \
                 Use `Client` for the synchronous market-data methods."
            )));
        }
        let bound = self.inner.bind(py);
        // The market-data and streaming surfaces moved off `Client` onto the
        // `client.market_data` / `client.stream` sub-namespace views. Resolve
        // each proxied name against the surface that actually owns it so the
        // async façade keeps a flat call shape
        // (`await async_client.stock_history_eod_async(...)`,
        // `async_client.subscribe(...)`) over the restructured client.
        if name.ends_with("_async") {
            let market_data = bound.getattr("market_data")?;
            if let Ok(method) = market_data.getattr(name) {
                return Ok(method.unbind());
            }
            return Ok(bound.getattr(name)?.unbind());
        }
        if ALLOWED_UNIFIED_PROXY_METHODS.contains(&name) && !DIRECT_ON_CLIENT.contains(&name) {
            let stream = bound.getattr("stream")?;
            return Ok(stream.getattr(name)?.unbind());
        }
        Ok(bound.getattr(name)?.unbind())
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        let bound = self.inner.bind(py);
        let inner_repr: String = bound.call_method0("__repr__")?.extract()?;
        Ok(inner_repr.replace("Client", "AsyncClient"))
    }

    /// Deterministically close the async client — stops streaming if live,
    /// drains the consumer, and releases the callback. Awaitable: the blocking
    /// stop + drain runs on a blocking worker, never inline on the event-loop
    /// thread, so awaiting ``close()`` never parks the loop for the drain. Prefer
    /// ``async with await AsyncClient.connect(...) as c:`` so this runs on exit.
    fn close<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let inner = self.inner.clone_ref(py);
        pyo3_async_runtimes::tokio::future_into_py(py, async move {
            tokio::task::spawn_blocking(move || {
                Python::attach(|py| inner.borrow(py).close_impl(py))
            })
            .await
            .map_err(|e| PyRuntimeError::new_err(format!("client close task failed: {e}")))?
        })
        .map(pyo3::Bound::into_any)
    }

    /// Async context-manager entry: returns ``self``.
    fn __aenter__<'py>(slf: Py<Self>, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        pyo3_async_runtimes::tokio::future_into_py(py, async move { Ok(slf) })
            .map(pyo3::Bound::into_any)
    }

    /// Async context-manager exit: closes the client. The blocking stop + drain
    /// runs on a blocking worker, never inline on the event-loop thread.
    /// Resolves to ``False`` so an exception raised in the ``async with`` body
    /// is not swallowed.
    #[pyo3(signature = (_exc_type=None, _exc_value=None, _traceback=None))]
    fn __aexit__<'py>(
        &self,
        py: Python<'py>,
        _exc_type: Option<Py<PyAny>>,
        _exc_value: Option<Py<PyAny>>,
        _traceback: Option<Py<PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let inner = self.inner.clone_ref(py);
        pyo3_async_runtimes::tokio::future_into_py(py, async move {
            tokio::task::spawn_blocking(move || {
                Python::attach(|py| inner.borrow(py).close_impl(py))
            })
            .await
            .map_err(|e| PyRuntimeError::new_err(format!("client close task failed: {e}")))??;
            Ok(false)
        })
        .map(pyo3::Bound::into_any)
    }
}

// ── Typed-pyclass streaming event path ─────────────────────────────────────────
//
// The streaming `#[pyclass]` definitions and the `fpss_event_to_typed`
// conversion (borrowed `&StreamEvent` to pyclass, single pass, no
// intermediate) are expanded from the core event table.

mod stream_events;
use stream_events::{fpss_event_to_typed, register_fpss_event_classes};

#[pymethods]
impl StreamView {
    /// Start streaming and register a Python callback for incoming events.
    ///
    /// The dispatcher thread acquires the GIL
    /// via `Python::attach` to call `callback(event)` for
    /// every typed streaming event, with each invocation wrapped
    /// in `catch_unwind`. `callback` must accept exactly one
    /// positional argument, a typed streaming event class
    /// (`Quote`, `Trade`, `Ohlcvc`, `OpenInterest`,
    /// `LoginSuccess`, `ContractAssigned`, `ReqResponse`,
    /// `MarketOpen`, `MarketClose`, `ServerError`,
    /// `Disconnected`, `Reconnecting`, `Reconnected`, `Error`,
    /// `UnknownFrame`, `Connected`, `Ping`, `ReconnectedServer`,
    /// `Restart`, `UnknownControl`). Dispatch via
    /// `match event: case Quote(): ...`. Truncated / unrecognised
    /// wire frames are filtered before the callback fires and
    /// accounted on the `thetadatadx.fpss.decode_failures` metric.
    ///
    /// Events flow from the streaming reader thread into the
    /// streaming ring (`Producer::try_publish`) and out
    /// to the consumer thread that runs `callback`. The
    /// reader never blocks on user code; if the callback
    /// falls behind, ring-overflow events are dropped and
    /// counted via `dropped_event_count()`.
    ///
    /// Exceptions raised inside `callback` are caught by the
    /// `catch_unwind` boundary and routed through
    /// `PyErr::write_unraisable` (visible in `sys.stderr` and
    /// the unraisable hook); each one bumps `panic_count()`.
    pub(crate) fn start_streaming(&self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<()> {
        // Reject a non-callable up front: otherwise the dispatcher fails on
        // the first event, off the calling thread, as an unraisable TypeError.
        if !callback.bind(py).is_callable() {
            return Err(crate::errors::invalid_parameter_err(
                "start_streaming callback must be callable",
            ));
        }
        // Bind the callable behind a cheap `Arc` so the FPSS callback
        // closure (`Fn(&StreamEvent) + Send + 'static`) can clone the
        // handle into each per-event invocation. `Py<PyAny>` itself is
        // `Send + Sync` once the GIL is released, so the Arc is purely
        // a reference-count lifetime aid.
        let callback_arc: Arc<Py<PyAny>> = Arc::new(callback);
        {
            // Reserve the registration slot before releasing the GIL for the
            // blocking handshake, then DROP the guard. `close()` parks on this
            // same `Mutex<Option<Arc<Py<PyAny>>>>` WITH the GIL held; a guard
            // held across the `py.detach` connect below (whose dispatcher
            // re-acquires the GIL) would let a concurrent `close()` take the GIL
            // and block on the mutex while this thread blocks on the GIL -- a
            // whole-interpreter deadlock. Take the lock in this inner scope,
            // reject a double-registration, store the handle eagerly, and release
            // before connecting. The stop-generation guard plus this
            // double-start rejection make the wide critical section unnecessary;
            // the `CallbackReservation` armed below clears the slot again on a
            // handshake failure.
            let mut cb_guard = self.callback.lock().unwrap_or_else(|e| e.into_inner());
            // Reject double-registration with a clear PyRuntimeError. The
            // underlying `Client::start_streaming` would also error,
            // but matching the PyO3 binding's own state first gives a
            // language-idiomatic message.
            if cb_guard.is_some() {
                return Err(PyRuntimeError::new_err(
                    "streaming already started -- call stop_streaming() before start_streaming() again",
                ));
            }
            *cb_guard = Some(Arc::clone(&callback_arc));
        }
        // Own the reservation until the connect succeeds. On any non-success exit
        // -- the `?` on a handshake failure below, or a panic before the connect
        // completes -- the guard clears the slot, but ONLY if it still holds THIS
        // reservation (`Arc::ptr_eq`). The lock is dropped across the detached
        // connect, so a concurrent stop + restart may have replaced the slot with
        // a newer callback that must keep its registration. Disarmed on success.
        let mut reservation = CallbackReservation::armed(&self.callback, &callback_arc);
        let dispatch_cb = Arc::clone(&callback_arc);
        // Capture a WEAK handle to the Rust client so the dispatcher closure
        // can call `record_panic()` when the Python callback raises an
        // exception (a `PyErr` is not a Rust panic; it does not unwind through
        // `catch_unwind`, so the core counter is only bumped here). It MUST be
        // weak: a strong `Arc<StreamService>` held by the long-lived dispatcher
        // closure would keep the core streaming service alive after the user drops
        // their Python handle, so its drop (which detaches the streaming
        // teardown off the GIL thread) would never run and the session would
        // leak until process exit. Upgrading only for the `record_panic()`
        // call, and skipping it when the upgrade fails (the client is gone,
        // so there is nothing to record on), keeps the cycle broken.
        let panic_recorder = Arc::downgrade(&self.stream);

        // Never hold the GIL across the blocking network connect.
        // `start_streaming_scoped` performs the FPSS TLS socket connect
        // and the `CREDENTIALS` handshake synchronously on the calling
        // thread before it spawns the dispatcher, so the whole call is
        // released from the interpreter lock via `py.detach`. A sibling
        // Python thread keeps running while the handshake is in flight.
        // The connect path and the resulting `Result` are pure Rust: no
        // Python object is touched inside the detached region; the typed
        // exception mapping (`to_py_err`) runs AFTER the GIL is
        // re-acquired, leaving the error surface unchanged.
        //
        // GIL once per batch, not per event. The dispatcher scope below
        // re-acquires the GIL via `Python::attach` for each consumer
        // batch drain, holds it across every event in the batch, then
        // releases it across the idle inter-batch wait. The per-event
        // `Python::attach` is the cheap reentrant fast path (the GIL is
        // already held by the scope), not a full acquire-from-detached
        // every event, which is what lifts sustained drain throughput.
        // The no-GIL discipline holds: the lock never spans the blocking
        // connect and never spans the idle wait.
        //
        // The consumer is not the FPSS TLS reader thread; a slow Python
        // callback at most fills the streaming ring and bumps
        // `dropped_event_count()`, it cannot back-pressure the TLS reader
        // and trigger a vendor-side disconnect. The core SDK wraps the
        // user callback in `catch_unwind`, so a Rust panic is counted on
        // `panic_count()` and written to `sys.stderr` via
        // `PyErr::write_unraisable` rather than killing the consumer.
        // Python exceptions raised by the callback are caught via `call1`
        // returning `Err` and are also counted on `panic_count()` via
        // `panic_recorder.record_panic()` below.
        py.detach(|| {
            self.stream.stream().start_streaming_scoped(
                move |event: &fpss::StreamEvent| {
                    Python::attach(|py| {
                        // Convert the borrowed `&StreamEvent` straight to its
                        // typed pyclass, with no owned intermediate. The
                        // contract is stored inline on the event; the
                        // nested `ContractRef` Python object is built only
                        // if the callback reads `event.contract`. `call1`
                        // with a 1-tuple takes pyo3's vectorcall fast path
                        // (no heap argument tuple).
                        let typed = match fpss_event_to_typed(py, event) {
                            Ok(obj) => obj,
                            Err(err) => {
                                // Don't propagate from the dispatcher
                                // thread: there's no Python frame to
                                // raise into. Surface via the standard
                                // PyErr -> sys.stderr writer so logging
                                // pipelines and Jupyter both see it.
                                err.write_unraisable(py, None);
                                return;
                            }
                        };
                        if let Err(err) = dispatch_cb.call1(py, (typed,)) {
                            err.write_unraisable(py, None);
                            // Weak upgrade: record the callback failure only
                            // while the client is still alive. If the user has
                            // dropped it, teardown is already under way and
                            // there is no counter to bump.
                            if let Some(client) = panic_recorder.upgrade() {
                                client.stream().record_panic();
                            }
                        }
                    });
                },
                |drain| Python::attach(|_py| drain()),
                // No teardown wake hook: the dispatcher parks only on the
                // event ring (the `call1` GIL acquire never blocks waiting on
                // the teardown thread), which `client.shutdown()` already
                // signals. The bounded-queue wake hook is a TypeScript
                // `ThreadsafeFunction` concern.
                None,
            )
        })
        .map_err(to_py_err)?;
        // Connect succeeded: hand the reservation off to the live session so the
        // guard does not clear it on return. No post-connect ownership re-check
        // is needed: the core holds its dispatcher lock from before the connect
        // through the install, and every core teardown takes that lock, so a
        // concurrent stop runs either wholly before the connect, which then
        // installs normally, or after the install, retiring the fresh session.
        // Either way the core is left consistent, so the binding must not
        // itself call the shared `stop_streaming` here -- doing so would tear down
        // a DIFFERENT session a concurrent restart had already installed. The
        // standalone client shuts down its OWN unpublished client on
        // supersession; the unified client has no own client to discard, only
        // the shared core the gate governs.
        reservation.disarm();
        Ok(())
    }

    /// Whether the streaming connection is active.
    fn is_streaming(&self) -> bool {
        self.stream.stream().is_streaming()
    }

    /// Open a pull-based columnar reader over the live stream, a sibling to the per-event callback. Returns a reader of Apache Arrow record batches under a fixed schema; the same subscriptions feed it. Tune batch_size, linger, and backpressure on the returned builder/reader.
    /// Open a pull-based columnar reader over the live stream.
    ///
    /// Returns a `RecordBatchStream`, a sibling to the per-event
    /// `start_streaming(callback)`. The same subscriptions feed it,
    /// but market-data events arrive as `pyarrow.RecordBatch`
    /// values under a fixed schema. The reader is both a
    /// synchronous `Iterable` (the blocking pull releases the GIL)
    /// and an `AsyncIterable` (`async for`), and a sync / async
    /// context manager that closes the stream on exit. Open the
    /// reader first (that starts the session), then subscribe on
    /// this same surface.
    ///
    /// `batch_size` rows per batch (default 65536); `linger_ms`
    /// flushes a partial batch on a quiet stream (default 50);
    /// `backpressure` is `"block"` (default; no queue-side drops) or
    /// `"drop_oldest"`; `capacity` bounds the drop-oldest buffer.
    #[pyo3(signature = (*, batch_size=None, linger_ms=None, backpressure=None, capacity=None))]
    fn batches(
        &self,
        py: Python<'_>,
        batch_size: Option<usize>,
        linger_ms: Option<u64>,
        backpressure: Option<&str>,
        capacity: Option<usize>,
    ) -> PyResult<crate::streaming_batches::RecordBatchStream> {
        crate::streaming_batches::open_reader(
            py,
            &self.stream,
            batch_size,
            linger_ms,
            backpressure,
            capacity,
        )
    }

    /// Get a snapshot of currently active subscriptions.
    fn active_subscriptions(&self) -> PyResult<Vec<crate::fluent::PySubscription>> {
        self.stream
            .stream()
            .active_subscriptions()
            .map(|subs| {
                subs.into_iter()
                    .map(|(kind, contract)| crate::fluent::PySubscription {
                        inner: fpss::protocol::Subscription::Contract { contract, kind },
                    })
                    .collect()
            })
            .map_err(to_py_err)
    }

    /// Reconnect streaming and re-register the previously installed callback.
    ///
    /// Requires a prior `start_streaming(callback)`; raises
    /// `RuntimeError` if no callback is registered. All
    /// active subscriptions are restored on the new
    /// connection; see `thetadatadx::Client::reconnect_streaming`
    /// for partial-failure semantics.
    ///
    /// # Callback lifetime across `stop_streaming`
    ///
    /// `stop_streaming()` and `shutdown()` clear the registered
    /// callback. To resume streaming on this client after
    /// `stop_streaming()`, you MUST call `start_streaming(callback)`
    /// again with a freshly bound callable; `reconnect()` raises
    /// `RuntimeError` because no callback is held.
    ///
    /// This explicit-handoff model matches the C++ wrapper's RAII
    /// destructor and the Python `with` block's `__exit__`: the
    /// resource (the callback closure plus its captured environment)
    /// is cleared at the same scope boundary the user observes. The
    /// unified C API preserves the callback across stop/reconnect,
    /// but the Python and TypeScript bindings deliberately diverge
    /// to enforce the explicit handoff and avoid retaining captured
    /// references past a teardown the application has already
    /// observed.
    fn reconnect(&self, py: Python<'_>) -> PyResult<()> {
        // `reconnect` re-registers the previously installed callback
        // on a fresh FPSS connection. We require a prior
        // `start_streaming(callback)` so the Python surface stays
        // consistent: there is no implicit zero-callback streaming
        // mode on this binding.
        // Snapshot BOTH the slot's current `Arc` identity (`prev_arc`, for the
        // ownership-checked store below) and a fresh `clone_ref` for the
        // reconnected dispatcher. The lock is dropped across the GIL-released
        // reconnect, so a concurrent stop (clears to `None`) or restart
        // (installs a newer `Arc`) can replace the slot mid-reconnect.
        let (prev_arc, stored) = {
            let guard = self.callback.lock().unwrap_or_else(|e| e.into_inner());
            match guard.as_ref() {
                Some(cb) => (Arc::clone(cb), Python::attach(|py| cb.clone_ref(py))),
                None => {
                    return Err(PyRuntimeError::new_err(
                        "no callback registered -- call start_streaming(callback) before reconnect()",
                    ));
                }
            }
        };
        let callback_arc: Arc<Py<PyAny>> = Arc::new(stored);
        let dispatch_cb = Arc::clone(&callback_arc);
        // WEAK, not strong (see `start_streaming`): a strong `Arc<StreamService>` in
        // the long-lived dispatcher closure would pin the streaming service alive
        // past the user's drop and defeat its drop's teardown.
        let panic_recorder = Arc::downgrade(&self.stream);

        // Never hold the GIL across the blocking network reconnect.
        // `reconnect_streaming_scoped` tears the old session down, opens a
        // fresh FPSS TLS connection, re-runs the `CREDENTIALS` handshake,
        // and paces the saved-subscription replay (sleeping
        // `replay_pace_ms` between bursts), all synchronously on the
        // calling thread. The whole call is released from the interpreter
        // lock via `py.detach` so a sibling Python thread keeps running
        // while the reconnect is in flight. The reconnect path and its
        // `Result` are pure Rust; `to_py_err` maps the failure AFTER the
        // GIL is re-acquired.
        //
        // GIL once per batch, not per event; see `start_streaming`. The
        // dispatcher scope holds the GIL across each batch drain and
        // releases it across the idle wait; the per-event
        // `Python::attach` is the cheap reentrant fast path.
        py.detach(|| {
            self.stream.stream().reconnect_streaming_scoped(
                move |event: &fpss::StreamEvent| {
                    Python::attach(|py| {
                        // Borrowed `&StreamEvent` → typed pyclass in one
                        // pass; contract stored inline, ContractRef built
                        // only on `event.contract` access. `call1` with a
                        // 1-tuple uses pyo3's vectorcall fast path.
                        let typed = match fpss_event_to_typed(py, event) {
                            Ok(obj) => obj,
                            Err(err) => {
                                err.write_unraisable(py, None);
                                return;
                            }
                        };
                        if let Err(err) = dispatch_cb.call1(py, (typed,)) {
                            err.write_unraisable(py, None);
                            // Weak upgrade; see `start_streaming`.
                            if let Some(client) = panic_recorder.upgrade() {
                                client.stream().record_panic();
                            }
                        }
                    });
                },
                |drain| Python::attach(|_py| drain()),
                // No teardown wake hook; see `start_streaming` above.
                None,
            )
        })
        .map_err(to_py_err)?;

        // Ownership-checked store: install the reconnected handle ONLY if the
        // slot still holds the registration this reconnect started from
        // (`Arc::ptr_eq` against `prev_arc`). The callback lock is dropped across
        // the GIL-released reconnect, so a concurrent stop (`None`) or restart
        // (newer `Arc`) must win -- overwriting would strand their session with
        // the wrong callback. The dispatcher closure already captured a clone of
        // `callback_arc` (via `dispatch_cb`), so this Arc clone shares the same
        // callable.
        let mut guard = self.callback.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|cb| Arc::ptr_eq(cb, &prev_arc)) {
            *guard = Some(Arc::clone(&callback_arc));
        }
        Ok(())
    }

    /// Stop streaming while keeping the market-data client usable.
    ///
    /// Clears the registered callback. To resume streaming, start streaming again with a freshly bound callback -- reconnect will fail because no callback is held. See the reconnect docs for the rationale: the callback is released at the same scope boundary the application observes, so a stopped session never retains a captured reference past a teardown the caller has already seen.
    pub(crate) fn stop_streaming(&self, py: Python<'_>) {
        let previous_callback = {
            let guard = self.callback.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().map(Arc::clone)
        };
        py.detach(|| self.stream.stream().stop_streaming());
        if let Some(previous_callback) = previous_callback {
            let mut guard = self.callback.lock().unwrap_or_else(|e| e.into_inner());
            if guard
                .as_ref()
                .is_some_and(|cb| Arc::ptr_eq(cb, &previous_callback))
            {
                *guard = None;
            }
        }
    }

    /// Shut down the streaming connection.
    ///
    /// On the Python and TypeScript bindings, this clears the registered callback (same explicit-handoff semantics as stopping the stream); reconnect will then fail until the caller starts streaming again with a freshly bound callback. The C++ binding preserves the underlying connection's behaviour.
    pub(crate) fn shutdown(&self, py: Python<'_>) {
        let previous_callback = {
            let guard = self.callback.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().map(Arc::clone)
        };
        py.detach(|| self.stream.stream().stop_streaming());
        if let Some(previous_callback) = previous_callback {
            let mut guard = self.callback.lock().unwrap_or_else(|e| e.into_inner());
            if guard
                .as_ref()
                .is_some_and(|cb| Arc::ptr_eq(cb, &previous_callback))
            {
                *guard = None;
            }
        }
    }

    /// Block until the previous streaming session's consumer thread has finished firing the registered callback. Returns true if the drain completed within the timeout, false otherwise.
    pub(crate) fn await_drain(&self, py: Python<'_>, timeout_ms: u64) -> bool {
        py.detach(|| {
            self.stream
                .stream()
                .await_drain(std::time::Duration::from_millis(timeout_ms))
        })
    }
}

mod streaming_session;
use streaming_session::StreamingSession;

// `start_streaming(cb)` plus the `StreamingSession` context manager is
// the sole streaming surface on the bundled client.

mod market_data;

// ── DataFrame adapter: Arrow columnar pipeline ──
//
// Every market-data endpoint returns a typed `<TickName>List` (or
// `StringList` for list endpoints), expanded from the core tick and
// endpoint tables. Terminals live on the
// wrapper: `ticks.to_list()`, `ticks.to_arrow()`, `ticks.to_pandas()`,
// `ticks.to_polars()`: one surface, no free-function round-trip.
//
// This file owns only the thin pyarrow -> {pandas, polars} bridges
// consumed by those terminals; the list wrappers, `StringList` and the
// pyarrow handoff live in `ticks.rs`, and the Arrow builders are the
// core's `TicksArrowExt` impls.
//
// Zero-copy path:
//   Vec<tick::T>     -- Rust-side (market-data endpoints)
//     -> `<TickName>List` (decoder-owned Vec, no copy)
//     -> RecordBatch  -- the core's Arrow builders
//     -> FFI_ArrowArrayStream  -- Arrow C Stream Interface export
//     -> pyarrow.Table (imported via RecordBatchReader._import_from_c, zero-copy buffers)
//     -> pandas.DataFrame | polars.DataFrame | user code

/// pyarrow.Table -> pandas.DataFrame. pandas 2.x is required for the
/// numpy-backed zero-copy path (see `pyproject.toml` extras for the
/// version pin).
pub(crate) fn pyarrow_table_to_pandas(py: Python<'_>, table: Py<PyAny>) -> PyResult<Py<PyAny>> {
    // We don't import `pandas` explicitly -- `pyarrow.Table.to_pandas()`
    // does that internally and raises its own ImportError if pandas is
    // missing, which we re-wrap so the message guides users to the right
    // `pip install` command.
    let bound = table.bind(py);
    let df = bound.call_method0("to_pandas").map_err(|e| {
        // Re-wrap ImportError (raised by pyarrow when pandas is absent)
        // so users know which extra to install. Other errors pass through
        // untouched.
        if e.is_instance_of::<pyo3::exceptions::PyImportError>(py) {
            pyo3::exceptions::PyImportError::new_err(
                "pandas is required for .to_pandas(). Install with: pip install thetadatadx-py[pandas]",
            )
        } else {
            e
        }
    })?;
    Ok(df.unbind())
}

/// pyarrow.Table -> polars.DataFrame via `polars.from_arrow`. Requires
/// polars >= 0.20 (see `pyproject.toml`).
pub(crate) fn pyarrow_table_to_polars(py: Python<'_>, table: Py<PyAny>) -> PyResult<Py<PyAny>> {
    let polars = py.import("polars").map_err(|_| {
        pyo3::exceptions::PyImportError::new_err(
            "polars is not installed. Install it with: pip install thetadatadx-py[polars]",
        )
    })?;
    let df = polars.call_method1("from_arrow", (table,))?;
    Ok(df.unbind())
}

/// Split a date range `(start, end)` into chunks that each fit under
/// the server's 365-day cap.
///
/// Used internally by the auto-chunk pre-flight; exposed publicly so
/// tooling / test harnesses can verify the split boundaries without
/// reaching into Rust internals. Each chunk's boundaries are inclusive
/// `YYYYMMDD` strings identical to the ones every history endpoint
/// accepts.
///
/// Returns `[(start, end)]` unchanged when the span is ≤365 days.
/// Raises `ValueError` on malformed input.
///
/// Example::
///
///     >>> import thetadatadx
///     >>> thetadatadx.split_date_range("20200101", "20231231")
///     [('20200101', '20201230'), ('20201231', '20211230'), ('20211231', '20221230'), ('20221231', '20231230'), ('20231231', '20231231')]
#[pyfunction]
fn split_date_range(start: &str, end: &str) -> PyResult<Vec<(String, String)>> {
    // The pure date math lives in the core crate (shared with the
    // bulk-fetch shard planner's date axis); this wrapper only maps the
    // error into `ValueError`.
    thetadatadx::mdds::shard::split_date_range(start, end)
        .map_err(|e| PyValueError::new_err(e.to_string()))
}

// ── Module ──

/// thetadatadx — Native ThetaData SDK powered by Rust.
///
/// This Python package wraps the thetadatadx Rust crate via PyO3.
/// All data parsing, gRPC communication, and TCP streaming
/// happens in compiled Rust — Python is just the interface.
///
/// `gil_used = false` opts the module into PEP 703 free-threaded
/// interpreters (`python3.14t`). Without this attribute
/// the free-threaded build automatically re-enables the GIL on the
/// first import of this module — which would defeat the entire purpose
/// of shipping nogil wheels. Every `#[pyclass]` carries either
/// `frozen` (immutable, safe-by-construction), interior `Mutex` /
/// `RwLock` / atomic primitives, or `unsendable` (single-thread
/// affinity); see the per-pyclass audit in `feat/python-nogil-wheels`
/// PR body for the full matrix.
#[pymodule(gil_used = false)]
#[pyo3(name = "thetadatadx")]
fn thetadatadx_py(py: Python<'_>, m: &Bound<'_, PyModule>) -> PyResult<()> {
    // Pin the ring rustls `CryptoProvider` as the process-wide default
    // before any TLS handshake. See the docstring on
    // `__internal_install_ring_crypto_provider` for the rationale.
    let _ = thetadatadx::__internal_install_ring_crypto_provider();

    // Install the tracing → Python logging bridge FIRST so any `tracing`
    // events emitted during the subsequent connect / config setup reach
    // user-configured `logging.getLogger("thetadatadx")` handlers.
    logging_bridge::install_logging_bridge();

    // The tokio runtime is built lazily on the first client connect, not
    // here, so a `Config.worker_threads` value set before that connect is
    // honoured (the runtime is sized from the first client's
    // `config.runtime`). `pyo3-async-runtimes` is taught to reuse that
    // same runtime at build time via `register_async_runtime`, keeping
    // the sync and async paths on one runtime, one request semaphore, one
    // connection pool. Building it here would freeze the worker count at
    // import, before the user can set it.

    m.add_class::<Credentials>()?;
    m.add_class::<Config>()?;
    m.add_class::<Client>()?;
    m.add_class::<MarketDataView>()?;
    m.add_class::<StreamView>()?;
    m.add_class::<streaming_batches::RecordBatchStream>()?;
    m.add_class::<AsyncClient>()?;
    m.add_class::<fpss_client::StreamingClient>()?;
    m.add_class::<mdds_client::MarketDataClient>()?;
    m.add_class::<StreamingSession>()?;
    fluent::register(m)?;
    register_fpss_event_classes(m)?;
    register_tick_classes(m)?;
    market_data::register_market_data_builders(m)?;
    coerce::register_string_enums(m)?;
    register_util_submodule(m)?;

    // Typed exception hierarchy — exports `thetadatadx.ThetaDataError`,
    // `thetadatadx.AuthenticationError`, etc. See [`errors`] for the
    // full tree + mapping from `thetadatadx::Error` variants.
    errors::register_exceptions(py, m)?;

    m.add_function(wrap_pyfunction!(market_data::decode_response_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(split_date_range, m)?)?;
    // Introspection helper for the offline `MarketDataClient` block-list
    // coverage test. Mirrors `mdds_client::FPSS_TOUCHING_METHODS`.
    m.add_function(wrap_pyfunction!(mdds_client::blocked_fpss_methods, m)?)?;
    // Offline streaming-saturation bench hook (no network). Drives the real
    // Disruptor pipeline + the production GIL/marshal/callback path. Built
    // only with the `bench` feature, so the published wheel does not carry
    // it.
    #[cfg(feature = "bench")]
    m.add_function(wrap_pyfunction!(bench_streaming::__bench_flood_events, m)?)?;
    Ok(())
}

#[cfg(test)]
mod coded_field_tests {
    //! Every name Python gives an integer code, held to the core's name for
    //! that code in `thetadatadx::coded_fields()`, the table the C constants
    //! and the C++ accessors are generated from. A field the table gains
    //! fails here until Python reads it.

    use std::sync::Arc;

    use arrow::array::{Array, StringArray};
    use pyo3::prelude::*;
    use thetadatadx::fpss::batch_schema::StreamBatchBuilder;
    use thetadatadx::fpss::protocol::{Contract, OptionLeg};
    use thetadatadx::fpss::{StreamData, StreamEvent};
    use thetadatadx::{CalendarStatus, ImpliedVolSource, SecType};

    use crate::stream_events::{ContractRef, Disconnected, ReqResponse, fpss_event_to_typed};
    use crate::{Config, config, ticks};

    fn read<T: pyo3::PyClass + Into<pyo3::PyClassInitializer<T>>>(
        py: Python<'_>,
        object: T,
        attr: &str,
    ) -> String {
        let object = Bound::new(py, object).unwrap();
        object.as_any().getattr(attr).unwrap().extract().unwrap()
    }

    /// Python's name for `code`, read from the object that carries it. A
    /// config setting is a name in Python, so it is set by the core's `name`
    /// and read back.
    fn python_name(py: Python<'_>, field: &str, code: i32, name: &str) -> String {
        let disconnected = || Disconnected {
            reason: code,
            cause: code,
            cause_io_error_kind: String::new(),
            cause_timeout_ms: 0,
        };
        match field {
            "sec_type" => {
                let sec_type = SecType::from_code(code).unwrap_or(SecType::Unknown);
                let contract = Contract::full_type_marker(sec_type);
                read(py, ContractRef::from_core(&contract), "sec_type")
            }
            "result" => read(
                py,
                ReqResponse {
                    req_id: 0,
                    result: code,
                },
                "result_name",
            ),
            "reason" => read(py, disconnected(), "reason_name"),
            "reconnect_reason" => crate::reconnect_reason_name(code).to_owned(),
            "cause" => read(py, disconnected(), "cause_name"),
            "implied_vol_source" => {
                let row = thetadatadx::GreeksThirdOrderTick {
                    ms_of_day: 0,
                    bid: 0.0,
                    ask: 0.0,
                    speed: 0.0,
                    zomma: 0.0,
                    color: 0.0,
                    ultima: 0.0,
                    implied_volatility: 0.0,
                    iv_error: 0.0,
                    underlying_ms_of_day: 0,
                    underlying_price: 0.0,
                    date: 0,
                    underlying_date: 0,
                    implied_vol_source: ImpliedVolSource::from_code(code).unwrap(),
                    has_implied_vol_source: true,
                    expiration: 0,
                    strike: 0.0,
                    right: 'C',
                };
                read(
                    py,
                    ticks::GreeksThirdOrderTick::from(&row),
                    "implied_vol_source",
                )
            }
            "calendar_status" => {
                let row = thetadatadx::CalendarDay {
                    date: 0,
                    open_time: 0,
                    close_time: 0,
                    status: CalendarStatus::from_code(code).unwrap(),
                };
                read(py, ticks::CalendarDay::from(&row), "status")
            }
            "wait_mode" | "bulk_fetch" | "reconnect_jitter" => {
                let production = config::DirectConfig::try_production().unwrap();
                let config = Bound::new(py, Config::from_direct(production)).unwrap();
                config.setattr(field, name).unwrap();
                config.getattr(field).unwrap().extract().unwrap()
            }
            "reconnect_policy" => {
                let policy = match code {
                    0 => config::ReconnectPolicy::default(),
                    1 => config::ReconnectPolicy::Manual,
                    2 => config::ReconnectPolicy::Custom(Arc::new(|_, _| None)),
                    other => panic!("no reconnect policy has code {other}"),
                };
                assert_eq!(policy.code(), code);
                let mut direct = config::DirectConfig::try_production().unwrap();
                direct.reconnect.policy = policy;
                read(py, Config::from_direct(direct), "reconnect_policy")
            }
            other => panic!("Python reads no coded field named {other}"),
        }
    }

    #[test]
    fn every_code_has_the_core_name() {
        Python::initialize();
        Python::attach(|py| {
            for field in thetadatadx::coded_fields() {
                for &(code, name) in &field.codes {
                    let python = python_name(py, field.field, code, name);
                    assert_eq!(python, name, "{} code {code}", field.field);
                }
            }
        });
    }

    /// A stream batch's `sec_type` column carries the name a callback reads
    /// from the same event's contract.
    #[test]
    fn batch_sec_type_matches_the_callback_contract() {
        let leg = OptionLeg {
            expiration: "20240920",
            strike: "150",
            right: "C",
        };
        let contracts = [
            Contract::option("SPY", leg).unwrap(),
            Contract::stock("SPY"),
        ];
        let events = contracts.map(|contract| {
            StreamEvent::Data(StreamData::Trade {
                contract: Arc::new(contract),
                ms_of_day: 0,
                sequence: 0,
                condition: 0,
                size: 1,
                exchange: 0,
                price: 1.0,
                date: 20240315,
                received_at_ns: 0,
            })
        });
        let mut builder = StreamBatchBuilder::with_capacity(events.len());
        for event in &events {
            assert!(builder.append(event));
        }
        let batch = builder.finish().unwrap().unwrap();
        let column = batch.column_by_name("sec_type").unwrap();
        let batch_sec_types = column.as_any().downcast_ref::<StringArray>().unwrap();
        assert_eq!(batch_sec_types.len(), events.len());

        Python::initialize();
        Python::attach(|py| {
            for (row, event) in events.iter().enumerate() {
                let trade = fpss_event_to_typed(py, event).unwrap();
                let contract = trade.bind(py).getattr("contract").unwrap();
                let callback: String = contract.getattr("sec_type").unwrap().extract().unwrap();
                assert_eq!(batch_sec_types.value(row), callback, "row {row}");
            }
        });
    }
}
