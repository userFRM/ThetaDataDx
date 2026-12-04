/* auto-generated — do not edit by hand */
/* eslint-disable */

/**
 * Which binding artifact the generated loader actually loaded: `'native'` for
 * a native addon, otherwise the `platformArchABI` of the WASI flavor. Every
 * flavor napi-rs can build is listed, because `NAPI_RS_NATIVE_LIBRARY_PATH`
 * can point the loader at a WASI artifact this package does not build itself.
 */
export declare const __napiBindingTarget: 'native' | 'wasm32-wasi' | 'wasm32-wasip1'

export declare class Client {
  /**
   * Market-data sub-namespace: `client.marketData.stockHistoryEOD(...)`.
   *
   * Returns a fresh [`MarketDataView`] that shares the underlying
   * client connection. No auth round-trip, no streaming-state mutation.
   */
  get marketData(): MarketDataView
  /**
   * Real-time-streaming sub-namespace: `client.stream.subscribe(...)`,
   * `client.stream.startStreaming(cb)`, …
   *
   * Returns a fresh [`StreamView`] sharing the inner client and the
   * parent's callback slot, so the streaming lifecycle observed through
   * the view is the one the unified client manages.
   */
  get stream(): StreamView
  /**
   * Connect to ThetaData with a `Credentials` handle. Pass an
   * optional `Config` (`dev` / `stage` / `production`, plus any
   * tuned setters) to override the production-default endpoint.
   * Market-data only; call `client.stream.startStreaming(...)` to
   * begin streaming real-time data.
   *
   * The config is snapshot at connect time: the `Config` handle may be
   * reused or mutated afterward without affecting this client.
   *
   * ```ts
   * import { Credentials, Client } from "thetadatadx-ts";
   * const creds = Credentials.fromFile("creds.txt");
   * const client = await Client.connect(creds);
   * ```
   *
   * The gRPC channel open plus the authentication handshake are
   * network-bound, so this is `async`: the work runs on the runtime
   * off the libuv thread and napi-rs returns a `Promise<Client>`,
   * leaving the Node event loop free to service timers, IO, and queued
   * promises for the whole handshake. A plain `async` associated
   * function is used rather than a `#[napi(factory)]` because a factory
   * must return its instance synchronously.
   */
  static connect(creds: Credentials, config?: Config | undefined | null): Promise<Client>
  /**
   * Connect with a credentials file (line 1 = email, line 2 =
   * password). Convenience wrapper over `Credentials.fromFile` +
   * `connect`. Pass an optional `Config` to override the
   * production-default endpoint.
   *
   * `async` for the same reason as [`Client::connect`]: the gRPC channel
   * open plus authentication handshake run off the libuv thread and the
   * method returns a `Promise<Client>`.
   */
  static connectFromFile(path: string, config?: Config | undefined | null): Promise<Client>
  /**
   * Connect with the authentication and environment selected inline via
   * an options object, with the API key as a first-class, directly-passed
   * field.
   *
   * ```js
   * const staged = await Client.connectWith({ apiKey: "td1_...", marketDataType: "STAGE" });
   * const withLogin = await Client.connectWith({ email: "u@e.com", password: "secret" });
   * const fromEnv = await Client.connectWith({ apiKeyFromEnv: true });
   * ```
   *
   * Exactly one authentication field must be set: `apiKey`,
   * `apiKeyFromEnv`, `apiKeyFromDotenv`, the `email` + `password` pair,
   * or `credentialsFile`. Passing none, or two different ones, rejects
   * with a `ConfigError` before any network round-trip. `marketDataType`
   * (`"PROD"` / `"STAGE"`, case-insensitive) selects the market-data
   * environment and `streamingType` (`"PROD"` / `"STAGE"` / `"DEV"`, case-insensitive)
   * the streaming environment, independently. For a pre-built full
   * `Config` (or a pre-built `Credentials` handle), use
   * [`Client::connect`], which takes both.
   *
   * `async` for the same reason as [`Client::connect`].
   */
  static connectWith(options: ClientConnectOptions): Promise<Client>
  /**
   * Deterministically close the client.
   *
   * Stops streaming if it is live (idempotent), RELEASES the core client
   * handle, and releases the registered callback back to V8. Taking the
   * handle out of its slot and dropping it frees the market-data gRPC channel
   * pool once no vended surface still co-owns it, and makes the client
   * UNUSABLE: every subsequent `marketData` / `stream` access
   * rejects with "client is closed". Safe to call more than once (a second
   * close finds an empty slot and is a no-op) and safe on a client that only
   * ran market-data queries.
   *
   * This is the recommended teardown. Prefer the `using` declaration
   * (`using client = connect(...)`) so `close()` runs on scope exit through
   * `[Symbol.dispose]`; for a full streaming-drain barrier use the
   * `[Symbol.asyncDispose]` pairing (`stopStreaming()` + `awaitDrain`) the
   * context-managed session exposes.
   *
   * `close()` calls `stopStreaming()` synchronously, which retires the
   * dispatcher by joining it, so `close()` can block briefly while the
   * dispatcher finishes a callback already in flight. It does NOT run the
   * `awaitDrain` ring barrier that the `[Symbol.asyncDispose]` path runs; if
   * you need the full drain before release, use the streaming session's
   * async disposer. Dropping the taken handle then runs the core
   * `Client::Drop` (the detached streaming quiesce), which returns
   * immediately and finishes on a helper thread. Callers wanting a
   * non-blocking release let the handle drop instead of calling `close()`.
   */
  close(): void
}

/**
 * SDK configuration.
 *
 * Build a config via one of the three static factories
 * (`Config.production` / `Config.dev` / `Config.stage`), tune
 * it with the setters below, then pass it as the optional second
 * argument to `Client.connect(creds, config)` /
 * `Client.connectFromFile(path, config)`.
 *
 * Mutating methods follow JS convention and
 * return `void` (chain by calling `cfg.method(...)` then passing
 * `cfg` itself).
 *
 * A value the other bindings hold as a 64-bit unsigned integer (a time
 * in milliseconds or seconds, a byte or KB count) crosses as a `bigint`:
 * pass `250n`, or wrap a `number` as `BigInt(value)`.
 *
 * The config is consumed at connect time, so once it has been used
 * to connect a client further mutations have no effect on that client.
 */
export declare class Config {
  /** Production config (`ThetaData` NJ datacenter). */
  static production(): Config
  /** Dev streaming config (port 20200, infinite historical replay). */
  static dev(): Config
  /**
   * Market-data-staging config (market-data staging cluster + auth marker; streaming
   * stays on production). Unstable testing servers.
   */
  static stage(): Config
  /**
   * Source the target environment from a `.env`-format file.
   *
   * Starts from the production config and applies the cluster keys
   * carried by the file: `THETADATA_MARKET_DATA_TYPE` (`PROD` / `STAGE`,
   * case-insensitive) selects the environment, and the optional
   * `THETADATA_MARKET_DATA_HOST` / `THETADATA_STREAMING_HOST` keys
   * override the hosts (an explicit host wins over the environment
   * default).
   *
   * Reads the same file format and keys as `Credentials.fromDotenv`, so
   * a single `.env` file can carry both `THETADATA_API_KEY` and
   * `THETADATA_MARKET_DATA_TYPE`.
   */
  static fromDotenv(path: string): Config
  /**
   * Set the streaming reconnect policy.
   *
   * - `"auto"` (default): auto-reconnect with the per-class attempt
   *   budgets supplied by `Config.setReconnectMaxAttempts` and
   *   `Config.setReconnectMaxRateLimitedAttempts`.
   * - `"manual"`: no auto-reconnect; callers reconnect explicitly.
   */
  setReconnectPolicy(policy: string): void
  /**
   * Current reconnect policy as a string (`"auto"`, `"manual"`, or
   * `"custom"`).
   */
  get reconnectPolicy(): string
  /**
   * Install a custom reconnect policy driven by a JS callback.
   *
   * The callback is invoked with a single `{ reason, attempt }` object (a
   * [`ReconnectDecisionArgs`]) on the Node main thread, queued from an SDK
   * streaming thread, after each retriable involuntary disconnect.
   * Read `args.reason` / `args.attempt` — the arguments are NOT positional.
   * Return the reconnect
   * delay in milliseconds, or `null` to stop reconnecting (the
   * stream then emits the terminal `ReconnectsExhausted` event).
   * Permanent disconnect reasons (bad credentials, account
   * conflicts) never reach the callback. Pass `null` to restore the
   * default `Auto` policy.
   *
   * The streaming I/O thread waits for the decision, so the
   * callback should return promptly; if no decision arrives within
   * 30 seconds (for example because the Node event loop is blocked)
   * the stream stops reconnecting and emits the terminal event.
   */
  setReconnectCallback(callback?: (((arg: ReconnectDecisionArgs) => number | null)) | undefined | null): void
  /**
   * Set the streaming event ring buffer size (slots). Must be a power of
   * two from `64` to `2^24`; invalid values are rejected immediately. The slot count
   * is a pointer-width value in the core, so it marshals as a `BigInt`
   * like the other wide streaming knobs: `setStreamingRingSize(BigInt(131072))`.
   * Default `131_072`.
   */
  setStreamingRingSize(n: bigint): void
  /**
   * Set the async worker-thread count for embedded runtimes. `null`
   * (or omitted) defers to the default sizing; a number pins the worker
   * count (with `0` preserved verbatim rather than treated as unset).
   *
   * The async worker pool is process-global: it is built once, from the
   * config of the first client connected in the process. This setting
   * is therefore honored when the first client in the process is
   * created; clients connected later share the already-built pool, so
   * setting it on a subsequent config has no effect.
   */
  setWorkerThreads(n?: number | undefined | null): void
  /**
   * Current `workerThreads` setting, or `null` for the unset (auto)
   * sentinel. An explicit `0` is preserved verbatim.
   */
  get workerThreads(): number | null
  /**
   * Target market-data environment carried by this configuration:
   * `"PROD"` for the production cluster or `"STAGE"` for staging. The
   * market-data and streaming channels are selected independently;
   * `Config.production()` / `Config.stage()` (and the
   * `THETADATA_MARKET_DATA_TYPE` key on `Config.fromDotenv`) set the market-data
   * channel, and this is the readback of that selection. Mirrors the
   * `marketDataType` string the inline `Client.connectWith` factory accepts.
   */
  get marketDataEnvironment(): string
  /**
   * Target streaming environment carried by this configuration:
   * `"PROD"` for the production cluster, `"STAGE"` for the staging
   * cluster, or `"DEV"` for the dev cluster.
   * The streaming and market-data channels are selected independently;
   * `Config.production()` / `Config.dev()` (and the
   * `THETADATA_STREAMING_TYPE` key on `Config.fromDotenv`) set the streaming
   * channel, and this is the readback of that selection. Mirrors the
   * `streamingType` string the inline `Client.connectWith` factory accepts.
   */
  get streamingEnvironment(): string
  /**
   * Pin the streaming consumer thread to a CPU core, or `null` to
   * leave it under the OS scheduler (default).
   *
   * Pinning the tick-consumer thread to an isolated core gives
   * deterministic, low-jitter delivery. An out-of-range or offline
   * core is a best-effort no-op rather than an error.
   */
  setConsumerCpu(core?: number | undefined | null): void
  /** Current streaming consumer-thread CPU pin, or `null` if unpinned. */
  get consumerCpu(): number | null
  /**
   * Set the reconnect delay (ms) honoured for generic transient disconnects (TimedOut, ServerRestarting, Unspecified, …), applied to the streaming session at connect time.
   * Default `250n`.
   */
  setReconnectWaitMs(ms: bigint): void
  /**
   * Current `reconnect.wait_ms` value.
   * Default `250n`.
   */
  get reconnectWaitMs(): bigint
  /**
   * Set the reconnect delay (ms) honoured for `TooManyRequests` rate-limited disconnects, applied to the streaming session at connect time. The default matches the JVM terminal's 130 s rate-limit cooldown.
   * Default `130_000n`.
   */
  setReconnectWaitRateLimitedMs(ms: bigint): void
  /**
   * Current `reconnect.wait_rate_limited_ms` value.
   * Default `130_000n`.
   */
  get reconnectWaitRateLimitedMs(): bigint
  /**
   * Set the cap (ms) on the exponential generic-transient reconnect ladder. The ladder starts at `reconnect.wait_ms` and doubles per consecutive attempt up to this value.
   * Default `30_000n`.
   */
  setReconnectWaitMaxMs(ms: bigint): void
  /**
   * Current `reconnect.wait_max_ms` value.
   * Default `30_000n`.
   */
  get reconnectWaitMaxMs(): bigint
  /**
   * Set the flat reconnect cadence (ms) for `ServerRestarting` disconnects.
   * Default `5_000n`.
   */
  setReconnectWaitServerRestartMs(ms: bigint): void
  /**
   * Current `reconnect.wait_server_restart_ms` value.
   * Default `5_000n`.
   */
  get reconnectWaitServerRestartMs(): bigint
  /**
   * Set the subscription-replay burst size used after an auto-reconnect: frames are written in bursts of this many, each burst flushed and followed by a jittered `reconnect.replay_pace_ms` pause. Minimum `1`, validated at connect.
   * Default `50`.
   */
  setReconnectReplayBurstSize(n: number): void
  /**
   * Current `reconnect.replay_burst_size` value.
   * Default `50`.
   */
  get reconnectReplayBurstSize(): number
  /**
   * Set the pause (ms) between subscription-replay bursts after an auto-reconnect. Zero removes the pause.
   * Default `5n`.
   */
  setReconnectReplayPaceMs(ms: bigint): void
  /**
   * Current `reconnect.replay_pace_ms` value.
   * Default `5n`.
   */
  get reconnectReplayPaceMs(): bigint
  /**
   * Set the streaming read timeout (ms): the no-frames deadline after which the streaming session is declared dead and reconnects. Validated to `[100, 60_000]` at connect.
   * Default `10_000n`.
   */
  setStreamingTimeoutMs(ms: bigint): void
  /**
   * Current `streaming.timeout_ms` value.
   * Default `10_000n`.
   */
  get streamingTimeoutMs(): bigint
  /**
   * Set the per-server TCP connect timeout (ms) for the streaming connection. Validated to `[1_000, 60_000]` at connect.
   * Default `2_000n`.
   */
  setStreamingConnectTimeoutMs(ms: bigint): void
  /**
   * Current `streaming.connect_timeout_ms` value.
   * Default `2_000n`.
   */
  get streamingConnectTimeoutMs(): bigint
  /**
   * Set the streaming heartbeat ping interval (ms). Validated to `[100, 300_000]` at connect.
   * Default `100n`.
   */
  setStreamingPingIntervalMs(ms: bigint): void
  /**
   * Current `streaming.ping_interval_ms` value.
   * Default `100n`.
   */
  get streamingPingIntervalMs(): bigint
  /**
   * Set the per-iteration blocking-read slice (ms) for the streaming I/O loop. Shorter slices service outbound commands more promptly at slightly higher idle CPU. Validated to `[10, 500]` at connect.
   * Default `25n`.
   */
  setStreamingIoReadSliceMs(ms: bigint): void
  /**
   * Current `streaming.io_read_slice_ms` value.
   * Default `25n`.
   */
  get streamingIoReadSliceMs(): bigint
  /**
   * Set the TCP keepalive idle time (seconds) before the kernel sends the first probe on a silent streaming socket. Validated to `[1, 7_200]` at connect.
   * Default `5n`.
   */
  setStreamingKeepaliveIdleSecs(secs: bigint): void
  /**
   * Current `streaming.keepalive_idle_secs` value.
   * Default `5n`.
   */
  get streamingKeepaliveIdleSecs(): bigint
  /**
   * Set the interval (seconds) between TCP keepalive probes. Validated to `[1, 75]` at connect.
   * Default `2n`.
   */
  setStreamingKeepaliveIntervalSecs(secs: bigint): void
  /**
   * Current `streaming.keepalive_interval_secs` value.
   * Default `2n`.
   */
  get streamingKeepaliveIntervalSecs(): bigint
  /**
   * Set the number of unanswered TCP keepalive probes after which the kernel declares the streaming connection dead (where the platform exposes the knob). Validated to `[1, 10]` at connect.
   * Default `2`.
   */
  setStreamingKeepaliveRetries(n: number): void
  /**
   * Current `streaming.keepalive_retries` value.
   * Default `2`.
   */
  get streamingKeepaliveRetries(): number
  /**
   * Current `streaming.ring_size` value.
   * Default `131_072n`.
   */
  get streamingRingSize(): bigint
  /**
   * Set how the streaming consumer waits when the event ring is momentarily empty. Only the two modes that sleep lower idle CPU; their sleep length is `streaming.park_interval_us`.
   * Default `"spin"`.
   *
   * Accepts, case-insensitively:
   *
   * - `"spin"`: adaptive spin then a yield ramp; never sleeps, so it holds ~100% of one core.
   * - `"busyspin"`: pure spin, no yield, never sleeps; ~100% of one core like the adaptive spin, with the lowest jitter.
   * - `"park"`: spin and yield ramp, then sleep the park interval; low idle CPU.
   * - `"backoff"`: spins while events flow, sleeps the park interval once idle, resumes; low idle CPU.
   */
  setWaitMode(mode: string): void
  /**
   * Current streaming consumer wait mode.
   * Default `"spin"`.
   *
   * Reads as the lowercase name the setter takes.
   */
  get waitMode(): string
  /**
   * Set the park / backoff idle sleep length in MICROSECONDS for the streaming consumer. Used only by the two wait modes that sleep, park and backoff; ignored by the spinning ones. This is the worst-case delivery latency added to an event that arrives while the consumer is parked. The OS timer honours sleeps down to ~50 us (below that, kernel timer slack dominates, so 50 is the floor); a 100 us park is a valid low-latency option (a few percent of a core in live premarket). The client pings every ~100 ms, so a value beyond the ping cadence saves no extra CPU and only adds latency. Validated to `[50, 1_000_000]` us at connect time.
   * Default `1000n` (1 ms).
   */
  setParkIntervalUs(us: bigint): void
  /**
   * Current `streaming.park_interval_us` value, in microseconds.
   * Default `1000n` (1 ms).
   */
  get parkIntervalUs(): bigint
  /**
   * Set the wall-clock envelope (seconds) for one market-data-channel retry sequence, measured from the first attempt. Zero disables the envelope (attempt budget only).
   * Default `300n`.
   */
  setRetryMaxElapsedSecs(secs: bigint): void
  /**
   * Current `retry.max_elapsed` value in seconds; zero means disabled.
   * Default `300n`.
   */
  get retryMaxElapsedSecs(): bigint
  /**
   * Set the initial backoff delay (ms) for the market-data-channel retry policy. Subsequent retries double from here, capped at `retry.max_delay`.
   * Default `250n`.
   */
  setRetryInitialDelayMs(ms: bigint): void
  /**
   * Set the upper-bound backoff delay (ms) for the market-data-channel retry policy. The exponential schedule never exceeds this value regardless of attempt number.
   * Default `30_000n` (30 s).
   */
  setRetryMaxDelayMs(ms: bigint): void
  /**
   * Set the total attempt budget for the market-data-channel retry policy. `1` disables retry (single call only); higher values permit retries up to `max_attempts - 1` after the initial call.
   * Default `20`.
   */
  setRetryMaxAttempts(n: number): void
  /**
   * Current `retry.max_attempts` value.
   * Default `20`.
   */
  get retryMaxAttempts(): number
  /**
   * Toggle AWS-style full jitter on the market-data-channel retry policy. Without it the backoff schedule is deterministic (`min(max_delay, initial * 2^attempt)`), which is useful for tests that need to assert exact timings.
   * Default `true`.
   */
  setRetryJitter(jitter: boolean): void
  /**
   * Current `retry.jitter` value.
   * Default `true`.
   */
  get retryJitter(): boolean
  /** Set the market-data gRPC port. The environment factories set it; override it together with the market-data host to reach the market-data service at another address, such as a test server. A port outside `0..=65535` is rejected. */
  setMarketDataPort(port: number): void
  /** Current market-data gRPC port. */
  get marketDataPort(): number
  /**
   * Set the warning threshold, in bytes, for buffered (non-streaming) historical responses. An endpoint whose decoded response exceeds it logs a warning pointing the caller at the endpoint's streaming variant, which delivers the same rows chunk by chunk with memory bounded to one chunk; the buffered data is still delivered. Zero disables the warning entirely.
   * Default `104_857_600n` (100 MiB).
   */
  setWarnOnBufferedThresholdBytes(n: bigint): void
  /**
   * Current `market_data.warn_on_buffered_threshold_bytes` value, in bytes.
   * Default `104_857_600n` (100 MiB).
   */
  get warnOnBufferedThresholdBytes(): bigint
  /**
   * Set how long (seconds) a market-data request may wait on a silent server: for the response to start, and then for each next message.
   *
   * A request that did not set its own deadline has no limit on its total length, so a large pull that keeps streaming runs to completion, while a live-but-silent stream fails as a stall instead of blocking forever (the gRPC keepalive PING only detects a fully dead peer). The default leaves room for the server to prepare a large response, such as a one-day chain of one-second bars, before its first row. Zero does not disable the limit: it is floored to the 2700-second default at request time.
   * Default `2700n` (45 minutes).
   */
  setRequestTimeoutSecs(secs: bigint): void
  /**
   * Current `market_data.request_timeout_secs` value. A stored zero is floored to the 2700-second default at request time rather than disabling the limit.
   * Default `2700n` (45 minutes).
   */
  get requestTimeoutSecs(): bigint
  /**
   * Set the initial per-stream HTTP/2 flow-control window, in KB, for the market-data gRPC channel. A larger window raises the throughput ceiling on bulk streaming pulls before HTTP/2 backpressure kicks in. The value is clamped into `[64, 2_097_151]` KB at validate/connect time.
   * Default `8192n` (8 MiB).
   */
  setMarketDataStreamWindowSizeKb(kb: bigint): void
  /**
   * Current per-stream HTTP/2 flow-control window (KB) for the market-data gRPC channel.
   * Default `8192n` (8 MiB).
   */
  get marketDataStreamWindowSizeKb(): bigint
  /**
   * Set the initial connection-level HTTP/2 flow-control window, in KB, for the market-data gRPC channel. A larger window raises the throughput ceiling on bulk streaming pulls before HTTP/2 backpressure kicks in. The value is clamped into `[64, 2_097_151]` KB at validate/connect time.
   * Default `16384n` (16 MiB).
   */
  setMarketDataConnectionWindowSizeKb(kb: bigint): void
  /**
   * Current connection-level HTTP/2 flow-control window (KB) for the market-data gRPC channel.
   * Default `16384n` (16 MiB).
   */
  get marketDataConnectionWindowSizeKb(): bigint
  /**
   * Set the automatic bulk-fetch sharding policy for history pulls, covering both the buffered and the chunk-streaming call paths.
   * Default `"off"`.
   *
   * Accepts, case-insensitively:
   *
   * - `"auto"`: a large history pull is split into concurrent requests across the account's concurrent-request budget: its requested date range into equal bands of whole days, or, on buffered calls, one day of ticks into equal time bands that overlap by a few seconds, decided from the request shape alone, or, for a one-day bar or quote-tick chain over every expiration, one request per expiration after one request that lists the day's contracts. A one-day option chain over both rights splits into its calls and its puts first. Buffered pulls merge the shards back into exactly the rows of the single-stream response, joining overlapping time bands at the rows both return and sending the query again as one request if a join does not check out: single-contract, stock, and index pulls keep the exact single-stream row order, while option-chain pulls come back in a deterministic canonical order (expiration, strike, right ascending; calls before puts; each contract's rows in the server's order). Streaming pulls never cut a day by time and forward each band's chunks to the handler as they arrive: every chunk exactly once, each band's chunks in the server's order, but chunks from different bands interleave in arrival order rather than the single stream's order. Small pulls and non-history endpoints are never sharded.
   * - `"off"`: every query runs as a single stream, in the server's own row and chunk order.
   */
  setBulkFetch(policy: string): void
  /**
   * Current bulk-fetch sharding policy.
   * Default `"off"`.
   *
   * Reads as the lowercase name the setter takes.
   */
  get bulkFetch(): string
  /**
   * Set the upper bound on concurrent sub-requests per sharded bulk fetch. Unset, the default, a sharded pull uses the full concurrent-request budget: the channel-pool size resolved from `market_data.max_concurrent_requests`. Set, a sharded pull spreads across at most that many sub-requests; the applied value is clamped into `[1, pool_size]` when a plan is built, and validation floors an explicit `0` to `1`.
   *
   * `null` or `undefined` unsets the value.
   */
  setShardConcurrency(n?: number | undefined | null): void
  /**
   * Current `market_data.shard_concurrency` value. Unset means a sharded pull uses the full concurrent-request budget.
   *
   * `null` when unset.
   */
  get shardConcurrency(): number | null
  /**
   * Set the number of concurrent in-flight market-data requests: the size of the gRPC channel pool and of the request semaphore that admits requests onto it, resolved at connect time.
   *
   * Unset, the default, the pool is sized to the account's subscription tier from the auth response (Free 1 / Value 2 / Standard 4 / Pro 8). Set, the pool is that size verbatim, with no client-side cap: the allowance is enforced server-side, so an account boosted above its base tier sets the boosted value and runs that wide. Requests past the server's allowance surface as `ResourceExhausted` and are retried with backoff. Validation floors an explicit `0` to `1`.
   *
   * `null` or `undefined` unsets the value.
   */
  setMaxConcurrentRequests(n?: number | undefined | null): void
  /**
   * Current `market_data.max_concurrent_requests` value. Unset means the pool is sized to the account's subscription tier at connect time.
   *
   * `null` when unset.
   */
  get maxConcurrentRequests(): number | null
  /**
   * Current `retry.initial_delay` value in ms.
   * Default `250n`.
   */
  get retryInitialDelayMs(): bigint
  /**
   * Current `retry.max_delay` value in ms.
   * Default `30_000n` (30 s).
   */
  get retryMaxDelayMs(): bigint
  /**
   * Set the per-class transient-failure attempt budget for the auto-reconnect path. No effect unless the reconnect policy is `Auto`.
   * Default `30`.
   */
  setReconnectMaxAttempts(maxAttempts: number): void
  /**
   * Current generic-transient reconnect attempt budget. Under a reconnect policy other than `Auto` it reads the default limit, since the budgets apply only under `Auto`.
   * Default `30`.
   */
  get reconnectMaxAttempts(): number
  /**
   * Set the per-class rate-limited (`TooManyRequests`) attempt budget for the auto-reconnect path. No effect unless the reconnect policy is `Auto`.
   * Default `100`.
   */
  setReconnectMaxRateLimitedAttempts(maxRateLimitedAttempts: number): void
  /**
   * Current rate-limited (`TooManyRequests`) reconnect attempt budget. Under a reconnect policy other than `Auto` it reads the default limit, since the budgets apply only under `Auto`.
   * Default `100`.
   */
  get reconnectMaxRateLimitedAttempts(): number
  /**
   * Set the `ServerRestarting` reconnect attempt budget. No effect unless the reconnect policy is `Auto`.
   * Default `60`.
   */
  setReconnectMaxServerRestartAttempts(n: number): void
  /**
   * Current `ServerRestarting` reconnect attempt budget. Under a reconnect policy other than `Auto` it reads the default limit, since the budgets apply only under `Auto`.
   * Default `60`.
   */
  get reconnectMaxServerRestartAttempts(): number
  /**
   * Set the wall-clock reconnect envelope (seconds) for the generic-transient and server-restart classes, measured from the first attempt of a consecutive-reconnect sequence. Zero disables the envelope (attempt budgets only). No effect unless the reconnect policy is `Auto`.
   * Default `300n`.
   */
  setReconnectMaxElapsedSecs(secs: bigint): void
  /**
   * Current wall-clock reconnect envelope in seconds; zero means disabled. Under a reconnect policy other than `Auto` it reads the default limit, since the budgets apply only under `Auto`.
   * Default `300n`.
   */
  get reconnectMaxElapsedSecs(): bigint
  /**
   * Set the continuous successful-data-flow window (seconds) after which the auto-reconnect attempt counters reset. No effect unless the reconnect policy is `Auto`.
   * Default `60n`.
   */
  setReconnectStableWindowSecs(secs: bigint): void
  /**
   * Current stable-window reset interval in seconds. Under a reconnect policy other than `Auto` it reads the default limit, since the budgets apply only under `Auto`.
   * Default `60n`.
   */
  get reconnectStableWindowSecs(): bigint
  /** Set the Nexus auth URL. The default is the upstream production endpoint; override it to point at a staging cluster for testing. */
  setNexusUrl(url: string): void
  /** Current `auth.nexus_url` value. */
  get nexusUrl(): string
  /** Set the `QueryInfo.client_type` identifier. The default is `"rust-thetadatadx"`; override it to identify a deployment fleet in server-side dashboards. */
  setClientType(clientType: string): void
  /** Current `auth.client_type` value. */
  get clientType(): string
  /** Set the market-data gRPC host. The environment factories set it; override it together with the market-data port to reach the market-data service at another address, such as a test server. */
  setMarketDataHost(host: string): void
  /** Current market-data gRPC host. */
  get marketDataHost(): string
  /**
   * Set the jitter strategy applied to every reconnect delay.
   * Default `"full"`.
   *
   * Accepts, case-insensitively:
   *
   * - `"full"`: sample uniformly from `[0, delay]`.
   * - `"none"`: deterministic delays, for tests only.
   */
  setReconnectJitter(mode: string): void
  /**
   * Current reconnect jitter mode.
   * Default `"full"`.
   *
   * Reads as the lowercase name the setter takes.
   */
  get reconnectJitter(): string
}

/**
 * Fluent contract identifier — stock or option.
 *
 * Use `Contract.stock("AAPL")` / `Contract.option(...)` to build one.
 * The class is also exported under the name `ContractRef`; `Contract`
 * is an alias for it, so the two names are interchangeable.
 */
export declare class ContractRef {
  /** Construct a stock contract. */
  static stock(symbol: string): ContractRef
  /** Construct an index contract. */
  static index(symbol: string): ContractRef
  /**
   * Construct an option contract. The expiration / strike / right
   * travel in a single `OptionLeg` object with named keys —
   * `Contract.option("SPY", { expiration: "20261218", strike: "550",
   * right: "C" })` — rather than as adjacent positional strings, so a
   * swapped expiration/strike/right pair cannot pass silently. `right`
   * accepts `"C"` / `"CALL"` / `"P"` / `"PUT"` (case-insensitive);
   * `strike` is the price in dollars as a number or string (`550`,
   * `550.5`, and `"550"` are equivalent).
   */
  static option(symbol: string, leg: OptionLeg): ContractRef
  /** Per-contract Quote subscription. */
  quote(): Subscription
  /** Per-contract Trade subscription. */
  trade(): Subscription
  /** Per-contract OpenInterest subscription. */
  openInterest(): Subscription
  /** Per-contract market-value subscription. */
  marketValue(): Subscription
  /** Underlying symbol (e.g. `"AAPL"`, `"SPY"`). */
  get symbol(): string
  /**
   * Security type as an upper-case string (`"STOCK"`, `"OPTION"`,
   * `"INDEX"`).
   */
  get secType(): string
  /** Expiration date as a `YYYYMMDD` integer; `null` for non-options. */
  get expiration(): number | null
  /**
   * Strike price in dollars; `null` for non-options. Reads back the
   * same notation `Contract.option(.., strike, ..)` takes, and joins
   * directly against historical-row `strike` columns.
   */
  get strike(): number | null
  /** Option right (`"C"` / `"P"`); `null` for non-options. */
  get right(): string | null
  /**
   * String rendering for `console.log` / template literals, e.g.
   * `"SPY OPTION 20261218 C 550"` or `"AAPL STOCK"`. The strike reads
   * in dollars, matching the `strike` getter. Delegates to
   * the same core rendering the Python `Contract` `__str__` uses, so
   * the two bindings print a contract identically. Without it a
   * `ContractRef` prints as an opaque `ContractRef {}` because its
   * getters do not surface on inspection.
   */
  toString(): string
}

/**
 * ThetaData login credentials.
 *
 * Build from an email + password pair (`new Credentials(email,
 * password)`) or load from a credentials file (`Credentials.fromFile`,
 * line 1 = email, line 2 = password), then pass the handle to a client
 * `connect(creds, config?)`.
 *
 * ```ts
 * import { Credentials, Client } from "thetadatadx-ts";
 * const creds = Credentials.fromFile("creds.txt");
 * const client = await Client.connect(creds);
 * ```
 */
export declare class Credentials {
  /** Create credentials from an email and password. */
  constructor(email: string, password: string)
  /** Load credentials from a file (line 1 = email, line 2 = password). */
  static fromFile(path: string): Credentials
  /**
   * Authenticate with an API key instead of an email + password. The
   * key is trimmed and held as secret material; `toString` never
   * exposes it.
   */
  static fromApiKey(apiKey: string): Credentials
  /**
   * Authenticate with an API key paired with an account email. The
   * email is lowercased and trimmed; an empty email is dropped.
   */
  static fromApiKeyWithEmail(email: string, apiKey: string): Credentials
  /**
   * Source credentials strictly from the `THETADATA_API_KEY`
   * environment variable. Strict: an unset or whitespace-only value
   * rejects with `[ConfigError]` rather than falling back, and there is
   * no `creds.txt` file fallback. Use `fromEnvOrFile` when a file
   * fallback is wanted instead.
   */
  static fromEnv(): Credentials
  /**
   * Source credentials from the environment, falling back to a file.
   * When `THETADATA_API_KEY` is set and non-empty an API key is used;
   * otherwise the two-line file at `path` is read.
   */
  static fromEnvOrFile(path: string): Credentials
  /**
   * Source credentials from a `.env`-format file. The file uses the
   * common `.env` grammar (one `KEY=VALUE` per line, optional `export`
   * prefix, `#` comments, optional quotes). `THETADATA_API_KEY`
   * selects an API key; otherwise `THETADATA_EMAIL` +
   * `THETADATA_PASSWORD` build email + password credentials.
   */
  static fromDotenv(path: string): Credentials
  /** Redacted string form — never exposes the email or password. */
  toString(): string
}

/**
 * Standalone market-data-only client.
 *
 * Opens ONLY the historical data channel and the Nexus authentication
 * flow — no real-time streaming connection or streaming state machine.
 * This lets a caller run a market-data-only session alongside a parallel
 * streaming process without the unified `Client` taking over
 * the Nexus session at connect time.
 *
 * The full historical / list / snapshot / at-time / flat-files surface
 * is identical to the unified client, so `marketDataClient.stockHistoryEOD(...)`
 * behaves exactly like `client.marketData.stockHistoryEOD(...)`. The streaming and
 * subscription methods are simply not present: there is no
 * `startStreaming` / `subscribe` on this class, so a market-data-only handle
 * cannot open a streaming slot. Use `StreamingClient` for streaming, or the
 * unified `Client` when you need both surfaces.
 *
 * ```ts
 * import { MarketDataClient } from "thetadatadx-ts";
 * const marketData = await MarketDataClient.connectFromFile("creds.txt");
 * const eod = await marketData.stockHistoryEOD("AAPL", "20240101", "20240301");
 * ```
 */
export declare class MarketDataClient {
  /**
   * Connect to ThetaData with a `Credentials` handle and open the
   * historical data channel. Market-data only — this client never
   * opens the streaming transport. Pass an optional `Config` to
   * override the production-default endpoint. Use `StreamingClient` for
   * real-time data.
   *
   * The config is snapshot at connect time: the `Config` handle may be
   * reused or mutated afterward without affecting this client.
   *
   * `async` for the same reason as [`Client::connect`]: the channel open
   * plus authentication handshake run off the libuv thread and the
   * method returns a `Promise<MarketDataClient>`, so the Node event loop
   * is never frozen for the handshake.
   */
  static connect(creds: Credentials, config?: Config | undefined | null): Promise<MarketDataClient>
  /**
   * Connect with a credentials file (line 1 = email, line 2 =
   * password). Convenience wrapper over `Credentials.fromFile` +
   * `connect`. Market-data only. Pass an optional
   * `Config` to override the production-default endpoint.
   *
   * `async` for the same reason as [`MarketDataClient::connect`].
   */
  static connectFromFile(path: string, config?: Config | undefined | null): Promise<MarketDataClient>
  /**
   * Deterministically close the market-data client.
   *
   * The market-data-only surface never opens streaming, so there is no
   * dispatcher to drain; closing takes the core client handle out of its slot
   * and drops it, RELEASING the gRPC channel pool once no vended surface still
   * co-owns it and making the client UNUSABLE (every endpoint call rejects
   * with "client is closed"). Matches the unified `Client` lifecycle across
   * every binding. Idempotent — a second close finds an empty slot. Prefer the
   * `using` declaration (`using c = await MarketDataClient.connect(...)`) so
   * `close()` runs on scope exit through `[Symbol.dispose]`.
   */
  close(): void
  /**
   * List all available stock ticker symbols.
   *
   * A symbol can be defined as a unique identifier for a stock / underlying asset. Common terms also include: root, ticker, and underlying. This endpoint returns all traded symbols for stocks. This endpoint is updated overnight.
   */
  stockListSymbols(options?: StockListSymbolsOptions | undefined | null): Promise<Array<string>>
  /**
   * List available dates for a stock by request type (EOD, TRADE, QUOTE, etc.).
   *
   * Lists all dates of data that are available for a stock with a given request type and symbol. This endpoint is updated overnight.
   */
  stockListDates(requestType: string, symbol: string, options?: StockListDatesOptions | undefined | null): Promise<Array<string>>
  /**
   * Get the latest OHLC snapshot for one or more stocks.
   *
   * Provides a real-time Open, High, Low, Close for the current day.
   * * Returns a real-time session OHLC from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * * Returns a 15-minute delayed session OHLC from the UTP & CTA feeds if the account has the stocks value subscription.
   * * Theta Data resets its snapshot cache at midnight ET every day. This endpoint may not work on a weekend where there were no eligible messages sent over exchange feeds. We recommend using historic requests during the weekend.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   * - `current_day_only`: `false`
   */
  stockSnapshotOHLC(symbols: string | Array<string>, options?: StockSnapshotOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Run the `stockSnapshotOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockSnapshotOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockSnapshotOHLCWithColumns(symbols: string | Array<string>, options?: StockSnapshotOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Get the latest trade snapshot for one or more stocks.
   *
   * Returns a real-time last trade from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   *
   * - Theta Data resets its snapshot cache at midnight ET every day. This endpoint may not work on a weekend where there were no eligible messages sent over exchange feeds. We recommend using historic requests during the weekend.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   * - `current_day_only`: `false`
   */
  stockSnapshotTrade(symbols: string | Array<string>, options?: StockSnapshotTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Run the `stockSnapshotTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockSnapshotTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockSnapshotTradeWithColumns(symbols: string | Array<string>, options?: StockSnapshotTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Get the latest NBBO quote snapshot for one or more stocks.
   *
   * * Returns a real-time last BBO quote from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * * Returns a 15-minute delayed NBBO quote from the UTP & CTA feeds account has the stocks value subscription subscription.
   * - Theta Data resets its snapshot cache at midnight ET every day. This endpoint may not work on a weekend where there were no eligible messages sent over exchange feeds. We recommend using historic requests during the weekend.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   * - `current_day_only`: `false`
   */
  stockSnapshotQuote(symbols: string | Array<string>, options?: StockSnapshotQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Run the `stockSnapshotQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockSnapshotQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockSnapshotQuoteWithColumns(symbols: string | Array<string>, options?: StockSnapshotQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Get the latest market value snapshot for one or more stocks.
   *
   * * Returns a real-time market value derived from the last BBO quote from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * * Returns a 15-minute delayed market value derived from an NBBO quote from the UTP & CTA feeds if the account has the stocks value subscription subscription.
   * - Theta Data resets its snapshot cache at midnight ET every day. This endpoint may not work on a weekend where there were no eligible messages sent over exchange feeds. We recommend using historic requests during the weekend.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   * - `current_day_only`: `false`
   */
  stockSnapshotMarketValue(symbols: string | Array<string>, options?: StockSnapshotMarketValueOptions | undefined | null): Promise<Array<MarketValueTick>>
  /** Run the `stockSnapshotMarketValue` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockSnapshotMarketValue` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `marketValueTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockSnapshotMarketValueWithColumns(symbols: string | Array<string>, options?: StockSnapshotMarketValueOptions | undefined | null): Promise<MarketValueTickWithColumns>
  /**
   * Fetch end-of-day stock data for a date range. Returns OHLCV + bid/ask per trading day.
   *
   * Since the equity SIPs only generate a partial EOD report, Theta Data generates a national EOD report at 17:15 ET each day. ``created`` represents the datetime the report was generated and ``last_trade`` represents the datetime of the last trade. The quote in the response represents the last NBBO reported by CTA or UTP at the time of report generation. You can read more about EOD & OHLC data here. Theta Data plans to avail SIP EOD reports in the near future.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockHistoryEODStream`.
   */
  stockHistoryEOD(symbol: string, startDate: string, endDate: string, options?: StockHistoryEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `stock_history_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `stockHistoryEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockHistoryEODStream(symbol: string, startDate: string, endDate: string, options: StockHistoryEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockHistoryEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockHistoryEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockHistoryEODWithColumns(symbol: string, startDate: string, endDate: string, options?: StockHistoryEodOptions | undefined | null): Promise<EodTickWithColumns>
  /**
   * Fetch intraday OHLC bars for a stock on a single date.
   *
   * - Aggregated OHLC bars that use SIP rules for each bar. Time timestamp of the bar represents the opening time of the bar. For a trade to be part of the bar:  ``bar time`` <= ``trade time`` < ``bar timestamp + ivl``, where ivl is the specified interval size in milliseconds.
   * - Set the ``venue`` parameter to ``nqb`` to access current-day real-time historic data from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `venue`: `"nqb"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockHistoryOHLCStream`.
   */
  stockHistoryOHLC(symbol: string, options?: StockHistoryOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Stream `stock_history_ohlc` rows into `callback` without materialising the full response in memory. `callback(rows: OhlcTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockHistoryOHLC` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockHistoryOHLCStream(symbol: string, options: StockHistoryOhlcOptions | undefined | null, callback: (rows: Array<OhlcTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockHistoryOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockHistoryOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockHistoryOHLCWithColumns(symbol: string, options?: StockHistoryOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Fetch all trades for a stock on a given date.
   *
   * Returns every trade reported by UTP & CTA. Set the ``venue`` parameter to ``nqb`` to access current-day real-time historic data from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `venue`: `"nqb"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockHistoryTradeStream`.
   */
  stockHistoryTrade(symbol: string, options?: StockHistoryTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Stream `stock_history_trade` rows into `callback` without materialising the full response in memory. `callback(rows: TradeTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockHistoryTrade` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockHistoryTradeStream(symbol: string, options: StockHistoryTradeOptions | undefined | null, callback: (rows: Array<TradeTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockHistoryTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockHistoryTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockHistoryTradeWithColumns(symbol: string, options?: StockHistoryTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Fetch NBBO quotes for a stock on a given date at a given interval.
   *
   * - Returns every NBBO quote reported by UTP and CTA.
   * - If the ``interval`` parameter is specified, the quote for each interval represents the last quote prior to the interval's timestamp.
   * - Set the ``venue`` parameter to ``nqb`` to access current-day real-time historic data from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `venue`: `"nqb"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockHistoryQuoteStream`.
   */
  stockHistoryQuote(symbol: string, options?: StockHistoryQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Stream `stock_history_quote` rows into `callback` without materialising the full response in memory. `callback(rows: QuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockHistoryQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockHistoryQuoteStream(symbol: string, options: StockHistoryQuoteOptions | undefined | null, callback: (rows: Array<QuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockHistoryQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockHistoryQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockHistoryQuoteWithColumns(symbol: string, options?: StockHistoryQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Fetch combined trade + quote ticks for a stock on a given date.
   *
   * Returns every trade reported by UTP & CTA paired with the last BBO quote reported by UTP or CTA at the time of trade. A quote is matched with a trade if its timestamp ``<=`` the trade timestamp. If you prefer to match quotes with timestamps that are ``<`` the trade timestamp, specify the ``exclusive`` parameter to ``true``. Set the ``venue`` parameter to ``nqb`` to access current-day real-time historic data from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `exclusive`: `true`
   * - `venue`: `"nqb"`
   * - `use_time_based_trade_quote`: `false`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockHistoryTradeQuoteStream`.
   */
  stockHistoryTradeQuote(symbol: string, options?: StockHistoryTradeQuoteOptions | undefined | null): Promise<Array<TradeQuoteTick>>
  /** Stream `stock_history_trade_quote` rows into `callback` without materialising the full response in memory. `callback(rows: TradeQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockHistoryTradeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockHistoryTradeQuoteStream(symbol: string, options: StockHistoryTradeQuoteOptions | undefined | null, callback: (rows: Array<TradeQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockHistoryTradeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockHistoryTradeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockHistoryTradeQuoteWithColumns(symbol: string, options?: StockHistoryTradeQuoteOptions | undefined | null): Promise<TradeQuoteTickWithColumns>
  /**
   * Fetch the trade at a specific time of day across a date range.
   *
   * #### Real-time request:
   * - Returns a real-time session from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * - Returns a 15-minute delayed session from the UTP & CTA feeds account has the stocks value subscription subscription.
   *
   * #### Historical request:
   * Returns the last trade reported by UTP & CTA feeds at a specified millisecond of the day.
   * Trade condition mappings can be found here.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockAtTimeTradeStream`.
   */
  stockAtTimeTrade(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: StockAtTimeTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Stream `stock_at_time_trade` rows into `callback` without materialising the full response in memory. `callback(rows: TradeTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockAtTimeTrade` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockAtTimeTradeStream(symbol: string, startDate: string, endDate: string, timeOfDay: string, options: StockAtTimeTradeOptions | undefined | null, callback: (rows: Array<TradeTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockAtTimeTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockAtTimeTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockAtTimeTradeWithColumns(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: StockAtTimeTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Fetch the quote at a specific time of day across a date range.
   *
   * #### Real-time request:
   *   - Subscription tier standard or higher will default to NQB.
   *   - Real-time last BBO quote at-time_of_day-time from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   *   - 15-minute delayed NBBO quote at-time_of_day-time from the UTP & CTA feeds account has the stocks value subscription subscription.
   *
   * #### Historical request:
   *   Returns the last NBBO quote reported by UTP & CTA feeds at a specified millisecond of the day.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockAtTimeQuoteStream`.
   */
  stockAtTimeQuote(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: StockAtTimeQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Stream `stock_at_time_quote` rows into `callback` without materialising the full response in memory. `callback(rows: QuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockAtTimeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockAtTimeQuoteStream(symbol: string, startDate: string, endDate: string, timeOfDay: string, options: StockAtTimeQuoteOptions | undefined | null, callback: (rows: Array<QuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockAtTimeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockAtTimeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockAtTimeQuoteWithColumns(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: StockAtTimeQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Fetch the end-of-day report of every stock for one date. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockFlatFileEODStream`.
   */
  stockFlatFileEOD(date: string, options?: StockFlatFileEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `stock_flat_file_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `stockFlatFileEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockFlatFileEODStream(date: string, options: StockFlatFileEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockFlatFileEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockFlatFileEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockFlatFileEODWithColumns(date: string, options?: StockFlatFileEodOptions | undefined | null): Promise<EodTickWithColumns>
  /** Write the `stockFlatFileEOD` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  stockFlatFileEODToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Fetch every stock trade of one date, each paired with the NBBO quote at the time of the trade. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockFlatFileTradeQuoteStream`.
   */
  stockFlatFileTradeQuote(date: string, options?: StockFlatFileTradeQuoteOptions | undefined | null): Promise<Array<TradeQuoteTick>>
  /** Stream `stock_flat_file_trade_quote` rows into `callback` without materialising the full response in memory. `callback(rows: TradeQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `stockFlatFileTradeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockFlatFileTradeQuoteStream(date: string, options: StockFlatFileTradeQuoteOptions | undefined | null, callback: (rows: Array<TradeQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockFlatFileTradeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockFlatFileTradeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockFlatFileTradeQuoteWithColumns(date: string, options?: StockFlatFileTradeQuoteOptions | undefined | null): Promise<TradeQuoteTickWithColumns>
  /** Write the `stockFlatFileTradeQuote` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  stockFlatFileTradeQuoteToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Fetch every stock's 1-minute NBBO quote intervals for one date: one row per minute in which a new quote was reported. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockFlatFileQuoteStream`.
   */
  stockFlatFileQuote(date: string, options?: StockFlatFileQuoteOptions | undefined | null): Promise<Array<IntervalQuoteTick>>
  /** Stream `stock_flat_file_quote` rows into `callback` without materialising the full response in memory. `callback(rows: IntervalQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `stockFlatFileQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockFlatFileQuoteStream(date: string, options: StockFlatFileQuoteOptions | undefined | null, callback: (rows: Array<IntervalQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockFlatFileQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockFlatFileQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `intervalQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockFlatFileQuoteWithColumns(date: string, options?: StockFlatFileQuoteOptions | undefined | null): Promise<IntervalQuoteTickWithColumns>
  /** Write the `stockFlatFileQuote` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  stockFlatFileQuoteToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * List all available option underlying symbols.
   *
   * A symbol can be defined as a unique identifier for a stock / underlying asset. Common terms also include: root, ticker, and underlying. This endpoint returns all traded symbols for options. This endpoint is updated overnight.
   */
  optionListSymbols(options?: OptionListSymbolsOptions | undefined | null): Promise<Array<string>>
  /**
   * List available dates for an option contract by request type.
   *
   * Lists all dates of data that are available for an option with a given symbol, request type, and expiration.
   * This endpoint is updated overnight.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   */
  optionListDates(requestType: string, symbol: string, expiration: string, options?: OptionListDatesOptions | undefined | null): Promise<Array<string>>
  /**
   * List available expiration dates for an option underlying.
   *
   * Lists all dates of expirations that are available for an option with a given symbol.
   * This endpoint is updated overnight.
   */
  optionListExpirations(symbol: string, options?: OptionListExpirationsOptions | undefined | null): Promise<Array<string>>
  /**
   * List available strike prices for an option at a given expiration.
   *
   * Lists all strikes that are available for an option with a given symbol and expiration date.
   * This endpoint is updated overnight.
   */
  optionListStrikes(symbol: string, expiration: string, options?: OptionListStrikesOptions | undefined | null): Promise<Array<string>>
  /**
   * List all option contracts traded or quoted on a given date, optionally filtered to a symbol.
   *
   * Lists all contracts that were traded or quoted on a particular date.
   *
   * If the ``symbol`` parameter is specified, the returned contracts will be filtered to match the symbol.
   * When ``symbol`` is omitted the full universe of contracts for that date is returned.
   * This endpoint is updated real-time.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionListContractsStream`.
   */
  optionListContracts(requestType: string, date: string, options?: OptionListContractsOptions | undefined | null): Promise<Array<OptionContract>>
  /** Stream `option_list_contracts` rows into `callback` without materialising the full response in memory. `callback(rows: OptionContract[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionListContracts` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionListContractsStream(requestType: string, date: string, options: OptionListContractsOptions | undefined | null, callback: (rows: Array<OptionContract>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionListContracts` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionListContracts` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `optionContractToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionListContractsWithColumns(requestType: string, date: string, options?: OptionListContractsOptions | undefined | null): Promise<OptionContractWithColumns>
  /**
   * Get the latest OHLC snapshot for an option contract.
   *
   * - Retrieve a real-time last ohlc of an option contract for the trading day.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `current_day_only`: `false`
   */
  optionSnapshotOHLC(symbol: string, expiration: string, options?: OptionSnapshotOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Run the `optionSnapshotOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotOHLCWithColumns(symbol: string, expiration: string, options?: OptionSnapshotOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Get the latest trade snapshot for an option contract.
   *
   * - Retrieve the real-time last trade of an option contract.
   * - This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `current_day_only`: `false`
   */
  optionSnapshotTrade(symbol: string, expiration: string, options?: OptionSnapshotTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Run the `optionSnapshotTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotTradeWithColumns(symbol: string, expiration: string, options?: OptionSnapshotTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Get the latest NBBO quote snapshot for an option contract.
   *
   * - Retrieve a real-time last NBBO quote of an option contract.
   * - This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `current_day_only`: `false`
   */
  optionSnapshotQuote(symbol: string, expiration: string, options?: OptionSnapshotQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Run the `optionSnapshotQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotQuoteWithColumns(symbol: string, expiration: string, options?: OptionSnapshotQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Get the latest open interest snapshot for an option contract.
   *
   * - Retrieve the last open interest message of an option contract.
   * - Open interest is reported around 06:30 ET every morning by OPRA and reflects the open interest at the end of the previous trading day.
   * - This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `current_day_only`: `false`
   */
  optionSnapshotOpenInterest(symbol: string, expiration: string, options?: OptionSnapshotOpenInterestOptions | undefined | null): Promise<Array<OpenInterestTick>>
  /** Run the `optionSnapshotOpenInterest` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotOpenInterest` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `openInterestTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotOpenInterestWithColumns(symbol: string, expiration: string, options?: OptionSnapshotOpenInterestOptions | undefined | null): Promise<OpenInterestTickWithColumns>
  /**
   * Get the latest market value snapshot for an option contract.
   *
   * * Returns a real-time market value derived from the last NBBO quote of an option contract.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `current_day_only`: `false`
   */
  optionSnapshotMarketValue(symbol: string, expiration: string, options?: OptionSnapshotMarketValueOptions | undefined | null): Promise<Array<MarketValueTick>>
  /** Run the `optionSnapshotMarketValue` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotMarketValue` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `marketValueTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotMarketValueWithColumns(symbol: string, expiration: string, options?: OptionSnapshotMarketValueOptions | undefined | null): Promise<MarketValueTickWithColumns>
  /**
   * Get implied volatility snapshot for an option contract (from ThetaData server).
   *
   * Returns implied volatilies calculated using the national best bid, mid, and ask price
   * of the option respectively. The underlying price represents whatever the last underlying price was at the
   * ``underlying_timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   */
  optionSnapshotGreeksImpliedVolatility(symbol: string, expiration: string, options?: OptionSnapshotGreeksImpliedVolatilityOptions | undefined | null): Promise<Array<IvTick>>
  /** Run the `optionSnapshotGreeksImpliedVolatility` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotGreeksImpliedVolatility` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ivTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotGreeksImpliedVolatilityWithColumns(symbol: string, expiration: string, options?: OptionSnapshotGreeksImpliedVolatilityOptions | undefined | null): Promise<IvTickWithColumns>
  /**
   * Get all Greeks snapshot for an option contract (from ThetaData server).
   *
   * - Retrieve a real-time last greeks calculation for all option contracts that lie on a provided expiration.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   */
  optionSnapshotGreeksAll(symbol: string, expiration: string, options?: OptionSnapshotGreeksAllOptions | undefined | null): Promise<Array<GreeksAllTick>>
  /** Run the `optionSnapshotGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionSnapshotGreeksAllOptions | undefined | null): Promise<GreeksAllTickWithColumns>
  /**
   * Get all binomial Greeks snapshot for an option contract (from ThetaData server).
   *
   * - Retrieve a real-time last greeks calculation for all option contracts that lie on a provided expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   * - `implied_vol_method`: `"own_quote"`
   */
  optionSnapshotBinomialGreeksAll(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksAllOptions | undefined | null): Promise<Array<GreeksAllTick>>
  /** Run the `optionSnapshotBinomialGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotBinomialGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotBinomialGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksAllOptions | undefined | null): Promise<GreeksAllTickWithColumns>
  /**
   * Get first-order Greeks snapshot (delta, theta, rho) for an option contract.
   *
   * - Retrieve a real-time last greeks calculation for all option contracts that lie on a provided expiration.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   */
  optionSnapshotGreeksFirstOrder(symbol: string, expiration: string, options?: OptionSnapshotGreeksFirstOrderOptions | undefined | null): Promise<Array<GreeksFirstOrderTick>>
  /** Run the `optionSnapshotGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotGreeksFirstOrderOptions | undefined | null): Promise<GreeksFirstOrderTickWithColumns>
  /**
   * Get first-order binomial Greeks snapshot (delta, theta, rho) for an option contract.
   *
   * - Retrieve a real-time last greeks calculation for all option contracts that lie on a provided expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   * - `implied_vol_method`: `"own_quote"`
   */
  optionSnapshotBinomialGreeksFirstOrder(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksFirstOrderOptions | undefined | null): Promise<Array<GreeksFirstOrderTick>>
  /** Run the `optionSnapshotBinomialGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotBinomialGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotBinomialGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksFirstOrderOptions | undefined | null): Promise<GreeksFirstOrderTickWithColumns>
  /**
   * Get second-order Greeks snapshot (gamma, vanna, charm) for an option contract.
   *
   * - Retrieve a real-time last second order greeks calculation for all option contracts that lie on a provided expiration.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   */
  optionSnapshotGreeksSecondOrder(symbol: string, expiration: string, options?: OptionSnapshotGreeksSecondOrderOptions | undefined | null): Promise<Array<GreeksSecondOrderTick>>
  /** Run the `optionSnapshotGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotGreeksSecondOrderOptions | undefined | null): Promise<GreeksSecondOrderTickWithColumns>
  /**
   * Get second-order binomial Greeks snapshot (gamma, vanna, charm) for an option contract.
   *
   * - Retrieve a real-time last second order binomial greeks calculation for all option contracts that lie on a provided expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   * - `implied_vol_method`: `"own_quote"`
   */
  optionSnapshotBinomialGreeksSecondOrder(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksSecondOrderOptions | undefined | null): Promise<Array<GreeksSecondOrderTick>>
  /** Run the `optionSnapshotBinomialGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotBinomialGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotBinomialGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksSecondOrderOptions | undefined | null): Promise<GreeksSecondOrderTickWithColumns>
  /**
   * Get third-order Greeks snapshot (speed, color, ultima) for an option contract.
   *
   * - Retrieve a real-time last third order greeks calculation for all option contracts that lie on a provided expiration.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   */
  optionSnapshotGreeksThirdOrder(symbol: string, expiration: string, options?: OptionSnapshotGreeksThirdOrderOptions | undefined | null): Promise<Array<GreeksThirdOrderTick>>
  /** Run the `optionSnapshotGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotGreeksThirdOrderOptions | undefined | null): Promise<GreeksThirdOrderTickWithColumns>
  /**
   * Get third-order binomial Greeks snapshot (speed, color, ultima) for an option contract.
   *
   * - Retrieve a real-time last third order binomial greeks calculation for all option contracts that lie on a provided expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   * - `implied_vol_method`: `"own_quote"`
   */
  optionSnapshotBinomialGreeksThirdOrder(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksThirdOrderOptions | undefined | null): Promise<Array<GreeksThirdOrderTick>>
  /** Run the `optionSnapshotBinomialGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotBinomialGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotBinomialGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksThirdOrderOptions | undefined | null): Promise<GreeksThirdOrderTickWithColumns>
  /**
   * Fetch end-of-day option data for a contract over a date range.
   *
   * - Since OPRA does not provide a national EOD report for options, Theta Data generates a national EOD report at 17:15 ET each day.
   * - ``created`` represents the datetime the report was generated and ``last_trade`` represents the datetime of the last trade.
   * - The quote in the response represents the last NBBO reported by OPRA at the time of report generation.
   * - You can read more about EOD & OHLC data here.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryEODStream`.
   */
  optionHistoryEOD(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `option_history_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionHistoryEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryEODStream(symbol: string, expiration: string, startDate: string, endDate: string, options: OptionHistoryEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryEODWithColumns(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryEodOptions | undefined | null): Promise<EodTickWithColumns>
  /**
   * Fetch intraday OHLC bars for an option contract.
   *
   * - Aggregated OHLC bars that use SIP rules for each bar.
   * - Time timestamp of the bar represents the opening time of the bar. For a trade to be part of the bar:  ``bar timestamp`` <= ``trade time`` < ``bar timestamp + interval``.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryOHLCStream`.
   */
  optionHistoryOHLC(symbol: string, expiration: string, options?: OptionHistoryOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Stream `option_history_ohlc` rows into `callback` without materialising the full response in memory. `callback(rows: OhlcTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryOHLC` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryOHLCStream(symbol: string, expiration: string, options: OptionHistoryOhlcOptions | undefined | null, callback: (rows: Array<OhlcTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryOHLCWithColumns(symbol: string, expiration: string, options?: OptionHistoryOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Fetch all trades for an option contract on a given date.
   *
   * - Returns every trade reported by OPRA.
   * - Trade condition mappings can be found here.
   * - Extended trade conditions are not reported by OPRA for options, so they can be ignored.
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeStream`.
   */
  optionHistoryTrade(symbol: string, expiration: string, options?: OptionHistoryTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Stream `option_history_trade` rows into `callback` without materialising the full response in memory. `callback(rows: TradeTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTrade` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeStream(symbol: string, expiration: string, options: OptionHistoryTradeOptions | undefined | null, callback: (rows: Array<TradeTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Fetch NBBO quotes for an option contract on a given date.
   *
   * - Returns every NBBO quote reported by OPRA.
   * - If the ``interval`` parameter is specified, the quote for each interval represents the last quote at the interval's timestamp.
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryQuoteStream`.
   */
  optionHistoryQuote(symbol: string, expiration: string, options?: OptionHistoryQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Stream `option_history_quote` rows into `callback` without materialising the full response in memory. `callback(rows: QuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryQuoteStream(symbol: string, expiration: string, options: OptionHistoryQuoteOptions | undefined | null, callback: (rows: Array<QuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryQuoteWithColumns(symbol: string, expiration: string, options?: OptionHistoryQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Fetch combined trade + quote ticks for an option contract.
   *
   * - Returns every trade reported by OPRA paired with the last NBBO quote reported by OPRA at the time of trade.
   * - A quote is matched with a trade if its timestamp ``<=`` the trade timestamp.
   * - To match trades with quotes timestamps that are ``<`` the trade timestamp, specify the ``exclusive``parameter to ``true``. After thorough testing, we have determined that using ``exclusive=true`` might yield better results for various applications.
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `exclusive`: `true`
   * - `use_time_based_trade_quote`: `false`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeQuoteStream`.
   */
  optionHistoryTradeQuote(symbol: string, expiration: string, options?: OptionHistoryTradeQuoteOptions | undefined | null): Promise<Array<TradeQuoteTick>>
  /** Stream `option_history_trade_quote` rows into `callback` without materialising the full response in memory. `callback(rows: TradeQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeQuoteStream(symbol: string, expiration: string, options: OptionHistoryTradeQuoteOptions | undefined | null, callback: (rows: Array<TradeQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeQuoteWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeQuoteOptions | undefined | null): Promise<TradeQuoteTickWithColumns>
  /**
   * Fetch open interest history for an option contract.
   *
   * - Open Interest is normally reported once per day by OPRA at approximately 06:30 ET.
   * - A new open interest message might not be sent by OPRA if there is no open interest for the option contract.
   * - The reported open interest represents the open interest at the end of the previous trading day.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryOpenInterestStream`.
   */
  optionHistoryOpenInterest(symbol: string, expiration: string, options?: OptionHistoryOpenInterestOptions | undefined | null): Promise<Array<OpenInterestTick>>
  /** Stream `option_history_open_interest` rows into `callback` without materialising the full response in memory. `callback(rows: OpenInterestTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionHistoryOpenInterest` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryOpenInterestStream(symbol: string, expiration: string, options: OptionHistoryOpenInterestOptions | undefined | null, callback: (rows: Array<OpenInterestTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryOpenInterest` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryOpenInterest` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `openInterestTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryOpenInterestWithColumns(symbol: string, expiration: string, options?: OptionHistoryOpenInterestOptions | undefined | null): Promise<OpenInterestTickWithColumns>
  /**
   * Fetch end-of-day Greeks history for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Uses Theta Data's EOD reports that get generated at 17:15 ET each day. The closing option price and closing underlying price are used for the greeks calculation.
   * - **Any ``expiration=*`` request must be made day by day.**
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `underlyer_use_nbbo`: `false`
   * - `option_use_nbbo`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksEODStream`.
   */
  optionHistoryGreeksEOD(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryGreeksEodOptions | undefined | null): Promise<Array<GreeksEodTick>>
  /** Stream `option_history_greeks_eod` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksEodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionHistoryGreeksEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksEODStream(symbol: string, expiration: string, startDate: string, endDate: string, options: OptionHistoryGreeksEodOptions | undefined | null, callback: (rows: Array<GreeksEodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksEodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksEODWithColumns(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryGreeksEodOptions | undefined | null): Promise<GreeksEodTickWithColumns>
  /**
   * Fetch end-of-day binomial Greeks history for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Uses Theta Data's EOD reports that get generated at 17:15 ET each day. The closing option price and closing underlying price are used for the greeks calculation.
   * - **Any ``expiration=*`` request must be made day by day.**
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `underlyer_use_nbbo`: `false`
   * - `option_use_nbbo`: `true`
   * - `implied_vol_method`: `"own_quote"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialGreeksEODStream`.
   */
  optionHistoryBinomialGreeksEOD(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryBinomialGreeksEodOptions | undefined | null): Promise<Array<GreeksEodTick>>
  /** Stream `option_history_binomial_greeks_eod` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksEodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionHistoryBinomialGreeksEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialGreeksEODStream(symbol: string, expiration: string, startDate: string, endDate: string, options: OptionHistoryBinomialGreeksEodOptions | undefined | null, callback: (rows: Array<GreeksEodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialGreeksEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialGreeksEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksEodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialGreeksEODWithColumns(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryBinomialGreeksEodOptions | undefined | null): Promise<GreeksEodTickWithColumns>
  /**
   * Fetch all Greeks history for an option contract (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksAllStream`.
   */
  optionHistoryGreeksAll(symbol: string, expiration: string, options?: OptionHistoryGreeksAllOptions | undefined | null): Promise<Array<GreeksAllTick>>
  /** Stream `option_history_greeks_all` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksAllTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryGreeksAll` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksAllStream(symbol: string, expiration: string, options: OptionHistoryGreeksAllOptions | undefined | null, callback: (rows: Array<GreeksAllTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionHistoryGreeksAllOptions | undefined | null): Promise<GreeksAllTickWithColumns>
  /**
   * Fetch all binomial Greeks history for an option contract (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `implied_vol_method`: `"own_quote"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialGreeksAllStream`.
   */
  optionHistoryBinomialGreeksAll(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksAllOptions | undefined | null): Promise<Array<GreeksAllTick>>
  /** Stream `option_history_binomial_greeks_all` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksAllTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialGreeksAll` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialGreeksAllStream(symbol: string, expiration: string, options: OptionHistoryBinomialGreeksAllOptions | undefined | null, callback: (rows: Array<GreeksAllTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksAllOptions | undefined | null): Promise<GreeksAllTickWithColumns>
  /**
   * Fetch all Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeGreeksAllStream`.
   */
  optionHistoryTradeGreeksAll(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksAllOptions | undefined | null): Promise<Array<TradeGreeksAllTick>>
  /** Stream `option_history_trade_greeks_all` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksAllTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeGreeksAll` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeGreeksAllStream(symbol: string, expiration: string, options: OptionHistoryTradeGreeksAllOptions | undefined | null, callback: (rows: Array<TradeGreeksAllTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksAllOptions | undefined | null): Promise<TradeGreeksAllTickWithColumns>
  /**
   * Fetch all binomial Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialTradeGreeksAllStream`.
   */
  optionHistoryBinomialTradeGreeksAll(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksAllOptions | undefined | null): Promise<Array<TradeGreeksAllTick>>
  /** Stream `option_history_binomial_trade_greeks_all` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksAllTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialTradeGreeksAll` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialTradeGreeksAllStream(symbol: string, expiration: string, options: OptionHistoryBinomialTradeGreeksAllOptions | undefined | null, callback: (rows: Array<TradeGreeksAllTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialTradeGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialTradeGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialTradeGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksAllOptions | undefined | null): Promise<TradeGreeksAllTickWithColumns>
  /**
   * Fetch first-order Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksFirstOrderStream`.
   */
  optionHistoryGreeksFirstOrder(symbol: string, expiration: string, options?: OptionHistoryGreeksFirstOrderOptions | undefined | null): Promise<Array<GreeksFirstOrderTick>>
  /** Stream `option_history_greeks_first_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksFirstOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryGreeksFirstOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksFirstOrderStream(symbol: string, expiration: string, options: OptionHistoryGreeksFirstOrderOptions | undefined | null, callback: (rows: Array<GreeksFirstOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryGreeksFirstOrderOptions | undefined | null): Promise<GreeksFirstOrderTickWithColumns>
  /**
   * Fetch first-order binomial Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `implied_vol_method`: `"own_quote"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialGreeksFirstOrderStream`.
   */
  optionHistoryBinomialGreeksFirstOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksFirstOrderOptions | undefined | null): Promise<Array<GreeksFirstOrderTick>>
  /** Stream `option_history_binomial_greeks_first_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksFirstOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialGreeksFirstOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialGreeksFirstOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialGreeksFirstOrderOptions | undefined | null, callback: (rows: Array<GreeksFirstOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksFirstOrderOptions | undefined | null): Promise<GreeksFirstOrderTickWithColumns>
  /**
   * Fetch first-order Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeGreeksFirstOrderStream`.
   */
  optionHistoryTradeGreeksFirstOrder(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksFirstOrderOptions | undefined | null): Promise<Array<TradeGreeksFirstOrderTick>>
  /** Stream `option_history_trade_greeks_first_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksFirstOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeGreeksFirstOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeGreeksFirstOrderStream(symbol: string, expiration: string, options: OptionHistoryTradeGreeksFirstOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksFirstOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksFirstOrderOptions | undefined | null): Promise<TradeGreeksFirstOrderTickWithColumns>
  /**
   * Fetch first-order binomial Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialTradeGreeksFirstOrderStream`.
   */
  optionHistoryBinomialTradeGreeksFirstOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksFirstOrderOptions | undefined | null): Promise<Array<TradeGreeksFirstOrderTick>>
  /** Stream `option_history_binomial_trade_greeks_first_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksFirstOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialTradeGreeksFirstOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialTradeGreeksFirstOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialTradeGreeksFirstOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksFirstOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialTradeGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialTradeGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialTradeGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksFirstOrderOptions | undefined | null): Promise<TradeGreeksFirstOrderTickWithColumns>
  /**
   * Fetch second-order Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksSecondOrderStream`.
   */
  optionHistoryGreeksSecondOrder(symbol: string, expiration: string, options?: OptionHistoryGreeksSecondOrderOptions | undefined | null): Promise<Array<GreeksSecondOrderTick>>
  /** Stream `option_history_greeks_second_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksSecondOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryGreeksSecondOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksSecondOrderStream(symbol: string, expiration: string, options: OptionHistoryGreeksSecondOrderOptions | undefined | null, callback: (rows: Array<GreeksSecondOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryGreeksSecondOrderOptions | undefined | null): Promise<GreeksSecondOrderTickWithColumns>
  /**
   * Fetch second-order binomial Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `implied_vol_method`: `"own_quote"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialGreeksSecondOrderStream`.
   */
  optionHistoryBinomialGreeksSecondOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksSecondOrderOptions | undefined | null): Promise<Array<GreeksSecondOrderTick>>
  /** Stream `option_history_binomial_greeks_second_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksSecondOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialGreeksSecondOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialGreeksSecondOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialGreeksSecondOrderOptions | undefined | null, callback: (rows: Array<GreeksSecondOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksSecondOrderOptions | undefined | null): Promise<GreeksSecondOrderTickWithColumns>
  /**
   * Fetch second-order Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeGreeksSecondOrderStream`.
   */
  optionHistoryTradeGreeksSecondOrder(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksSecondOrderOptions | undefined | null): Promise<Array<TradeGreeksSecondOrderTick>>
  /** Stream `option_history_trade_greeks_second_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksSecondOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeGreeksSecondOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeGreeksSecondOrderStream(symbol: string, expiration: string, options: OptionHistoryTradeGreeksSecondOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksSecondOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksSecondOrderOptions | undefined | null): Promise<TradeGreeksSecondOrderTickWithColumns>
  /**
   * Fetch second-order binomial Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialTradeGreeksSecondOrderStream`.
   */
  optionHistoryBinomialTradeGreeksSecondOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksSecondOrderOptions | undefined | null): Promise<Array<TradeGreeksSecondOrderTick>>
  /** Stream `option_history_binomial_trade_greeks_second_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksSecondOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialTradeGreeksSecondOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialTradeGreeksSecondOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialTradeGreeksSecondOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksSecondOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialTradeGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialTradeGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialTradeGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksSecondOrderOptions | undefined | null): Promise<TradeGreeksSecondOrderTickWithColumns>
  /**
   * Fetch third-order Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksThirdOrderStream`.
   */
  optionHistoryGreeksThirdOrder(symbol: string, expiration: string, options?: OptionHistoryGreeksThirdOrderOptions | undefined | null): Promise<Array<GreeksThirdOrderTick>>
  /** Stream `option_history_greeks_third_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksThirdOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryGreeksThirdOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksThirdOrderStream(symbol: string, expiration: string, options: OptionHistoryGreeksThirdOrderOptions | undefined | null, callback: (rows: Array<GreeksThirdOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryGreeksThirdOrderOptions | undefined | null): Promise<GreeksThirdOrderTickWithColumns>
  /**
   * Fetch third-order binomial Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `implied_vol_method`: `"own_quote"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialGreeksThirdOrderStream`.
   */
  optionHistoryBinomialGreeksThirdOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksThirdOrderOptions | undefined | null): Promise<Array<GreeksThirdOrderTick>>
  /** Stream `option_history_binomial_greeks_third_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksThirdOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialGreeksThirdOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialGreeksThirdOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialGreeksThirdOrderOptions | undefined | null, callback: (rows: Array<GreeksThirdOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksThirdOrderOptions | undefined | null): Promise<GreeksThirdOrderTickWithColumns>
  /**
   * Fetch third-order Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeGreeksThirdOrderStream`.
   */
  optionHistoryTradeGreeksThirdOrder(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksThirdOrderOptions | undefined | null): Promise<Array<TradeGreeksThirdOrderTick>>
  /** Stream `option_history_trade_greeks_third_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksThirdOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeGreeksThirdOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeGreeksThirdOrderStream(symbol: string, expiration: string, options: OptionHistoryTradeGreeksThirdOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksThirdOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksThirdOrderOptions | undefined | null): Promise<TradeGreeksThirdOrderTickWithColumns>
  /**
   * Fetch third-order binomial Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialTradeGreeksThirdOrderStream`.
   */
  optionHistoryBinomialTradeGreeksThirdOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksThirdOrderOptions | undefined | null): Promise<Array<TradeGreeksThirdOrderTick>>
  /** Stream `option_history_binomial_trade_greeks_third_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksThirdOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialTradeGreeksThirdOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialTradeGreeksThirdOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialTradeGreeksThirdOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksThirdOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialTradeGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialTradeGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialTradeGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksThirdOrderOptions | undefined | null): Promise<TradeGreeksThirdOrderTickWithColumns>
  /**
   * Fetch implied volatility history (intraday, sampled by interval).
   *
   * - Returns implied volatilies calculated using the national best bid, mid, and ask price of the option respectively.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksImpliedVolatilityStream`.
   */
  optionHistoryGreeksImpliedVolatility(symbol: string, expiration: string, options?: OptionHistoryGreeksImpliedVolatilityOptions | undefined | null): Promise<Array<IvTick>>
  /** Stream `option_history_greeks_implied_volatility` rows into `callback` without materialising the full response in memory. `callback(rows: IvTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryGreeksImpliedVolatility` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksImpliedVolatilityStream(symbol: string, expiration: string, options: OptionHistoryGreeksImpliedVolatilityOptions | undefined | null, callback: (rows: Array<IvTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksImpliedVolatility` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksImpliedVolatility` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ivTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksImpliedVolatilityWithColumns(symbol: string, expiration: string, options?: OptionHistoryGreeksImpliedVolatilityOptions | undefined | null): Promise<IvTickWithColumns>
  /**
   * Fetch implied volatility on each trade for an option contract.
   *
   * - Returns implied volatilies calculated using the trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeGreeksImpliedVolatilityStream`.
   */
  optionHistoryTradeGreeksImpliedVolatility(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksImpliedVolatilityOptions | undefined | null): Promise<Array<TradeGreeksImpliedVolatilityTick>>
  /** Stream `option_history_trade_greeks_implied_volatility` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksImpliedVolatilityTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeGreeksImpliedVolatility` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeGreeksImpliedVolatilityStream(symbol: string, expiration: string, options: OptionHistoryTradeGreeksImpliedVolatilityOptions | undefined | null, callback: (rows: Array<TradeGreeksImpliedVolatilityTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeGreeksImpliedVolatility` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeGreeksImpliedVolatility` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksImpliedVolatilityTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeGreeksImpliedVolatilityWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksImpliedVolatilityOptions | undefined | null): Promise<TradeGreeksImpliedVolatilityTickWithColumns>
  /**
   * Fetch the trade at a specific time of day across a date range for an option.
   *
   * - Returns the last trade reported by OPRA at a specified millisecond of the day.
   * - Trade condition mappings can be found here.
   * - Extended trade conditions are not reported by OPRA for options, so they can be ignored.
   * - The ``time_of_day``parameter represents the 00:00:00.000 ET that the trade should be provided for.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionAtTimeTradeStream`.
   */
  optionAtTimeTrade(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options?: OptionAtTimeTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Stream `option_at_time_trade` rows into `callback` without materialising the full response in memory. `callback(rows: TradeTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionAtTimeTrade` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionAtTimeTradeStream(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options: OptionAtTimeTradeOptions | undefined | null, callback: (rows: Array<TradeTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionAtTimeTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionAtTimeTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionAtTimeTradeWithColumns(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options?: OptionAtTimeTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Fetch the quote at a specific time of day across a date range for an option.
   *
   * - Returns the last NBBO quote reported by OPRA at a specified millisecond of the day.
   * - The ``time_of_day``parameter represents the 00:00:00.000 ET that the quote should be provided for.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionAtTimeQuoteStream`.
   */
  optionAtTimeQuote(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options?: OptionAtTimeQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Stream `option_at_time_quote` rows into `callback` without materialising the full response in memory. `callback(rows: QuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionAtTimeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionAtTimeQuoteStream(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options: OptionAtTimeQuoteOptions | undefined | null, callback: (rows: Array<QuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionAtTimeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionAtTimeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionAtTimeQuoteWithColumns(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options?: OptionAtTimeQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Fetch the end-of-day report of every option contract for one date. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionFlatFileEODStream`.
   */
  optionFlatFileEOD(date: string, options?: OptionFlatFileEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `option_flat_file_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionFlatFileEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionFlatFileEODStream(date: string, options: OptionFlatFileEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionFlatFileEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionFlatFileEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionFlatFileEODWithColumns(date: string, options?: OptionFlatFileEodOptions | undefined | null): Promise<EodTickWithColumns>
  /** Write the `optionFlatFileEOD` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  optionFlatFileEODToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Fetch every option trade of one date, each paired with the NBBO quote at the time of the trade. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionFlatFileTradeQuoteStream`.
   */
  optionFlatFileTradeQuote(date: string, options?: OptionFlatFileTradeQuoteOptions | undefined | null): Promise<Array<TradeQuoteTick>>
  /** Stream `option_flat_file_trade_quote` rows into `callback` without materialising the full response in memory. `callback(rows: TradeQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionFlatFileTradeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionFlatFileTradeQuoteStream(date: string, options: OptionFlatFileTradeQuoteOptions | undefined | null, callback: (rows: Array<TradeQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionFlatFileTradeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionFlatFileTradeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionFlatFileTradeQuoteWithColumns(date: string, options?: OptionFlatFileTradeQuoteOptions | undefined | null): Promise<TradeQuoteTickWithColumns>
  /** Write the `optionFlatFileTradeQuote` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  optionFlatFileTradeQuoteToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Fetch the open interest of every option contract for one date. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionFlatFileOpenInterestStream`.
   */
  optionFlatFileOpenInterest(date: string, options?: OptionFlatFileOpenInterestOptions | undefined | null): Promise<Array<OpenInterestTick>>
  /** Stream `option_flat_file_open_interest` rows into `callback` without materialising the full response in memory. `callback(rows: OpenInterestTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionFlatFileOpenInterest` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionFlatFileOpenInterestStream(date: string, options: OptionFlatFileOpenInterestOptions | undefined | null, callback: (rows: Array<OpenInterestTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionFlatFileOpenInterest` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionFlatFileOpenInterest` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `openInterestTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionFlatFileOpenInterestWithColumns(date: string, options?: OptionFlatFileOpenInterestOptions | undefined | null): Promise<OpenInterestTickWithColumns>
  /** Write the `optionFlatFileOpenInterest` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  optionFlatFileOpenInterestToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Fetch every option contract's 1-minute NBBO quote intervals for one date: one row per minute in which a new quote was reported. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionFlatFileQuoteStream`.
   */
  optionFlatFileQuote(date: string, options?: OptionFlatFileQuoteOptions | undefined | null): Promise<Array<IntervalQuoteTick>>
  /** Stream `option_flat_file_quote` rows into `callback` without materialising the full response in memory. `callback(rows: IntervalQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionFlatFileQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionFlatFileQuoteStream(date: string, options: OptionFlatFileQuoteOptions | undefined | null, callback: (rows: Array<IntervalQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionFlatFileQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionFlatFileQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `intervalQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionFlatFileQuoteWithColumns(date: string, options?: OptionFlatFileQuoteOptions | undefined | null): Promise<IntervalQuoteTickWithColumns>
  /** Write the `optionFlatFileQuote` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  optionFlatFileQuoteToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * List all available index symbols.
   *
   * A symbol can be defined as a unique identifier for a stock / underlying asset. Common terms also include: root, ticker, and underlying. This endpoint returns all traded index symbols. This endpoint is updated overnight.
   */
  indexListSymbols(options?: IndexListSymbolsOptions | undefined | null): Promise<Array<string>>
  /**
   * List available dates for an index symbol.
   *
   * Lists all dates of data that are available for a index with a given request type and symbol. This endpoint is updated overnight.
   */
  indexListDates(symbol: string, options?: IndexListDatesOptions | undefined | null): Promise<Array<string>>
  /**
   * Get the latest OHLC snapshot for one or more indices.
   *
   * - Retrieves the real-time current day OHLC.
   * - Exchanges typically generate a price report every second for popular indices like SPX.
   *
   * Defaults (upstream):
   * - `current_day_only`: `false`
   */
  indexSnapshotOHLC(symbols: string | Array<string>, options?: IndexSnapshotOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Run the `indexSnapshotOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexSnapshotOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexSnapshotOHLCWithColumns(symbols: string | Array<string>, options?: IndexSnapshotOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Get the latest price snapshot for one or more indices.
   *
   * - Retrieves a real-time last index price.
   * - Exchanges typically generate a price report every second for popular indices like SPX.
   *
   * Defaults (upstream):
   * - `current_day_only`: `false`
   */
  indexSnapshotPrice(symbols: string | Array<string>, options?: IndexSnapshotPriceOptions | undefined | null): Promise<Array<PriceTick>>
  /** Run the `indexSnapshotPrice` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexSnapshotPrice` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `priceTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexSnapshotPriceWithColumns(symbols: string | Array<string>, options?: IndexSnapshotPriceOptions | undefined | null): Promise<PriceTickWithColumns>
  /**
   * Get the latest market value snapshot for one or more indices.
   *
   * - Retrieves a real-time last index market value.
   * - Exchanges typically generate a price report every second for popular indices like SPX.
   *
   * Defaults (upstream):
   * - `current_day_only`: `false`
   */
  indexSnapshotMarketValue(symbols: string | Array<string>, options?: IndexSnapshotMarketValueOptions | undefined | null): Promise<Array<MarketValueTick>>
  /** Run the `indexSnapshotMarketValue` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexSnapshotMarketValue` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `marketValueTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexSnapshotMarketValueWithColumns(symbols: string | Array<string>, options?: IndexSnapshotMarketValueOptions | undefined | null): Promise<MarketValueTickWithColumns>
  /**
   * Fetch end-of-day index data for a date range.
   *
   * - Since the indices feeds do not provide a national EOD report, Theta Data generates a national EOD report at 17:15 each day.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `indexHistoryEODStream`.
   */
  indexHistoryEOD(symbol: string, startDate: string, endDate: string, options?: IndexHistoryEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `index_history_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `indexHistoryEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  indexHistoryEODStream(symbol: string, startDate: string, endDate: string, options: IndexHistoryEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `indexHistoryEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexHistoryEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexHistoryEODWithColumns(symbol: string, startDate: string, endDate: string, options?: IndexHistoryEodOptions | undefined | null): Promise<EodTickWithColumns>
  /**
   * Fetch intraday OHLC bars for an index.
   *
   * - Aggregated OHLC bars that use SIP rules for each bar.
   * - Time timestamp of the bar represents the opening time of the bar. For a trade to be part of the bar:  ``bar timestamp`` <= ``trade time`` < ``bar timestamp + interval``.
   * - Exchanges typically generate a price report every second for popular indices like SPX.
   *
   * Defaults (upstream):
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `indexHistoryOHLCStream`.
   */
  indexHistoryOHLC(symbol: string, startDate: string, endDate: string, options?: IndexHistoryOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Stream `index_history_ohlc` rows into `callback` without materialising the full response in memory. `callback(rows: OhlcTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `indexHistoryOHLC` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  indexHistoryOHLCStream(symbol: string, startDate: string, endDate: string, options: IndexHistoryOhlcOptions | undefined | null, callback: (rows: Array<OhlcTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `indexHistoryOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexHistoryOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexHistoryOHLCWithColumns(symbol: string, startDate: string, endDate: string, options?: IndexHistoryOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Fetch intraday price history for an index.
   *
   * - Retrieves historical indices price reports. Exchanges typically generate a price report every second for popular indices like SPX.
   * - When the ``interval`` parameter is specified, the returned data represents the price at the exact time of each timestamp. If the timestamp in the response is 10:30:00, the price field represents the price at that exact time of the day.
   * - A price update from the exchange is omitted if the price remained the same from the previous update.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `indexHistoryPriceStream`.
   */
  indexHistoryPrice(symbol: string, options?: IndexHistoryPriceOptions | undefined | null): Promise<Array<PriceTick>>
  /** Stream `index_history_price` rows into `callback` without materialising the full response in memory. `callback(rows: PriceTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `indexHistoryPrice` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  indexHistoryPriceStream(symbol: string, options: IndexHistoryPriceOptions | undefined | null, callback: (rows: Array<PriceTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `indexHistoryPrice` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexHistoryPrice` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `priceTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexHistoryPriceWithColumns(symbol: string, options?: IndexHistoryPriceOptions | undefined | null): Promise<PriceTickWithColumns>
  /**
   * Fetch the index price at a specific time of day across a date range.
   *
   * - Retrieves historical indices price reports. Exchanges typically generate a price report every second for popular indices like SPX.
   * - The ``time_of_day`` parameter represents the 00:00:00.000 ET that the price should be provided for.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `indexAtTimePriceStream`.
   */
  indexAtTimePrice(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: IndexAtTimePriceOptions | undefined | null): Promise<Array<IndexPriceAtTimeTick>>
  /** Stream `index_at_time_price` rows into `callback` without materialising the full response in memory. `callback(rows: IndexPriceAtTimeTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `indexAtTimePrice` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  indexAtTimePriceStream(symbol: string, startDate: string, endDate: string, timeOfDay: string, options: IndexAtTimePriceOptions | undefined | null, callback: (rows: Array<IndexPriceAtTimeTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `indexAtTimePrice` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexAtTimePrice` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `indexPriceAtTimeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexAtTimePriceWithColumns(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: IndexAtTimePriceOptions | undefined | null): Promise<IndexPriceAtTimeTickWithColumns>
  /**
   * Fetch the end-of-day report of every index for one date. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `indexFlatFileEODStream`.
   */
  indexFlatFileEOD(date: string, options?: IndexFlatFileEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `index_flat_file_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `indexFlatFileEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  indexFlatFileEODStream(date: string, options: IndexFlatFileEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `indexFlatFileEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexFlatFileEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexFlatFileEODWithColumns(date: string, options?: IndexFlatFileEodOptions | undefined | null): Promise<EodTickWithColumns>
  /** Write the `indexFlatFileEOD` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  indexFlatFileEODToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Check whether the market is open today.
   *
   * - Retrieves current day equity market schedule
   * - *On days when the market closes early at 1:00 PM ET; eligible options will trade until 1:15 PM.
   * - **Some NYSE exchanges will continue late trading until 5:00 PM ET on early close days.
   */
  calendarOpenToday(options?: CalendarOpenTodayOptions | undefined | null): Promise<Array<CalendarDay>>
  /** Run the `calendarOpenToday` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `calendarOpenToday` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `calendarDayToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  calendarOpenTodayWithColumns(options?: CalendarOpenTodayOptions | undefined | null): Promise<CalendarDayWithColumns>
  /**
   * Get calendar information for a specific date.
   *
   * - Retrieves equity market schedule for a given date
   * - Note: Holiday data is available 01/01/2012 through the end of the calendar year that immediately follows the current year
   * - *On days when the market closes early at 1:00 PM ET; eligible options will trade until 1:15 PM.
   * - **Some NYSE exchanges will continue late trading until 5:00 PM ET on early close days.
   */
  calendarOnDate(date: string, options?: CalendarOnDateOptions | undefined | null): Promise<Array<CalendarDay>>
  /** Run the `calendarOnDate` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `calendarOnDate` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `calendarDayToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  calendarOnDateWithColumns(date: string, options?: CalendarOnDateOptions | undefined | null): Promise<CalendarDayWithColumns>
  /**
   * Get equity market holidays and early-close days for a year (vendor `year_holidays` endpoint: only non-standard days, not every trading day).
   *
   * - Retrieves equity market holidays for a given year
   * - Note: Holiday data is available 01/01/2012 through the end of the calendar year that immediately follows the current year
   * - *On days when the market closes early at 1:00 PM ET; eligible options will trade until 1:15 PM.
   * - **Some NYSE exchanges will continue late trading until 5:00 PM ET on early close days.
   */
  calendarYear(year: string, options?: CalendarYearOptions | undefined | null): Promise<Array<CalendarDay>>
  /** Run the `calendarYear` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `calendarYear` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `calendarDayToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  calendarYearWithColumns(year: string, options?: CalendarYearOptions | undefined | null): Promise<CalendarDayWithColumns>
  /**
   * Fetch end-of-day interest rate history.
   *
   * - Returns the interest rate reported. Depending on the rate, reports can occur in the morning or the afternoon.
   * - Valid `symbol` values per upstream `RateType` enum:
   *   `SOFR`, `TREASURY_M1`, `TREASURY_M3`, `TREASURY_M6`,
   *   `TREASURY_Y1`, `TREASURY_Y2`, `TREASURY_Y3`, `TREASURY_Y5`,
   *   `TREASURY_Y7`, `TREASURY_Y10`, `TREASURY_Y20`, `TREASURY_Y30`.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `interestRateHistoryEODStream`.
   */
  interestRateHistoryEOD(symbol: string, startDate: string, endDate: string, options?: InterestRateHistoryEodOptions | undefined | null): Promise<Array<InterestRateTick>>
  /** Stream `interest_rate_history_eod` rows into `callback` without materialising the full response in memory. `callback(rows: InterestRateTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `interestRateHistoryEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  interestRateHistoryEODStream(symbol: string, startDate: string, endDate: string, options: InterestRateHistoryEodOptions | undefined | null, callback: (rows: Array<InterestRateTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `interestRateHistoryEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `interestRateHistoryEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `interestRateTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  interestRateHistoryEODWithColumns(symbol: string, startDate: string, endDate: string, options?: InterestRateHistoryEodOptions | undefined | null): Promise<InterestRateTickWithColumns>
  /**
   * Fetch the dividend events of a symbol across a date range.
   *
   * - Returns the dividend events for a symbol with an ex-date between the specified dates (inclusive).
   * - One row per payment, not per tax-character component, so summing `amount` over a period gives that period's total. Where the source published a payment only as its parts, those parts are returned instead and flagged with `is_component`; a payment is never returned both ways.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `corporateActionDividendStream`.
   */
  corporateActionDividend(symbol: string, startDate: string, endDate: string, options?: CorporateActionDividendOptions | undefined | null): Promise<Array<Dividend>>
  /** Stream `corporate_action_dividend` rows into `callback` without materialising the full response in memory. `callback(rows: Dividend[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `corporateActionDividend` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  corporateActionDividendStream(symbol: string, startDate: string, endDate: string, options: CorporateActionDividendOptions | undefined | null, callback: (rows: Array<Dividend>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `corporateActionDividend` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `corporateActionDividend` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `dividendToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  corporateActionDividendWithColumns(symbol: string, startDate: string, endDate: string, options?: CorporateActionDividendOptions | undefined | null): Promise<DividendWithColumns>
  /**
   * Fetch the split events of a symbol across a date range.
   *
   * - Returns the split events for a symbol with an effective date between the specified dates (inclusive). One row per split event.
   * - A 4-for-1 forward split reports `before_shares` 1, `after_shares` 4, `split_ratio` 0.25 and `event_code` SD. A 1-for-10 reverse split reports `before_shares` 10, `after_shares` 1, `split_ratio` 10 and `event_code` CONSD.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `corporateActionSplitStream`.
   */
  corporateActionSplit(symbol: string, startDate: string, endDate: string, options?: CorporateActionSplitOptions | undefined | null): Promise<Array<Split>>
  /** Stream `corporate_action_split` rows into `callback` without materialising the full response in memory. `callback(rows: Split[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `corporateActionSplit` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  corporateActionSplitStream(symbol: string, startDate: string, endDate: string, options: CorporateActionSplitOptions | undefined | null, callback: (rows: Array<Split>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `corporateActionSplit` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `corporateActionSplit` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `splitToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  corporateActionSplitWithColumns(symbol: string, startDate: string, endDate: string, options?: CorporateActionSplitOptions | undefined | null): Promise<SplitWithColumns>
}

/**
 * User-facing market-data sub-namespace returned by the
 * `client.marketData` getter.
 *
 * A lightweight handle that shares the underlying client connection;
 * constructing it performs no auth round-trip and mutates no streaming
 * state. Every market-data endpoint method is generated onto this view
 * from a single declarative surface definition, so the surface stays a
 * single generated source of truth.
 */
export declare class MarketDataView {
  /**
   * List all available stock ticker symbols.
   *
   * A symbol can be defined as a unique identifier for a stock / underlying asset. Common terms also include: root, ticker, and underlying. This endpoint returns all traded symbols for stocks. This endpoint is updated overnight.
   */
  stockListSymbols(options?: StockListSymbolsOptions | undefined | null): Promise<Array<string>>
  /**
   * List available dates for a stock by request type (EOD, TRADE, QUOTE, etc.).
   *
   * Lists all dates of data that are available for a stock with a given request type and symbol. This endpoint is updated overnight.
   */
  stockListDates(requestType: string, symbol: string, options?: StockListDatesOptions | undefined | null): Promise<Array<string>>
  /**
   * Get the latest OHLC snapshot for one or more stocks.
   *
   * Provides a real-time Open, High, Low, Close for the current day.
   * * Returns a real-time session OHLC from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * * Returns a 15-minute delayed session OHLC from the UTP & CTA feeds if the account has the stocks value subscription.
   * * Theta Data resets its snapshot cache at midnight ET every day. This endpoint may not work on a weekend where there were no eligible messages sent over exchange feeds. We recommend using historic requests during the weekend.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   * - `current_day_only`: `false`
   */
  stockSnapshotOHLC(symbols: string | Array<string>, options?: StockSnapshotOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Run the `stockSnapshotOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockSnapshotOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockSnapshotOHLCWithColumns(symbols: string | Array<string>, options?: StockSnapshotOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Get the latest trade snapshot for one or more stocks.
   *
   * Returns a real-time last trade from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   *
   * - Theta Data resets its snapshot cache at midnight ET every day. This endpoint may not work on a weekend where there were no eligible messages sent over exchange feeds. We recommend using historic requests during the weekend.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   * - `current_day_only`: `false`
   */
  stockSnapshotTrade(symbols: string | Array<string>, options?: StockSnapshotTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Run the `stockSnapshotTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockSnapshotTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockSnapshotTradeWithColumns(symbols: string | Array<string>, options?: StockSnapshotTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Get the latest NBBO quote snapshot for one or more stocks.
   *
   * * Returns a real-time last BBO quote from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * * Returns a 15-minute delayed NBBO quote from the UTP & CTA feeds account has the stocks value subscription subscription.
   * - Theta Data resets its snapshot cache at midnight ET every day. This endpoint may not work on a weekend where there were no eligible messages sent over exchange feeds. We recommend using historic requests during the weekend.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   * - `current_day_only`: `false`
   */
  stockSnapshotQuote(symbols: string | Array<string>, options?: StockSnapshotQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Run the `stockSnapshotQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockSnapshotQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockSnapshotQuoteWithColumns(symbols: string | Array<string>, options?: StockSnapshotQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Get the latest market value snapshot for one or more stocks.
   *
   * * Returns a real-time market value derived from the last BBO quote from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * * Returns a 15-minute delayed market value derived from an NBBO quote from the UTP & CTA feeds if the account has the stocks value subscription subscription.
   * - Theta Data resets its snapshot cache at midnight ET every day. This endpoint may not work on a weekend where there were no eligible messages sent over exchange feeds. We recommend using historic requests during the weekend.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   * - `current_day_only`: `false`
   */
  stockSnapshotMarketValue(symbols: string | Array<string>, options?: StockSnapshotMarketValueOptions | undefined | null): Promise<Array<MarketValueTick>>
  /** Run the `stockSnapshotMarketValue` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockSnapshotMarketValue` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `marketValueTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockSnapshotMarketValueWithColumns(symbols: string | Array<string>, options?: StockSnapshotMarketValueOptions | undefined | null): Promise<MarketValueTickWithColumns>
  /**
   * Fetch end-of-day stock data for a date range. Returns OHLCV + bid/ask per trading day.
   *
   * Since the equity SIPs only generate a partial EOD report, Theta Data generates a national EOD report at 17:15 ET each day. ``created`` represents the datetime the report was generated and ``last_trade`` represents the datetime of the last trade. The quote in the response represents the last NBBO reported by CTA or UTP at the time of report generation. You can read more about EOD & OHLC data here. Theta Data plans to avail SIP EOD reports in the near future.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockHistoryEODStream`.
   */
  stockHistoryEOD(symbol: string, startDate: string, endDate: string, options?: StockHistoryEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `stock_history_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `stockHistoryEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockHistoryEODStream(symbol: string, startDate: string, endDate: string, options: StockHistoryEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockHistoryEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockHistoryEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockHistoryEODWithColumns(symbol: string, startDate: string, endDate: string, options?: StockHistoryEodOptions | undefined | null): Promise<EodTickWithColumns>
  /**
   * Fetch intraday OHLC bars for a stock on a single date.
   *
   * - Aggregated OHLC bars that use SIP rules for each bar. Time timestamp of the bar represents the opening time of the bar. For a trade to be part of the bar:  ``bar time`` <= ``trade time`` < ``bar timestamp + ivl``, where ivl is the specified interval size in milliseconds.
   * - Set the ``venue`` parameter to ``nqb`` to access current-day real-time historic data from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `venue`: `"nqb"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockHistoryOHLCStream`.
   */
  stockHistoryOHLC(symbol: string, options?: StockHistoryOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Stream `stock_history_ohlc` rows into `callback` without materialising the full response in memory. `callback(rows: OhlcTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockHistoryOHLC` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockHistoryOHLCStream(symbol: string, options: StockHistoryOhlcOptions | undefined | null, callback: (rows: Array<OhlcTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockHistoryOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockHistoryOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockHistoryOHLCWithColumns(symbol: string, options?: StockHistoryOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Fetch all trades for a stock on a given date.
   *
   * Returns every trade reported by UTP & CTA. Set the ``venue`` parameter to ``nqb`` to access current-day real-time historic data from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `venue`: `"nqb"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockHistoryTradeStream`.
   */
  stockHistoryTrade(symbol: string, options?: StockHistoryTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Stream `stock_history_trade` rows into `callback` without materialising the full response in memory. `callback(rows: TradeTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockHistoryTrade` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockHistoryTradeStream(symbol: string, options: StockHistoryTradeOptions | undefined | null, callback: (rows: Array<TradeTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockHistoryTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockHistoryTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockHistoryTradeWithColumns(symbol: string, options?: StockHistoryTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Fetch NBBO quotes for a stock on a given date at a given interval.
   *
   * - Returns every NBBO quote reported by UTP and CTA.
   * - If the ``interval`` parameter is specified, the quote for each interval represents the last quote prior to the interval's timestamp.
   * - Set the ``venue`` parameter to ``nqb`` to access current-day real-time historic data from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `venue`: `"nqb"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockHistoryQuoteStream`.
   */
  stockHistoryQuote(symbol: string, options?: StockHistoryQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Stream `stock_history_quote` rows into `callback` without materialising the full response in memory. `callback(rows: QuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockHistoryQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockHistoryQuoteStream(symbol: string, options: StockHistoryQuoteOptions | undefined | null, callback: (rows: Array<QuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockHistoryQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockHistoryQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockHistoryQuoteWithColumns(symbol: string, options?: StockHistoryQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Fetch combined trade + quote ticks for a stock on a given date.
   *
   * Returns every trade reported by UTP & CTA paired with the last BBO quote reported by UTP or CTA at the time of trade. A quote is matched with a trade if its timestamp ``<=`` the trade timestamp. If you prefer to match quotes with timestamps that are ``<`` the trade timestamp, specify the ``exclusive`` parameter to ``true``. Set the ``venue`` parameter to ``nqb`` to access current-day real-time historic data from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `exclusive`: `true`
   * - `venue`: `"nqb"`
   * - `use_time_based_trade_quote`: `false`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockHistoryTradeQuoteStream`.
   */
  stockHistoryTradeQuote(symbol: string, options?: StockHistoryTradeQuoteOptions | undefined | null): Promise<Array<TradeQuoteTick>>
  /** Stream `stock_history_trade_quote` rows into `callback` without materialising the full response in memory. `callback(rows: TradeQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockHistoryTradeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockHistoryTradeQuoteStream(symbol: string, options: StockHistoryTradeQuoteOptions | undefined | null, callback: (rows: Array<TradeQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockHistoryTradeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockHistoryTradeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockHistoryTradeQuoteWithColumns(symbol: string, options?: StockHistoryTradeQuoteOptions | undefined | null): Promise<TradeQuoteTickWithColumns>
  /**
   * Fetch the trade at a specific time of day across a date range.
   *
   * #### Real-time request:
   * - Returns a real-time session from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   * - Returns a 15-minute delayed session from the UTP & CTA feeds account has the stocks value subscription subscription.
   *
   * #### Historical request:
   * Returns the last trade reported by UTP & CTA feeds at a specified millisecond of the day.
   * Trade condition mappings can be found here.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockAtTimeTradeStream`.
   */
  stockAtTimeTrade(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: StockAtTimeTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Stream `stock_at_time_trade` rows into `callback` without materialising the full response in memory. `callback(rows: TradeTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockAtTimeTrade` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockAtTimeTradeStream(symbol: string, startDate: string, endDate: string, timeOfDay: string, options: StockAtTimeTradeOptions | undefined | null, callback: (rows: Array<TradeTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockAtTimeTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockAtTimeTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockAtTimeTradeWithColumns(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: StockAtTimeTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Fetch the quote at a specific time of day across a date range.
   *
   * #### Real-time request:
   *   - Subscription tier standard or higher will default to NQB.
   *   - Real-time last BBO quote at-time_of_day-time from the Nasdaq Basic feed if the account has a stocks standard or pro subscription.
   *   - 15-minute delayed NBBO quote at-time_of_day-time from the UTP & CTA feeds account has the stocks value subscription subscription.
   *
   * #### Historical request:
   *   Returns the last NBBO quote reported by UTP & CTA feeds at a specified millisecond of the day.
   *
   * Defaults (upstream):
   * - `venue`: `"nqb"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockAtTimeQuoteStream`.
   */
  stockAtTimeQuote(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: StockAtTimeQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Stream `stock_at_time_quote` rows into `callback` without materialising the full response in memory. `callback(rows: QuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `stockAtTimeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockAtTimeQuoteStream(symbol: string, startDate: string, endDate: string, timeOfDay: string, options: StockAtTimeQuoteOptions | undefined | null, callback: (rows: Array<QuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockAtTimeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockAtTimeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockAtTimeQuoteWithColumns(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: StockAtTimeQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Fetch the end-of-day report of every stock for one date. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockFlatFileEODStream`.
   */
  stockFlatFileEOD(date: string, options?: StockFlatFileEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `stock_flat_file_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `stockFlatFileEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockFlatFileEODStream(date: string, options: StockFlatFileEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockFlatFileEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockFlatFileEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockFlatFileEODWithColumns(date: string, options?: StockFlatFileEodOptions | undefined | null): Promise<EodTickWithColumns>
  /** Write the `stockFlatFileEOD` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  stockFlatFileEODToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Fetch every stock trade of one date, each paired with the NBBO quote at the time of the trade. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockFlatFileTradeQuoteStream`.
   */
  stockFlatFileTradeQuote(date: string, options?: StockFlatFileTradeQuoteOptions | undefined | null): Promise<Array<TradeQuoteTick>>
  /** Stream `stock_flat_file_trade_quote` rows into `callback` without materialising the full response in memory. `callback(rows: TradeQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `stockFlatFileTradeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockFlatFileTradeQuoteStream(date: string, options: StockFlatFileTradeQuoteOptions | undefined | null, callback: (rows: Array<TradeQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockFlatFileTradeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockFlatFileTradeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockFlatFileTradeQuoteWithColumns(date: string, options?: StockFlatFileTradeQuoteOptions | undefined | null): Promise<TradeQuoteTickWithColumns>
  /** Write the `stockFlatFileTradeQuote` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  stockFlatFileTradeQuoteToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Fetch every stock's 1-minute NBBO quote intervals for one date: one row per minute in which a new quote was reported. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `stockFlatFileQuoteStream`.
   */
  stockFlatFileQuote(date: string, options?: StockFlatFileQuoteOptions | undefined | null): Promise<Array<IntervalQuoteTick>>
  /** Stream `stock_flat_file_quote` rows into `callback` without materialising the full response in memory. `callback(rows: IntervalQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `stockFlatFileQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  stockFlatFileQuoteStream(date: string, options: StockFlatFileQuoteOptions | undefined | null, callback: (rows: Array<IntervalQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `stockFlatFileQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `stockFlatFileQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `intervalQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  stockFlatFileQuoteWithColumns(date: string, options?: StockFlatFileQuoteOptions | undefined | null): Promise<IntervalQuoteTickWithColumns>
  /** Write the `stockFlatFileQuote` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  stockFlatFileQuoteToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * List all available option underlying symbols.
   *
   * A symbol can be defined as a unique identifier for a stock / underlying asset. Common terms also include: root, ticker, and underlying. This endpoint returns all traded symbols for options. This endpoint is updated overnight.
   */
  optionListSymbols(options?: OptionListSymbolsOptions | undefined | null): Promise<Array<string>>
  /**
   * List available dates for an option contract by request type.
   *
   * Lists all dates of data that are available for an option with a given symbol, request type, and expiration.
   * This endpoint is updated overnight.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   */
  optionListDates(requestType: string, symbol: string, expiration: string, options?: OptionListDatesOptions | undefined | null): Promise<Array<string>>
  /**
   * List available expiration dates for an option underlying.
   *
   * Lists all dates of expirations that are available for an option with a given symbol.
   * This endpoint is updated overnight.
   */
  optionListExpirations(symbol: string, options?: OptionListExpirationsOptions | undefined | null): Promise<Array<string>>
  /**
   * List available strike prices for an option at a given expiration.
   *
   * Lists all strikes that are available for an option with a given symbol and expiration date.
   * This endpoint is updated overnight.
   */
  optionListStrikes(symbol: string, expiration: string, options?: OptionListStrikesOptions | undefined | null): Promise<Array<string>>
  /**
   * List all option contracts traded or quoted on a given date, optionally filtered to a symbol.
   *
   * Lists all contracts that were traded or quoted on a particular date.
   *
   * If the ``symbol`` parameter is specified, the returned contracts will be filtered to match the symbol.
   * When ``symbol`` is omitted the full universe of contracts for that date is returned.
   * This endpoint is updated real-time.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionListContractsStream`.
   */
  optionListContracts(requestType: string, date: string, options?: OptionListContractsOptions | undefined | null): Promise<Array<OptionContract>>
  /** Stream `option_list_contracts` rows into `callback` without materialising the full response in memory. `callback(rows: OptionContract[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionListContracts` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionListContractsStream(requestType: string, date: string, options: OptionListContractsOptions | undefined | null, callback: (rows: Array<OptionContract>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionListContracts` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionListContracts` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `optionContractToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionListContractsWithColumns(requestType: string, date: string, options?: OptionListContractsOptions | undefined | null): Promise<OptionContractWithColumns>
  /**
   * Get the latest OHLC snapshot for an option contract.
   *
   * - Retrieve a real-time last ohlc of an option contract for the trading day.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `current_day_only`: `false`
   */
  optionSnapshotOHLC(symbol: string, expiration: string, options?: OptionSnapshotOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Run the `optionSnapshotOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotOHLCWithColumns(symbol: string, expiration: string, options?: OptionSnapshotOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Get the latest trade snapshot for an option contract.
   *
   * - Retrieve the real-time last trade of an option contract.
   * - This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `current_day_only`: `false`
   */
  optionSnapshotTrade(symbol: string, expiration: string, options?: OptionSnapshotTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Run the `optionSnapshotTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotTradeWithColumns(symbol: string, expiration: string, options?: OptionSnapshotTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Get the latest NBBO quote snapshot for an option contract.
   *
   * - Retrieve a real-time last NBBO quote of an option contract.
   * - This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `current_day_only`: `false`
   */
  optionSnapshotQuote(symbol: string, expiration: string, options?: OptionSnapshotQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Run the `optionSnapshotQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotQuoteWithColumns(symbol: string, expiration: string, options?: OptionSnapshotQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Get the latest open interest snapshot for an option contract.
   *
   * - Retrieve the last open interest message of an option contract.
   * - Open interest is reported around 06:30 ET every morning by OPRA and reflects the open interest at the end of the previous trading day.
   * - This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `current_day_only`: `false`
   */
  optionSnapshotOpenInterest(symbol: string, expiration: string, options?: OptionSnapshotOpenInterestOptions | undefined | null): Promise<Array<OpenInterestTick>>
  /** Run the `optionSnapshotOpenInterest` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotOpenInterest` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `openInterestTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotOpenInterestWithColumns(symbol: string, expiration: string, options?: OptionSnapshotOpenInterestOptions | undefined | null): Promise<OpenInterestTickWithColumns>
  /**
   * Get the latest market value snapshot for an option contract.
   *
   * * Returns a real-time market value derived from the last NBBO quote of an option contract.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `current_day_only`: `false`
   */
  optionSnapshotMarketValue(symbol: string, expiration: string, options?: OptionSnapshotMarketValueOptions | undefined | null): Promise<Array<MarketValueTick>>
  /** Run the `optionSnapshotMarketValue` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotMarketValue` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `marketValueTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotMarketValueWithColumns(symbol: string, expiration: string, options?: OptionSnapshotMarketValueOptions | undefined | null): Promise<MarketValueTickWithColumns>
  /**
   * Get implied volatility snapshot for an option contract (from ThetaData server).
   *
   * Returns implied volatilies calculated using the national best bid, mid, and ask price
   * of the option respectively. The underlying price represents whatever the last underlying price was at the
   * ``underlying_timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   */
  optionSnapshotGreeksImpliedVolatility(symbol: string, expiration: string, options?: OptionSnapshotGreeksImpliedVolatilityOptions | undefined | null): Promise<Array<IvTick>>
  /** Run the `optionSnapshotGreeksImpliedVolatility` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotGreeksImpliedVolatility` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ivTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotGreeksImpliedVolatilityWithColumns(symbol: string, expiration: string, options?: OptionSnapshotGreeksImpliedVolatilityOptions | undefined | null): Promise<IvTickWithColumns>
  /**
   * Get all Greeks snapshot for an option contract (from ThetaData server).
   *
   * - Retrieve a real-time last greeks calculation for all option contracts that lie on a provided expiration.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   */
  optionSnapshotGreeksAll(symbol: string, expiration: string, options?: OptionSnapshotGreeksAllOptions | undefined | null): Promise<Array<GreeksAllTick>>
  /** Run the `optionSnapshotGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionSnapshotGreeksAllOptions | undefined | null): Promise<GreeksAllTickWithColumns>
  /**
   * Get all binomial Greeks snapshot for an option contract (from ThetaData server).
   *
   * - Retrieve a real-time last greeks calculation for all option contracts that lie on a provided expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   * - `implied_vol_method`: `"own_quote"`
   */
  optionSnapshotBinomialGreeksAll(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksAllOptions | undefined | null): Promise<Array<GreeksAllTick>>
  /** Run the `optionSnapshotBinomialGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotBinomialGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotBinomialGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksAllOptions | undefined | null): Promise<GreeksAllTickWithColumns>
  /**
   * Get first-order Greeks snapshot (delta, theta, rho) for an option contract.
   *
   * - Retrieve a real-time last greeks calculation for all option contracts that lie on a provided expiration.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   */
  optionSnapshotGreeksFirstOrder(symbol: string, expiration: string, options?: OptionSnapshotGreeksFirstOrderOptions | undefined | null): Promise<Array<GreeksFirstOrderTick>>
  /** Run the `optionSnapshotGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotGreeksFirstOrderOptions | undefined | null): Promise<GreeksFirstOrderTickWithColumns>
  /**
   * Get first-order binomial Greeks snapshot (delta, theta, rho) for an option contract.
   *
   * - Retrieve a real-time last greeks calculation for all option contracts that lie on a provided expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   * - `implied_vol_method`: `"own_quote"`
   */
  optionSnapshotBinomialGreeksFirstOrder(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksFirstOrderOptions | undefined | null): Promise<Array<GreeksFirstOrderTick>>
  /** Run the `optionSnapshotBinomialGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotBinomialGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotBinomialGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksFirstOrderOptions | undefined | null): Promise<GreeksFirstOrderTickWithColumns>
  /**
   * Get second-order Greeks snapshot (gamma, vanna, charm) for an option contract.
   *
   * - Retrieve a real-time last second order greeks calculation for all option contracts that lie on a provided expiration.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   */
  optionSnapshotGreeksSecondOrder(symbol: string, expiration: string, options?: OptionSnapshotGreeksSecondOrderOptions | undefined | null): Promise<Array<GreeksSecondOrderTick>>
  /** Run the `optionSnapshotGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotGreeksSecondOrderOptions | undefined | null): Promise<GreeksSecondOrderTickWithColumns>
  /**
   * Get second-order binomial Greeks snapshot (gamma, vanna, charm) for an option contract.
   *
   * - Retrieve a real-time last second order binomial greeks calculation for all option contracts that lie on a provided expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   * - `implied_vol_method`: `"own_quote"`
   */
  optionSnapshotBinomialGreeksSecondOrder(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksSecondOrderOptions | undefined | null): Promise<Array<GreeksSecondOrderTick>>
  /** Run the `optionSnapshotBinomialGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotBinomialGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotBinomialGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksSecondOrderOptions | undefined | null): Promise<GreeksSecondOrderTickWithColumns>
  /**
   * Get third-order Greeks snapshot (speed, color, ultima) for an option contract.
   *
   * - Retrieve a real-time last third order greeks calculation for all option contracts that lie on a provided expiration.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   */
  optionSnapshotGreeksThirdOrder(symbol: string, expiration: string, options?: OptionSnapshotGreeksThirdOrderOptions | undefined | null): Promise<Array<GreeksThirdOrderTick>>
  /** Run the `optionSnapshotGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotGreeksThirdOrderOptions | undefined | null): Promise<GreeksThirdOrderTickWithColumns>
  /**
   * Get third-order binomial Greeks snapshot (speed, color, ultima) for an option contract.
   *
   * - Retrieve a real-time last third order binomial greeks calculation for all option contracts that lie on a provided expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * > This endpoint will return no data if the market was closed for the day. Theta Data resets the snapshot cache at midnight ET every night.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `use_market_value`: `false`
   * - `current_day_only`: `false`
   * - `implied_vol_method`: `"own_quote"`
   */
  optionSnapshotBinomialGreeksThirdOrder(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksThirdOrderOptions | undefined | null): Promise<Array<GreeksThirdOrderTick>>
  /** Run the `optionSnapshotBinomialGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionSnapshotBinomialGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionSnapshotBinomialGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionSnapshotBinomialGreeksThirdOrderOptions | undefined | null): Promise<GreeksThirdOrderTickWithColumns>
  /**
   * Fetch end-of-day option data for a contract over a date range.
   *
   * - Since OPRA does not provide a national EOD report for options, Theta Data generates a national EOD report at 17:15 ET each day.
   * - ``created`` represents the datetime the report was generated and ``last_trade`` represents the datetime of the last trade.
   * - The quote in the response represents the last NBBO reported by OPRA at the time of report generation.
   * - You can read more about EOD & OHLC data here.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryEODStream`.
   */
  optionHistoryEOD(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `option_history_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionHistoryEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryEODStream(symbol: string, expiration: string, startDate: string, endDate: string, options: OptionHistoryEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryEODWithColumns(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryEodOptions | undefined | null): Promise<EodTickWithColumns>
  /**
   * Fetch intraday OHLC bars for an option contract.
   *
   * - Aggregated OHLC bars that use SIP rules for each bar.
   * - Time timestamp of the bar represents the opening time of the bar. For a trade to be part of the bar:  ``bar timestamp`` <= ``trade time`` < ``bar timestamp + interval``.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryOHLCStream`.
   */
  optionHistoryOHLC(symbol: string, expiration: string, options?: OptionHistoryOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Stream `option_history_ohlc` rows into `callback` without materialising the full response in memory. `callback(rows: OhlcTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryOHLC` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryOHLCStream(symbol: string, expiration: string, options: OptionHistoryOhlcOptions | undefined | null, callback: (rows: Array<OhlcTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryOHLCWithColumns(symbol: string, expiration: string, options?: OptionHistoryOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Fetch all trades for an option contract on a given date.
   *
   * - Returns every trade reported by OPRA.
   * - Trade condition mappings can be found here.
   * - Extended trade conditions are not reported by OPRA for options, so they can be ignored.
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeStream`.
   */
  optionHistoryTrade(symbol: string, expiration: string, options?: OptionHistoryTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Stream `option_history_trade` rows into `callback` without materialising the full response in memory. `callback(rows: TradeTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTrade` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeStream(symbol: string, expiration: string, options: OptionHistoryTradeOptions | undefined | null, callback: (rows: Array<TradeTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Fetch NBBO quotes for an option contract on a given date.
   *
   * - Returns every NBBO quote reported by OPRA.
   * - If the ``interval`` parameter is specified, the quote for each interval represents the last quote at the interval's timestamp.
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryQuoteStream`.
   */
  optionHistoryQuote(symbol: string, expiration: string, options?: OptionHistoryQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Stream `option_history_quote` rows into `callback` without materialising the full response in memory. `callback(rows: QuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryQuoteStream(symbol: string, expiration: string, options: OptionHistoryQuoteOptions | undefined | null, callback: (rows: Array<QuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryQuoteWithColumns(symbol: string, expiration: string, options?: OptionHistoryQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Fetch combined trade + quote ticks for an option contract.
   *
   * - Returns every trade reported by OPRA paired with the last NBBO quote reported by OPRA at the time of trade.
   * - A quote is matched with a trade if its timestamp ``<=`` the trade timestamp.
   * - To match trades with quotes timestamps that are ``<`` the trade timestamp, specify the ``exclusive``parameter to ``true``. After thorough testing, we have determined that using ``exclusive=true`` might yield better results for various applications.
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `exclusive`: `true`
   * - `use_time_based_trade_quote`: `false`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeQuoteStream`.
   */
  optionHistoryTradeQuote(symbol: string, expiration: string, options?: OptionHistoryTradeQuoteOptions | undefined | null): Promise<Array<TradeQuoteTick>>
  /** Stream `option_history_trade_quote` rows into `callback` without materialising the full response in memory. `callback(rows: TradeQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeQuoteStream(symbol: string, expiration: string, options: OptionHistoryTradeQuoteOptions | undefined | null, callback: (rows: Array<TradeQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeQuoteWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeQuoteOptions | undefined | null): Promise<TradeQuoteTickWithColumns>
  /**
   * Fetch open interest history for an option contract.
   *
   * - Open Interest is normally reported once per day by OPRA at approximately 06:30 ET.
   * - A new open interest message might not be sent by OPRA if there is no open interest for the option contract.
   * - The reported open interest represents the open interest at the end of the previous trading day.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryOpenInterestStream`.
   */
  optionHistoryOpenInterest(symbol: string, expiration: string, options?: OptionHistoryOpenInterestOptions | undefined | null): Promise<Array<OpenInterestTick>>
  /** Stream `option_history_open_interest` rows into `callback` without materialising the full response in memory. `callback(rows: OpenInterestTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionHistoryOpenInterest` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryOpenInterestStream(symbol: string, expiration: string, options: OptionHistoryOpenInterestOptions | undefined | null, callback: (rows: Array<OpenInterestTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryOpenInterest` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryOpenInterest` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `openInterestTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryOpenInterestWithColumns(symbol: string, expiration: string, options?: OptionHistoryOpenInterestOptions | undefined | null): Promise<OpenInterestTickWithColumns>
  /**
   * Fetch end-of-day Greeks history for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Uses Theta Data's EOD reports that get generated at 17:15 ET each day. The closing option price and closing underlying price are used for the greeks calculation.
   * - **Any ``expiration=*`` request must be made day by day.**
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `underlyer_use_nbbo`: `false`
   * - `option_use_nbbo`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksEODStream`.
   */
  optionHistoryGreeksEOD(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryGreeksEodOptions | undefined | null): Promise<Array<GreeksEodTick>>
  /** Stream `option_history_greeks_eod` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksEodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionHistoryGreeksEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksEODStream(symbol: string, expiration: string, startDate: string, endDate: string, options: OptionHistoryGreeksEodOptions | undefined | null, callback: (rows: Array<GreeksEodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksEodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksEODWithColumns(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryGreeksEodOptions | undefined | null): Promise<GreeksEodTickWithColumns>
  /**
   * Fetch end-of-day binomial Greeks history for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Uses Theta Data's EOD reports that get generated at 17:15 ET each day. The closing option price and closing underlying price are used for the greeks calculation.
   * - **Any ``expiration=*`` request must be made day by day.**
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `underlyer_use_nbbo`: `false`
   * - `option_use_nbbo`: `true`
   * - `implied_vol_method`: `"own_quote"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialGreeksEODStream`.
   */
  optionHistoryBinomialGreeksEOD(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryBinomialGreeksEodOptions | undefined | null): Promise<Array<GreeksEodTick>>
  /** Stream `option_history_binomial_greeks_eod` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksEodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionHistoryBinomialGreeksEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialGreeksEODStream(symbol: string, expiration: string, startDate: string, endDate: string, options: OptionHistoryBinomialGreeksEodOptions | undefined | null, callback: (rows: Array<GreeksEodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialGreeksEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialGreeksEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksEodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialGreeksEODWithColumns(symbol: string, expiration: string, startDate: string, endDate: string, options?: OptionHistoryBinomialGreeksEodOptions | undefined | null): Promise<GreeksEodTickWithColumns>
  /**
   * Fetch all Greeks history for an option contract (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksAllStream`.
   */
  optionHistoryGreeksAll(symbol: string, expiration: string, options?: OptionHistoryGreeksAllOptions | undefined | null): Promise<Array<GreeksAllTick>>
  /** Stream `option_history_greeks_all` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksAllTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryGreeksAll` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksAllStream(symbol: string, expiration: string, options: OptionHistoryGreeksAllOptions | undefined | null, callback: (rows: Array<GreeksAllTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionHistoryGreeksAllOptions | undefined | null): Promise<GreeksAllTickWithColumns>
  /**
   * Fetch all binomial Greeks history for an option contract (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `implied_vol_method`: `"own_quote"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialGreeksAllStream`.
   */
  optionHistoryBinomialGreeksAll(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksAllOptions | undefined | null): Promise<Array<GreeksAllTick>>
  /** Stream `option_history_binomial_greeks_all` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksAllTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialGreeksAll` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialGreeksAllStream(symbol: string, expiration: string, options: OptionHistoryBinomialGreeksAllOptions | undefined | null, callback: (rows: Array<GreeksAllTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksAllOptions | undefined | null): Promise<GreeksAllTickWithColumns>
  /**
   * Fetch all Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeGreeksAllStream`.
   */
  optionHistoryTradeGreeksAll(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksAllOptions | undefined | null): Promise<Array<TradeGreeksAllTick>>
  /** Stream `option_history_trade_greeks_all` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksAllTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeGreeksAll` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeGreeksAllStream(symbol: string, expiration: string, options: OptionHistoryTradeGreeksAllOptions | undefined | null, callback: (rows: Array<TradeGreeksAllTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksAllOptions | undefined | null): Promise<TradeGreeksAllTickWithColumns>
  /**
   * Fetch all binomial Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialTradeGreeksAllStream`.
   */
  optionHistoryBinomialTradeGreeksAll(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksAllOptions | undefined | null): Promise<Array<TradeGreeksAllTick>>
  /** Stream `option_history_binomial_trade_greeks_all` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksAllTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialTradeGreeksAll` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialTradeGreeksAllStream(symbol: string, expiration: string, options: OptionHistoryBinomialTradeGreeksAllOptions | undefined | null, callback: (rows: Array<TradeGreeksAllTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialTradeGreeksAll` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialTradeGreeksAll` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksAllTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialTradeGreeksAllWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksAllOptions | undefined | null): Promise<TradeGreeksAllTickWithColumns>
  /**
   * Fetch first-order Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksFirstOrderStream`.
   */
  optionHistoryGreeksFirstOrder(symbol: string, expiration: string, options?: OptionHistoryGreeksFirstOrderOptions | undefined | null): Promise<Array<GreeksFirstOrderTick>>
  /** Stream `option_history_greeks_first_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksFirstOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryGreeksFirstOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksFirstOrderStream(symbol: string, expiration: string, options: OptionHistoryGreeksFirstOrderOptions | undefined | null, callback: (rows: Array<GreeksFirstOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryGreeksFirstOrderOptions | undefined | null): Promise<GreeksFirstOrderTickWithColumns>
  /**
   * Fetch first-order binomial Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `implied_vol_method`: `"own_quote"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialGreeksFirstOrderStream`.
   */
  optionHistoryBinomialGreeksFirstOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksFirstOrderOptions | undefined | null): Promise<Array<GreeksFirstOrderTick>>
  /** Stream `option_history_binomial_greeks_first_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksFirstOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialGreeksFirstOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialGreeksFirstOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialGreeksFirstOrderOptions | undefined | null, callback: (rows: Array<GreeksFirstOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksFirstOrderOptions | undefined | null): Promise<GreeksFirstOrderTickWithColumns>
  /**
   * Fetch first-order Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeGreeksFirstOrderStream`.
   */
  optionHistoryTradeGreeksFirstOrder(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksFirstOrderOptions | undefined | null): Promise<Array<TradeGreeksFirstOrderTick>>
  /** Stream `option_history_trade_greeks_first_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksFirstOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeGreeksFirstOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeGreeksFirstOrderStream(symbol: string, expiration: string, options: OptionHistoryTradeGreeksFirstOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksFirstOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksFirstOrderOptions | undefined | null): Promise<TradeGreeksFirstOrderTickWithColumns>
  /**
   * Fetch first-order binomial Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialTradeGreeksFirstOrderStream`.
   */
  optionHistoryBinomialTradeGreeksFirstOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksFirstOrderOptions | undefined | null): Promise<Array<TradeGreeksFirstOrderTick>>
  /** Stream `option_history_binomial_trade_greeks_first_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksFirstOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialTradeGreeksFirstOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialTradeGreeksFirstOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialTradeGreeksFirstOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksFirstOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialTradeGreeksFirstOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialTradeGreeksFirstOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialTradeGreeksFirstOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksFirstOrderOptions | undefined | null): Promise<TradeGreeksFirstOrderTickWithColumns>
  /**
   * Fetch second-order Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksSecondOrderStream`.
   */
  optionHistoryGreeksSecondOrder(symbol: string, expiration: string, options?: OptionHistoryGreeksSecondOrderOptions | undefined | null): Promise<Array<GreeksSecondOrderTick>>
  /** Stream `option_history_greeks_second_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksSecondOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryGreeksSecondOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksSecondOrderStream(symbol: string, expiration: string, options: OptionHistoryGreeksSecondOrderOptions | undefined | null, callback: (rows: Array<GreeksSecondOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryGreeksSecondOrderOptions | undefined | null): Promise<GreeksSecondOrderTickWithColumns>
  /**
   * Fetch second-order binomial Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `implied_vol_method`: `"own_quote"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialGreeksSecondOrderStream`.
   */
  optionHistoryBinomialGreeksSecondOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksSecondOrderOptions | undefined | null): Promise<Array<GreeksSecondOrderTick>>
  /** Stream `option_history_binomial_greeks_second_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksSecondOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialGreeksSecondOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialGreeksSecondOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialGreeksSecondOrderOptions | undefined | null, callback: (rows: Array<GreeksSecondOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksSecondOrderOptions | undefined | null): Promise<GreeksSecondOrderTickWithColumns>
  /**
   * Fetch second-order Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeGreeksSecondOrderStream`.
   */
  optionHistoryTradeGreeksSecondOrder(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksSecondOrderOptions | undefined | null): Promise<Array<TradeGreeksSecondOrderTick>>
  /** Stream `option_history_trade_greeks_second_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksSecondOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeGreeksSecondOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeGreeksSecondOrderStream(symbol: string, expiration: string, options: OptionHistoryTradeGreeksSecondOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksSecondOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksSecondOrderOptions | undefined | null): Promise<TradeGreeksSecondOrderTickWithColumns>
  /**
   * Fetch second-order binomial Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialTradeGreeksSecondOrderStream`.
   */
  optionHistoryBinomialTradeGreeksSecondOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksSecondOrderOptions | undefined | null): Promise<Array<TradeGreeksSecondOrderTick>>
  /** Stream `option_history_binomial_trade_greeks_second_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksSecondOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialTradeGreeksSecondOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialTradeGreeksSecondOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialTradeGreeksSecondOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksSecondOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialTradeGreeksSecondOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialTradeGreeksSecondOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialTradeGreeksSecondOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksSecondOrderOptions | undefined | null): Promise<TradeGreeksSecondOrderTickWithColumns>
  /**
   * Fetch third-order Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksThirdOrderStream`.
   */
  optionHistoryGreeksThirdOrder(symbol: string, expiration: string, options?: OptionHistoryGreeksThirdOrderOptions | undefined | null): Promise<Array<GreeksThirdOrderTick>>
  /** Stream `option_history_greeks_third_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksThirdOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryGreeksThirdOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksThirdOrderStream(symbol: string, expiration: string, options: OptionHistoryGreeksThirdOrderOptions | undefined | null, callback: (rows: Array<GreeksThirdOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryGreeksThirdOrderOptions | undefined | null): Promise<GreeksThirdOrderTickWithColumns>
  /**
   * Fetch third-order binomial Greeks history (intraday, sampled by interval).
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculated using the option and underlying midpoint price. If an interval size is specified (*highly recommended*), the option quote used in the calculation follows the same rules as the quote endpoint.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `implied_vol_method`: `"own_quote"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialGreeksThirdOrderStream`.
   */
  optionHistoryBinomialGreeksThirdOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksThirdOrderOptions | undefined | null): Promise<Array<GreeksThirdOrderTick>>
  /** Stream `option_history_binomial_greeks_third_order` rows into `callback` without materialising the full response in memory. `callback(rows: GreeksThirdOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialGreeksThirdOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialGreeksThirdOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialGreeksThirdOrderOptions | undefined | null, callback: (rows: Array<GreeksThirdOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `greeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialGreeksThirdOrderOptions | undefined | null): Promise<GreeksThirdOrderTickWithColumns>
  /**
   * Fetch third-order Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeGreeksThirdOrderStream`.
   */
  optionHistoryTradeGreeksThirdOrder(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksThirdOrderOptions | undefined | null): Promise<Array<TradeGreeksThirdOrderTick>>
  /** Stream `option_history_trade_greeks_third_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksThirdOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeGreeksThirdOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeGreeksThirdOrderStream(symbol: string, expiration: string, options: OptionHistoryTradeGreeksThirdOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksThirdOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksThirdOrderOptions | undefined | null): Promise<TradeGreeksThirdOrderTickWithColumns>
  /**
   * Fetch third-order binomial Greeks on each trade for an option contract.
   *
   * - Returns the data for all contracts that share the same provided symbol and expiration.
   * - Greeks are calculated with a Leisen-Reimer binomial tree. European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American, which allows early exercise at every node; set `exercise_style` to override.
   * - Calculates greeks for every trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `binomial_steps`: `101`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryBinomialTradeGreeksThirdOrderStream`.
   */
  optionHistoryBinomialTradeGreeksThirdOrder(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksThirdOrderOptions | undefined | null): Promise<Array<TradeGreeksThirdOrderTick>>
  /** Stream `option_history_binomial_trade_greeks_third_order` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksThirdOrderTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryBinomialTradeGreeksThirdOrder` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryBinomialTradeGreeksThirdOrderStream(symbol: string, expiration: string, options: OptionHistoryBinomialTradeGreeksThirdOrderOptions | undefined | null, callback: (rows: Array<TradeGreeksThirdOrderTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryBinomialTradeGreeksThirdOrder` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryBinomialTradeGreeksThirdOrder` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryBinomialTradeGreeksThirdOrderWithColumns(symbol: string, expiration: string, options?: OptionHistoryBinomialTradeGreeksThirdOrderOptions | undefined | null): Promise<TradeGreeksThirdOrderTickWithColumns>
  /**
   * Fetch implied volatility history (intraday, sampled by interval).
   *
   * - Returns implied volatilies calculated using the national best bid, mid, and ask price of the option respectively.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryGreeksImpliedVolatilityStream`.
   */
  optionHistoryGreeksImpliedVolatility(symbol: string, expiration: string, options?: OptionHistoryGreeksImpliedVolatilityOptions | undefined | null): Promise<Array<IvTick>>
  /** Stream `option_history_greeks_implied_volatility` rows into `callback` without materialising the full response in memory. `callback(rows: IvTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryGreeksImpliedVolatility` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryGreeksImpliedVolatilityStream(symbol: string, expiration: string, options: OptionHistoryGreeksImpliedVolatilityOptions | undefined | null, callback: (rows: Array<IvTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryGreeksImpliedVolatility` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryGreeksImpliedVolatility` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ivTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryGreeksImpliedVolatilityWithColumns(symbol: string, expiration: string, options?: OptionHistoryGreeksImpliedVolatilityOptions | undefined | null): Promise<IvTickWithColumns>
  /**
   * Fetch implied volatility on each trade for an option contract.
   *
   * - Returns implied volatilies calculated using the trade reported by OPRA.
   * - The underlying price represents whatever the last underlying price was at the ``timestamp`` field. You can read more about how Theta Data calculates greeks [here](/articles/option-greeks).
   * - Multi-day requests are limited to 1 month of data, and must specify an expiration.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   * - `rate_type`: `"sofr"`
   * - `version`: `"latest"`
   * - `perf_boost_intraday`: `true`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionHistoryTradeGreeksImpliedVolatilityStream`.
   */
  optionHistoryTradeGreeksImpliedVolatility(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksImpliedVolatilityOptions | undefined | null): Promise<Array<TradeGreeksImpliedVolatilityTick>>
  /** Stream `option_history_trade_greeks_implied_volatility` rows into `callback` without materialising the full response in memory. `callback(rows: TradeGreeksImpliedVolatilityTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionHistoryTradeGreeksImpliedVolatility` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionHistoryTradeGreeksImpliedVolatilityStream(symbol: string, expiration: string, options: OptionHistoryTradeGreeksImpliedVolatilityOptions | undefined | null, callback: (rows: Array<TradeGreeksImpliedVolatilityTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionHistoryTradeGreeksImpliedVolatility` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionHistoryTradeGreeksImpliedVolatility` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeGreeksImpliedVolatilityTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionHistoryTradeGreeksImpliedVolatilityWithColumns(symbol: string, expiration: string, options?: OptionHistoryTradeGreeksImpliedVolatilityOptions | undefined | null): Promise<TradeGreeksImpliedVolatilityTickWithColumns>
  /**
   * Fetch the trade at a specific time of day across a date range for an option.
   *
   * - Returns the last trade reported by OPRA at a specified millisecond of the day.
   * - Trade condition mappings can be found here.
   * - Extended trade conditions are not reported by OPRA for options, so they can be ignored.
   * - The ``time_of_day``parameter represents the 00:00:00.000 ET that the trade should be provided for.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionAtTimeTradeStream`.
   */
  optionAtTimeTrade(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options?: OptionAtTimeTradeOptions | undefined | null): Promise<Array<TradeTick>>
  /** Stream `option_at_time_trade` rows into `callback` without materialising the full response in memory. `callback(rows: TradeTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionAtTimeTrade` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionAtTimeTradeStream(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options: OptionAtTimeTradeOptions | undefined | null, callback: (rows: Array<TradeTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionAtTimeTrade` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionAtTimeTrade` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionAtTimeTradeWithColumns(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options?: OptionAtTimeTradeOptions | undefined | null): Promise<TradeTickWithColumns>
  /**
   * Fetch the quote at a specific time of day across a date range for an option.
   *
   * - Returns the last NBBO quote reported by OPRA at a specified millisecond of the day.
   * - The ``time_of_day``parameter represents the 00:00:00.000 ET that the quote should be provided for.
   *
   * Defaults (upstream):
   * - `strike`: `"*"`
   * - `right`: `"both"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionAtTimeQuoteStream`.
   */
  optionAtTimeQuote(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options?: OptionAtTimeQuoteOptions | undefined | null): Promise<Array<QuoteTick>>
  /** Stream `option_at_time_quote` rows into `callback` without materialising the full response in memory. `callback(rows: QuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `optionAtTimeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionAtTimeQuoteStream(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options: OptionAtTimeQuoteOptions | undefined | null, callback: (rows: Array<QuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionAtTimeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionAtTimeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `quoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionAtTimeQuoteWithColumns(symbol: string, expiration: string, startDate: string, endDate: string, timeOfDay: string, options?: OptionAtTimeQuoteOptions | undefined | null): Promise<QuoteTickWithColumns>
  /**
   * Fetch the end-of-day report of every option contract for one date. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionFlatFileEODStream`.
   */
  optionFlatFileEOD(date: string, options?: OptionFlatFileEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `option_flat_file_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionFlatFileEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionFlatFileEODStream(date: string, options: OptionFlatFileEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionFlatFileEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionFlatFileEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionFlatFileEODWithColumns(date: string, options?: OptionFlatFileEodOptions | undefined | null): Promise<EodTickWithColumns>
  /** Write the `optionFlatFileEOD` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  optionFlatFileEODToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Fetch every option trade of one date, each paired with the NBBO quote at the time of the trade. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionFlatFileTradeQuoteStream`.
   */
  optionFlatFileTradeQuote(date: string, options?: OptionFlatFileTradeQuoteOptions | undefined | null): Promise<Array<TradeQuoteTick>>
  /** Stream `option_flat_file_trade_quote` rows into `callback` without materialising the full response in memory. `callback(rows: TradeQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionFlatFileTradeQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionFlatFileTradeQuoteStream(date: string, options: OptionFlatFileTradeQuoteOptions | undefined | null, callback: (rows: Array<TradeQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionFlatFileTradeQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionFlatFileTradeQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `tradeQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionFlatFileTradeQuoteWithColumns(date: string, options?: OptionFlatFileTradeQuoteOptions | undefined | null): Promise<TradeQuoteTickWithColumns>
  /** Write the `optionFlatFileTradeQuote` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  optionFlatFileTradeQuoteToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Fetch the open interest of every option contract for one date. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionFlatFileOpenInterestStream`.
   */
  optionFlatFileOpenInterest(date: string, options?: OptionFlatFileOpenInterestOptions | undefined | null): Promise<Array<OpenInterestTick>>
  /** Stream `option_flat_file_open_interest` rows into `callback` without materialising the full response in memory. `callback(rows: OpenInterestTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionFlatFileOpenInterest` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionFlatFileOpenInterestStream(date: string, options: OptionFlatFileOpenInterestOptions | undefined | null, callback: (rows: Array<OpenInterestTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionFlatFileOpenInterest` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionFlatFileOpenInterest` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `openInterestTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionFlatFileOpenInterestWithColumns(date: string, options?: OptionFlatFileOpenInterestOptions | undefined | null): Promise<OpenInterestTickWithColumns>
  /** Write the `optionFlatFileOpenInterest` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  optionFlatFileOpenInterestToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Fetch every option contract's 1-minute NBBO quote intervals for one date: one row per minute in which a new quote was reported. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `optionFlatFileQuoteStream`.
   */
  optionFlatFileQuote(date: string, options?: OptionFlatFileQuoteOptions | undefined | null): Promise<Array<IntervalQuoteTick>>
  /** Stream `option_flat_file_quote` rows into `callback` without materialising the full response in memory. `callback(rows: IntervalQuoteTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `optionFlatFileQuote` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  optionFlatFileQuoteStream(date: string, options: OptionFlatFileQuoteOptions | undefined | null, callback: (rows: Array<IntervalQuoteTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `optionFlatFileQuote` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `optionFlatFileQuote` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `intervalQuoteTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  optionFlatFileQuoteWithColumns(date: string, options?: OptionFlatFileQuoteOptions | undefined | null): Promise<IntervalQuoteTickWithColumns>
  /** Write the `optionFlatFileQuote` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  optionFlatFileQuoteToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * List all available index symbols.
   *
   * A symbol can be defined as a unique identifier for a stock / underlying asset. Common terms also include: root, ticker, and underlying. This endpoint returns all traded index symbols. This endpoint is updated overnight.
   */
  indexListSymbols(options?: IndexListSymbolsOptions | undefined | null): Promise<Array<string>>
  /**
   * List available dates for an index symbol.
   *
   * Lists all dates of data that are available for a index with a given request type and symbol. This endpoint is updated overnight.
   */
  indexListDates(symbol: string, options?: IndexListDatesOptions | undefined | null): Promise<Array<string>>
  /**
   * Get the latest OHLC snapshot for one or more indices.
   *
   * - Retrieves the real-time current day OHLC.
   * - Exchanges typically generate a price report every second for popular indices like SPX.
   *
   * Defaults (upstream):
   * - `current_day_only`: `false`
   */
  indexSnapshotOHLC(symbols: string | Array<string>, options?: IndexSnapshotOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Run the `indexSnapshotOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexSnapshotOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexSnapshotOHLCWithColumns(symbols: string | Array<string>, options?: IndexSnapshotOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Get the latest price snapshot for one or more indices.
   *
   * - Retrieves a real-time last index price.
   * - Exchanges typically generate a price report every second for popular indices like SPX.
   *
   * Defaults (upstream):
   * - `current_day_only`: `false`
   */
  indexSnapshotPrice(symbols: string | Array<string>, options?: IndexSnapshotPriceOptions | undefined | null): Promise<Array<PriceTick>>
  /** Run the `indexSnapshotPrice` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexSnapshotPrice` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `priceTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexSnapshotPriceWithColumns(symbols: string | Array<string>, options?: IndexSnapshotPriceOptions | undefined | null): Promise<PriceTickWithColumns>
  /**
   * Get the latest market value snapshot for one or more indices.
   *
   * - Retrieves a real-time last index market value.
   * - Exchanges typically generate a price report every second for popular indices like SPX.
   *
   * Defaults (upstream):
   * - `current_day_only`: `false`
   */
  indexSnapshotMarketValue(symbols: string | Array<string>, options?: IndexSnapshotMarketValueOptions | undefined | null): Promise<Array<MarketValueTick>>
  /** Run the `indexSnapshotMarketValue` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexSnapshotMarketValue` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `marketValueTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexSnapshotMarketValueWithColumns(symbols: string | Array<string>, options?: IndexSnapshotMarketValueOptions | undefined | null): Promise<MarketValueTickWithColumns>
  /**
   * Fetch end-of-day index data for a date range.
   *
   * - Since the indices feeds do not provide a national EOD report, Theta Data generates a national EOD report at 17:15 each day.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `indexHistoryEODStream`.
   */
  indexHistoryEOD(symbol: string, startDate: string, endDate: string, options?: IndexHistoryEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `index_history_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `indexHistoryEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  indexHistoryEODStream(symbol: string, startDate: string, endDate: string, options: IndexHistoryEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `indexHistoryEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexHistoryEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexHistoryEODWithColumns(symbol: string, startDate: string, endDate: string, options?: IndexHistoryEodOptions | undefined | null): Promise<EodTickWithColumns>
  /**
   * Fetch intraday OHLC bars for an index.
   *
   * - Aggregated OHLC bars that use SIP rules for each bar.
   * - Time timestamp of the bar represents the opening time of the bar. For a trade to be part of the bar:  ``bar timestamp`` <= ``trade time`` < ``bar timestamp + interval``.
   * - Exchanges typically generate a price report every second for popular indices like SPX.
   *
   * Defaults (upstream):
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `indexHistoryOHLCStream`.
   */
  indexHistoryOHLC(symbol: string, startDate: string, endDate: string, options?: IndexHistoryOhlcOptions | undefined | null): Promise<Array<OhlcTick>>
  /** Stream `index_history_ohlc` rows into `callback` without materialising the full response in memory. `callback(rows: OhlcTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `indexHistoryOHLC` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  indexHistoryOHLCStream(symbol: string, startDate: string, endDate: string, options: IndexHistoryOhlcOptions | undefined | null, callback: (rows: Array<OhlcTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `indexHistoryOHLC` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexHistoryOHLC` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexHistoryOHLCWithColumns(symbol: string, startDate: string, endDate: string, options?: IndexHistoryOhlcOptions | undefined | null): Promise<OhlcTickWithColumns>
  /**
   * Fetch intraday price history for an index.
   *
   * - Retrieves historical indices price reports. Exchanges typically generate a price report every second for popular indices like SPX.
   * - When the ``interval`` parameter is specified, the returned data represents the price at the exact time of each timestamp. If the timestamp in the response is 10:30:00, the price field represents the price at that exact time of the day.
   * - A price update from the exchange is omitted if the price remained the same from the previous update.
   * - Multi-day requests are limited to 1 month of data.
   *
   * Defaults (upstream):
   * - `interval`: `"1s"`
   * - `start_time`: `"09:30:00"`
   * - `end_time`: `"16:00:00"`
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `indexHistoryPriceStream`.
   */
  indexHistoryPrice(symbol: string, options?: IndexHistoryPriceOptions | undefined | null): Promise<Array<PriceTick>>
  /** Stream `index_history_price` rows into `callback` without materialising the full response in memory. `callback(rows: PriceTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `indexHistoryPrice` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  indexHistoryPriceStream(symbol: string, options: IndexHistoryPriceOptions | undefined | null, callback: (rows: Array<PriceTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `indexHistoryPrice` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexHistoryPrice` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `priceTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexHistoryPriceWithColumns(symbol: string, options?: IndexHistoryPriceOptions | undefined | null): Promise<PriceTickWithColumns>
  /**
   * Fetch the index price at a specific time of day across a date range.
   *
   * - Retrieves historical indices price reports. Exchanges typically generate a price report every second for popular indices like SPX.
   * - The ``time_of_day`` parameter represents the 00:00:00.000 ET that the price should be provided for.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `indexAtTimePriceStream`.
   */
  indexAtTimePrice(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: IndexAtTimePriceOptions | undefined | null): Promise<Array<IndexPriceAtTimeTick>>
  /** Stream `index_at_time_price` rows into `callback` without materialising the full response in memory. `callback(rows: IndexPriceAtTimeTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. Under `bulkFetch = "auto"` a large history pull may fan out across concurrent sub-requests: every chunk is still delivered exactly once, and each sub-request holds whole days of whole contracts and delivers its own chunks in the server's order, but chunks from different sub-requests interleave in arrival order rather than the single-stream order (set `bulkFetch = "off"` to restore it). This is the memory-bounded companion to the `indexAtTimePrice` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  indexAtTimePriceStream(symbol: string, startDate: string, endDate: string, timeOfDay: string, options: IndexAtTimePriceOptions | undefined | null, callback: (rows: Array<IndexPriceAtTimeTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `indexAtTimePrice` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexAtTimePrice` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `indexPriceAtTimeTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexAtTimePriceWithColumns(symbol: string, startDate: string, endDate: string, timeOfDay: string, options?: IndexAtTimePriceOptions | undefined | null): Promise<IndexPriceAtTimeTickWithColumns>
  /**
   * Fetch the end-of-day report of every index for one date. The vendor keeps the most recent 7 calendar days.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `indexFlatFileEODStream`.
   */
  indexFlatFileEOD(date: string, options?: IndexFlatFileEodOptions | undefined | null): Promise<Array<EodTick>>
  /** Stream `index_flat_file_eod` rows into `callback` without materialising the full response in memory. `callback(rows: EodTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `indexFlatFileEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  indexFlatFileEODStream(date: string, options: IndexFlatFileEodOptions | undefined | null, callback: (rows: Array<EodTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `indexFlatFileEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `indexFlatFileEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `eodTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  indexFlatFileEODWithColumns(date: string, options?: IndexFlatFileEodOptions | undefined | null): Promise<EodTickWithColumns>
  /** Write the `indexFlatFileEOD` flat file for `date` to `path` as the terminal writes it, and resolve to the path written. `format` is `"csv"` (the default), `"json"`, `"json_legacy"`, `"ndjson"` (or `"jsonl"`) or `"html"`. The file streams to disk chunk by chunk and takes its name only once complete; a path without an extension gets the format's. */
  indexFlatFileEODToPath(date: string, path: string, format?: string | undefined | null): Promise<string>
  /**
   * Check whether the market is open today.
   *
   * - Retrieves current day equity market schedule
   * - *On days when the market closes early at 1:00 PM ET; eligible options will trade until 1:15 PM.
   * - **Some NYSE exchanges will continue late trading until 5:00 PM ET on early close days.
   */
  calendarOpenToday(options?: CalendarOpenTodayOptions | undefined | null): Promise<Array<CalendarDay>>
  /** Run the `calendarOpenToday` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `calendarOpenToday` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `calendarDayToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  calendarOpenTodayWithColumns(options?: CalendarOpenTodayOptions | undefined | null): Promise<CalendarDayWithColumns>
  /**
   * Get calendar information for a specific date.
   *
   * - Retrieves equity market schedule for a given date
   * - Note: Holiday data is available 01/01/2012 through the end of the calendar year that immediately follows the current year
   * - *On days when the market closes early at 1:00 PM ET; eligible options will trade until 1:15 PM.
   * - **Some NYSE exchanges will continue late trading until 5:00 PM ET on early close days.
   */
  calendarOnDate(date: string, options?: CalendarOnDateOptions | undefined | null): Promise<Array<CalendarDay>>
  /** Run the `calendarOnDate` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `calendarOnDate` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `calendarDayToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  calendarOnDateWithColumns(date: string, options?: CalendarOnDateOptions | undefined | null): Promise<CalendarDayWithColumns>
  /**
   * Get equity market holidays and early-close days for a year (vendor `year_holidays` endpoint: only non-standard days, not every trading day).
   *
   * - Retrieves equity market holidays for a given year
   * - Note: Holiday data is available 01/01/2012 through the end of the calendar year that immediately follows the current year
   * - *On days when the market closes early at 1:00 PM ET; eligible options will trade until 1:15 PM.
   * - **Some NYSE exchanges will continue late trading until 5:00 PM ET on early close days.
   */
  calendarYear(year: string, options?: CalendarYearOptions | undefined | null): Promise<Array<CalendarDay>>
  /** Run the `calendarYear` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `calendarYear` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `calendarDayToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  calendarYearWithColumns(year: string, options?: CalendarYearOptions | undefined | null): Promise<CalendarDayWithColumns>
  /**
   * Fetch end-of-day interest rate history.
   *
   * - Returns the interest rate reported. Depending on the rate, reports can occur in the morning or the afternoon.
   * - Valid `symbol` values per upstream `RateType` enum:
   *   `SOFR`, `TREASURY_M1`, `TREASURY_M3`, `TREASURY_M6`,
   *   `TREASURY_Y1`, `TREASURY_Y2`, `TREASURY_Y3`, `TREASURY_Y5`,
   *   `TREASURY_Y7`, `TREASURY_Y10`, `TREASURY_Y20`, `TREASURY_Y30`.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `interestRateHistoryEODStream`.
   */
  interestRateHistoryEOD(symbol: string, startDate: string, endDate: string, options?: InterestRateHistoryEodOptions | undefined | null): Promise<Array<InterestRateTick>>
  /** Stream `interest_rate_history_eod` rows into `callback` without materialising the full response in memory. `callback(rows: InterestRateTick[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `interestRateHistoryEOD` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  interestRateHistoryEODStream(symbol: string, startDate: string, endDate: string, options: InterestRateHistoryEodOptions | undefined | null, callback: (rows: Array<InterestRateTick>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `interestRateHistoryEOD` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `interestRateHistoryEOD` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `interestRateTickToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  interestRateHistoryEODWithColumns(symbol: string, startDate: string, endDate: string, options?: InterestRateHistoryEodOptions | undefined | null): Promise<InterestRateTickWithColumns>
  /**
   * Fetch the dividend events of a symbol across a date range.
   *
   * - Returns the dividend events for a symbol with an ex-date between the specified dates (inclusive).
   * - One row per payment, not per tax-character component, so summing `amount` over a period gives that period's total. Where the source published a payment only as its parts, those parts are returned instead and flagged with `is_component`; a payment is never returned both ways.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `corporateActionDividendStream`.
   */
  corporateActionDividend(symbol: string, startDate: string, endDate: string, options?: CorporateActionDividendOptions | undefined | null): Promise<Array<Dividend>>
  /** Stream `corporate_action_dividend` rows into `callback` without materialising the full response in memory. `callback(rows: Dividend[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `corporateActionDividend` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  corporateActionDividendStream(symbol: string, startDate: string, endDate: string, options: CorporateActionDividendOptions | undefined | null, callback: (rows: Array<Dividend>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `corporateActionDividend` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `corporateActionDividend` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `dividendToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  corporateActionDividendWithColumns(symbol: string, startDate: string, endDate: string, options?: CorporateActionDividendOptions | undefined | null): Promise<DividendWithColumns>
  /**
   * Fetch the split events of a symbol across a date range.
   *
   * - Returns the split events for a symbol with an effective date between the specified dates (inclusive). One row per split event.
   * - A 4-for-1 forward split reports `before_shares` 1, `after_shares` 4, `split_ratio` 0.25 and `event_code` SD. A 1-for-10 reverse split reports `before_shares` 10, `after_shares` 1, `split_ratio` 10 and `event_code` CONSD.
   *
   * Loads the whole response into memory; for a large pull, stream it chunk by chunk with `corporateActionSplitStream`.
   */
  corporateActionSplit(symbol: string, startDate: string, endDate: string, options?: CorporateActionSplitOptions | undefined | null): Promise<Array<Split>>
  /** Stream `corporate_action_split` rows into `callback` without materialising the full response in memory. `callback(rows: Split[], columns: ColumnPresence) => void` is invoked once per server chunk with the chunk's rows and the columns its wire carried: when the rows span several roots, `columns.symbols` holds the root of each row; when they share one, as in option and index history, `columns.symbol` holds it. A flat file's chunks come either way, so read whichever is set; a response that carries no root, such as stock history, sets neither. The chunk is freed before that stream's next chunk is fetched, so peak memory tracks a single chunk rather than the whole result. This is the memory-bounded companion to the `corporateActionSplit` method; prefer it for multi-day or full-universe pulls. The returned Promise resolves when the stream drains and rejects (typed like the buffered method) on a wire or decode error. `options` carries the same optional builder parameters and `timeoutMs` as the buffered method; the `callback` is the trailing argument. */
  corporateActionSplitStream(symbol: string, startDate: string, endDate: string, options: CorporateActionSplitOptions | undefined | null, callback: (rows: Array<Split>, columns: ColumnPresence) => void): Promise<void>
  /** Run the `corporateActionSplit` query and return the rows together with the columns the response's wire carried, so a projected Arrow-IPC frame is drivable from a live call. Same parameters and result rows as the `corporateActionSplit` method; the returned object adds `presentColumns` (the schema columns the wire sent, in schema order), `symbol` (the root every row shares, set for option and index history and single-symbol snapshot responses), and `symbols` (the per-row roots when the rows span several, as in a multi-symbol snapshot or a flat file). Feed them to `splitToArrowIpcProjected` for a terminal-exact columnar export that omits the columns the wire omitted and attributes each row to its symbol. */
  corporateActionSplitWithColumns(symbol: string, startDate: string, endDate: string, options?: CorporateActionSplitOptions | undefined | null): Promise<SplitWithColumns>
}

/**
 * napi handle to a live pull-based Arrow `RecordBatch` reader.
 *
 * Yields each batch as an Arrow IPC `Buffer` from [`Self::next_ipc`]; the
 * JS wrapper decodes it with apache-arrow. The core [`RecordBatchStream`]
 * is held behind a bare `Arc`: its methods take `&self` (the internal queue
 * lock is released across the blocking wait), so [`Self::close`] can signal
 * shutdown via [`RecordBatchStream::close_shared`] CONCURRENTLY with a
 * blocking pull in flight on a worker thread — no handle-level lock for the
 * two to contend on, so close never deadlocks against an in-flight pull.
 * The session tears down when the last `Arc` reference drops (the core
 * `Drop` is idempotent with the `close_shared` signal).
 */
export declare class RecordBatchStreamHandle {
  /**
   * Await the next batch as an Arrow IPC `Buffer`, or `null` at clean end
   * of stream (or after close). The pull runs off the Node event loop, so
   * it never blocks the main thread. Internal transport for the
   * `RecordBatchStream` wrapper; consumers iterate the wrapper instead.
   */
  nextIpc(): Promise<Buffer | null>
  /**
   * The fixed schema as a schema-only Arrow IPC `Buffer`, so the JS
   * wrapper can expose `.schema` before the first batch arrives.
   */
  schemaIpc(): Buffer
  /**
   * Number of batches dropped so far under the `dropOldest` backpressure
   * policy. Always `0` under `block` (the default).
   */
  get dropped(): number
  /**
   * Close the stream: unsubscribe and tear the streaming session down.
   * Idempotent; subsequent pulls return `null`.
   */
  close(): void
}

/**
 * JS-visible `SecType` (frozen security-type enum). Construction
 * happens via the four named factories: `SecType.stock()`,
 * `SecType.option()`, `SecType.index()`, `SecType.rate()`. Returns
 * flow into `secType.fullTrades()` /
 * `secType.fullOpenInterest()` to build a full-stream
 * `Subscription`.
 */
export declare class SecType {
  /** `SecType.stock()` — equity-side full-stream constructor. */
  static stock(): SecType
  /** `SecType.option()` — option-side full-stream constructor. */
  static option(): SecType
  /** `SecType.index()` — index-side full-stream constructor. */
  static index(): SecType
  /** `SecType.rate()` — rate-side full-stream constructor. */
  static rate(): SecType
  /** Full-stream Trade subscription for this security type. */
  fullTrades(): Subscription
  /** Full-stream OpenInterest subscription for this security type. */
  fullOpenInterest(): Subscription
  /** Symbolic name (`"STOCK"`, `"OPTION"`, `"INDEX"`, `"RATE"`). */
  get name(): string
  /**
   * String rendering for `console.log` / template literals. Returns
   * the symbolic name (`"OPTION"`), matching the Python `SecType`
   * `__str__`. Without it a `SecType` instance prints as an opaque
   * `SecType {}` because its getters do not surface on inspection.
   */
  toString(): string
}

/**
 * Standalone streaming-only client.
 *
 * Opens ONLY the streaming TLS transport, no historical data channel, no
 * Nexus HTTP authentication. Use when a parallel market-data process is
 * already running in the same environment and you need to stream
 * without the bundled `Client` taking over the Nexus session
 * at connect time.
 *
 * ```ts
 * import { StreamingClient, Contract } from "thetadatadx-ts";
 * const streaming = StreamingClient.connectFromFile("creds.txt");
 * await streaming.startStreaming((event) => console.log(event.kind, event));
 * streaming.subscribe(Contract.stock("AAPL").quote());
 * // ... events arrive on the Node main thread ...
 * streaming.stopStreaming();
 * ```
 */
export declare class StreamingClient {
  /**
   * Allocate a standalone streaming handle with a `Credentials` handle.
   * Streaming only — opens no historical data channel and issues no
   * Nexus request. Pass an optional `Config` (`dev` / `stage` /
   * `production`, plus any tuned streaming / reconnect setters) to override the
   * production-default endpoint. The streaming TLS connection opens on the
   * first `startStreaming` call.
   *
   * The config is snapshot at construction time: the `Config` handle
   * may be reused or mutated afterward without affecting this client.
   */
  static connect(creds: Credentials, config?: Config | undefined | null): StreamingClient
  /**
   * Allocate a standalone streaming handle with a credentials file (line 1 =
   * email, line 2 = password). Convenience wrapper over
   * `Credentials.fromFile` + `connect`. Pass an optional `Config` to
   * override the production-default endpoint.
   */
  static connectFromFile(path: string, config?: Config | undefined | null): StreamingClient
  /**
   * Start streaming and register a JS callback for incoming events.
   *
   * Opens the streaming connection and begins delivering events. Each typed
   * streaming event is delivered to your `callback(event)` on the Node main
   * thread, so the callback may use any JS API safely. Rust-side delivery
   * panics are isolated and counted by `panicCount()`; a JavaScript
   * exception follows Node's normal exception handling.
   *
   * Backpressure: a slow callback first fills a bounded delivery queue
   * and then the event ring behind it, at which point the newest incoming
   * events are dropped and counted by `droppedEventCount()` while
   * `ringOccupancy()` reports the in-flight depth. Watch those two
   * signals to detect a callback that cannot keep up. The receive path
   * is never blocked by a slow callback, so the upstream connection
   * stays healthy regardless of callback speed.
   */
  startStreaming(callback: ((arg: StreamEvent) => void)): Promise<void>
  /**
   * Whether the streaming TLS connection is currently open. Returns `false`
   * when the dispatcher thread has panicked — no events are arriving
   * even though the TLS slot is still populated.
   */
  isStreaming(): boolean
  /**
   * Whether the streaming session is currently authenticated. Distinct from
   * `isStreaming()`: the TLS slot can hold a client whose authenticated
   * flag has flipped to `false` after a server disconnect, before the
   * application has issued `reconnect()`. A panicked dispatcher also
   * folds back to `false` here.
   */
  isAuthenticated(): boolean
  /**
   * Polymorphic subscribe — primary fluent entry point. Accepts the
   * `Subscription` value returned by `Contract.quote()` /
   * `Contract.trade()` / `Contract.openInterest()` (per-contract scope)
   * or by `SecType.option().fullTrades()` /
   * `SecType.option().fullOpenInterest()` (full-stream scope).
   */
  subscribe(sub: Subscription): void
  /**
   * Bulk-subscribe an array of `Subscription` values. Stops at the first
   * error and returns it; previously-installed subscriptions are NOT
   * rolled back.
   */
  subscribeMany(subs: Array<Subscription>): void
  /** Polymorphic unsubscribe — fluent counterpart to `subscribe(sub)`. */
  unsubscribe(sub: Subscription): void
  /** Bulk-unsubscribe an array of `Subscription` values. */
  unsubscribeMany(subs: Array<Subscription>): void
  /**
   * Snapshot of per-contract subscriptions on the live session as an
   * array of `{ kind, contract }` objects (matching the unified
   * client's `activeSubscriptions()` projection). Throws when
   * streaming has not started.
   */
  activeSubscriptions(): any
  /**
   * Snapshot of full-stream subscriptions (e.g. `OPTION` /
   * `full_trades`). Each entry has the same `{ kind, contract }` shape
   * as the unified client's `activeFullSubscriptions()`, where `kind` is
   * `"full_trades"` / `"full_open_interest"` and `contract` carries the
   * wire-level security type. Quote is never a valid full-stream kind,
   * so any such row is dropped. Throws when streaming has not started.
   */
  activeFullSubscriptions(): any
  /**
   * Count of streaming events the TLS reader could not publish into the
   * event ring because the consumer fell behind, across every session this
   * handle has run. A `reconnect()` rebuilds the inner client; the drops
   * the previous session recorded stay in the total. Returned as `bigint`
   * for the full 64-bit unsigned range.
   */
  droppedEventCount(): bigint
  /**
   * Point-in-time count of events published into the ring but not yet
   * drained into your callback — the in-flight depth between the I/O
   * thread and the dispatcher. The leading back-pressure signal: rises
   * before `droppedEventCount()` moves. Returns `0n` when no session is
   * live.
   */
  ringOccupancy(): bigint
  /**
   * Configured capacity of the event ring in slots (a power of two) —
   * the fixed denominator for `ringOccupancy()`. Returns `0n` when no
   * session is live.
   */
  ringCapacity(): bigint
  /**
   * Cumulative count of user-callback panics caught at the per-event
   * isolation boundary. A panic is caught, recorded here, and does not
   * stop event delivery. Returned as `bigint` for the full 64-bit unsigned range.
   */
  panicCount(): bigint
  /**
   * Milliseconds since the most recent inbound streaming frame of any
   * kind (data tick, heartbeat, control), or `null` when no session is
   * live or no frame has been received yet. The operator-facing
   * staleness clock.
   */
  millisSinceLastEvent(): bigint | null
  /**
   * UNIX-nanosecond receive timestamp of the most recent inbound
   * streaming frame of any kind. Returns `0n` when no session is live or
   * no frame has been received yet.
   */
  lastEventReceivedAtUnixNanos(): bigint
  /**
   * Address (`host:port`) of the streaming server the current session is
   * connected to, following the session across auto-reconnects. `null`
   * when no session is live.
   */
  lastConnectedAddr(): string | null
  /**
   * Stop streaming and clear the registered callback. Same
   * explicit-handoff semantics as the unified client: to resume after
   * this returns, call `startStreaming(callback)` again with a freshly
   * bound function; `reconnect()` throws because no callback is held.
   */
  stopStreaming(): void
  /**
   * Alias for `stopStreaming`. Mirrors the unified client's split surface
   * where `shutdown` is documented as the terminal stop — on the
   * standalone client both names are equivalent.
   */
  shutdown(): void
  /**
   * Re-open the streaming connection and re-register the previously installed
   * callback. Requires a prior `startStreaming(callback)`; throws
   * otherwise.
   *
   * Saves the active per-contract and full-stream subscriptions against
   * the old session, opens a fresh streaming connection under the previously
   * installed callback, and re-applies the saved subscriptions through
   * the core's paced replay engine. Per-subscription failures surface as
   * a single error naming every contract that did not re-subscribe — the
   * streaming session itself is already up at that point. A retry after a
   * failed reconnect replays the subscriptions the failed attempt saved.
   */
  reconnect(): Promise<void>
  /**
   * Block until every superseded streaming session's event-ring consumer
   * has finished firing the registered callback. Resolves `true` once
   * all retired generations have drained, `false` on timeout. Polls at
   * 1 ms cadence on a worker so the Node event loop stays free.
   */
  awaitDrain(timeoutMs: number): Promise<boolean>
}

/**
 * User-facing real-time-streaming sub-namespace returned by the
 * `client.stream` getter.
 *
 * Shares the parent client's streaming service and its registered streaming
 * callback, so `startStreaming`, `stopStreaming`, `reconnect`, and the
 * subscription methods observe the same registration the unified client
 * does.
 */
export declare class StreamView {
  /**
   * Whether the live streaming session is currently authenticated.
   *
   * Distinct from `isStreaming()`: the session can be live yet briefly
   * unauthenticated mid-reconnect (the authenticated flag is cleared on
   * disconnect and restored on a successful re-auth). Returns `false`
   * before `startStreaming` and after `stopStreaming`. The value
   * matches every other binding (C ABI, Python, C++).
   */
  isAuthenticated(): boolean
  /**
   * Cumulative count of streaming events that were dropped because the
   * callback fell behind and the in-flight buffer was full.
   *
   * The value matches every other binding (C ABI, Python, C++), and it
   * counts every session this client has run: `stopStreaming()` and
   * `reconnect()` retire the session, and the drops it recorded stay in
   * the total.
   *
   * Returned as `bigint` so it can represent the full 64-bit unsigned range
   * (Number would top out at 2^53).
   */
  droppedEventCount(): bigint
  /**
   * Point-in-time count of streaming events published into the
   * event ring but not yet drained into your callback — the
   * in-flight depth between the I/O thread and the dispatcher.
   *
   * The leading back-pressure signal: `droppedEventCount()` only
   * moves AFTER data has been lost, while a rising occupancy that
   * approaches `ringCapacity()` predicts those drops while there
   * is still time to react. Sampling never blocks the feed; poll
   * it from your own code at any cadence.
   *
   * The value matches every other binding (C ABI, Python, C++).
   * Returns `0n` before `startStreaming` and after `stopStreaming`.
   * Returned as `bigint` for shape-consistency with the other
   * streaming counters.
   */
  ringOccupancy(): bigint
  /**
   * Configured capacity of the streaming event ring in slots (the
   * `streamingRingSize` setting, a power of two).
   *
   * The fixed denominator for `ringOccupancy()`: when the
   * occupancy sample approaches this value the ring is saturating
   * and further events will be dropped (counted by
   * `droppedEventCount()`). Returns `0n` before `startStreaming`
   * and after `stopStreaming`. Returned as `bigint` for
   * shape-consistency with the other streaming counters.
   */
  ringCapacity(): bigint
  /**
   * Milliseconds since the most recent inbound streaming frame of
   * any kind (data tick, heartbeat, control), or `null` when
   * streaming has not started or no frame has been received yet.
   *
   * The operator-facing staleness clock: a healthy session stays in
   * the low hundreds of milliseconds (the upstream heartbeats even
   * when no market data flows), so a steadily growing value is the
   * earliest external signal of a dead or wedged connection.
   */
  millisSinceLastEvent(): bigint | null
  /**
   * UNIX-nanosecond receive timestamp of the most recent inbound
   * streaming frame of any kind. Returns `0n` when streaming has
   * not started or no frame has been received yet. Raw feed for
   * `millisSinceLastEvent`, exposed for callers correlating against
   * their own pipeline timestamps.
   */
  lastEventReceivedAtUnixNanos(): bigint
  /**
   * Address (`host:port`) of the streaming server the current
   * session is connected to, following the session across
   * auto-reconnects. `null` when streaming has not started.
   */
  lastConnectedAddr(): string | null
  /**
   * Cumulative count of user-callback panics caught at the per-event
   * isolation boundary since the current stream started.
   *
   * A panic in the callback is caught, recorded here, and does not
   * stop event delivery — the next event continues normally. The
   * value matches every other binding (C ABI, Python, C++).
   *
   * Returned as `bigint` so it can represent the full 64-bit unsigned range
   * (Number would top out at 2^53).
   */
  panicCount(): bigint
  /**
   * Snapshot of full-stream subscriptions (e.g. `OPTION` /
   * `full_trades`, `OPTION` / `full_open_interest`).
   *
   * Each entry has the same `{ kind, contract }` shape returned by
   * `activeSubscriptions()`, where `kind` is one of
   * `"full_trades"` / `"full_open_interest"` and `contract` carries
   * the wire-level security type (`"OPTION"`, `"STOCK"`, ...).
   * Quote is never a valid full-stream kind on the streaming wire, so
   * any such row from the core is dropped from the projection.
   * Throws when streaming has not started.
   */
  activeFullSubscriptions(): any
  /**
   * Start streaming and register a JS callback for incoming events.
   *
   * Each typed streaming event is delivered to your
   * `callback(event)` on the Node main thread, so the
   * callback may use any JS API safely. Rust-side delivery
   * panics are isolated and counted by `panicCount()`; a
   * JavaScript exception follows Node's normal exception
   * handling.
   *
   * Backpressure: a slow callback first fills a bounded
   * delivery queue and then the event ring behind it, at
   * which point the newest incoming events are dropped and counted by
   * `droppedEventCount()` while `ringOccupancy()` reports the
   * in-flight depth. Watch those two signals to detect a
   * callback that cannot keep up. The receive path is never
   * blocked by a slow callback, so the upstream connection
   * stays healthy regardless of callback speed.
   */
  startStreaming(callback: ((arg: StreamEvent) => void)): Promise<void>
  /** Whether the streaming connection is active. */
  isStreaming(): boolean
  /** Get a snapshot of currently active subscriptions. */
  activeSubscriptions(): any
  /**
   * Reconnect streaming and re-register the previously installed callback.
   *
   * Requires a prior `startStreaming(callback)`; throws if
   * no callback is registered. All active subscriptions are
   * restored on the new connection. If some subscriptions
   * cannot be restored, the reconnect still completes for
   * the rest and the failures are reported through the
   * callback.
   *
   * # Callback lifetime across `stopStreaming`
   *
   * `stopStreaming()` and `shutdown()` clear the registered
   * callback. To resume streaming on this client after
   * `stopStreaming()`, you MUST call `startStreaming(callback)`
   * again with a freshly bound function; `reconnect()` throws
   * because no callback is held.
   *
   * This explicit-handoff model matches the C++ wrapper's RAII
   * destructor and the Python `with` block's `__exit__`: the
   * resource (the JS callback handle) is cleared at the same
   * scope boundary the application observes. The unified C API
   * preserves the callback across stop/reconnect, but the
   * TypeScript and Python bindings deliberately diverge to enforce
   * the explicit handoff and avoid retaining captured references
   * past a teardown the caller has already observed.
   */
  reconnect(): Promise<void>
  /**
   * Stop streaming while keeping the market-data client usable.
   *
   * Clears the registered callback. To resume streaming, start streaming again with a freshly bound callback -- reconnect will fail because no callback is held. See the reconnect docs for the rationale: the callback is released at the same scope boundary the application observes, so a stopped session never retains a captured reference past a teardown the caller has already seen.
   */
  stopStreaming(): void
  /**
   * Shut down the streaming connection.
   *
   * On the Python and TypeScript bindings, this clears the registered callback (same explicit-handoff semantics as stopping the stream); reconnect will then fail until the caller starts streaming again with a freshly bound callback. The C++ binding preserves the underlying connection's behaviour.
   */
  shutdown(): void
  /** Block until the previous streaming session's consumer thread has finished firing the registered callback. Returns true if the drain completed within the timeout, false otherwise. */
  awaitDrain(timeoutMs: number): Promise<boolean>
  /**
   * Polymorphic subscribe — primary fluent entry point. Accepts the
   * `Subscription` value returned by `Contract.quote()` /
   * `Contract.trade()` / `Contract.openInterest()` (per-contract
   * scope) or by `SecType.option().fullTrades()` /
   * `SecType.option().fullOpenInterest()` (full-stream scope).
   */
  subscribe(sub: Subscription): void
  /**
   * Bulk-subscribe an array of `Subscription` values. Stops at the
   * first error and returns it; previously-installed subscriptions
   * are NOT rolled back.
   */
  subscribeMany(subs: Array<Subscription>): void
  /** Polymorphic unsubscribe — fluent counterpart to `subscribe(sub)`. */
  unsubscribe(sub: Subscription): void
  /** Bulk-unsubscribe an array of `Subscription` values. */
  unsubscribeMany(subs: Array<Subscription>): void
}

/**
 * Typed market-data subscription.
 *
 * Returned by `Contract.quote()` / `.trade()` / `.openInterest()`
 * (per-contract scope) and by `SecType.option().fullTrades()` /
 * `.fullOpenInterest()` (full-stream scope). Pass to
 * `client.subscribe(sub)` or `client.subscribeMany([...])`.
 */
export declare class Subscription {
  /**
   * One of `"quote"`, `"trade"`, `"open_interest"`,
   * `"market_value"`, `"full_trades"`, `"full_open_interest"` — the
   * wire-level kind.
   */
  get kind(): string
  /** `true` for full-stream (security-type-scoped) subscriptions. */
  get isFull(): boolean
  /**
   * The bound contract for per-contract subscriptions, `null` for
   * full-stream subscriptions.
   */
  get contract(): ContractRef | null
  /**
   * The security type for full-stream subscriptions, `null` for
   * per-contract subscriptions.
   */
  get secType(): SecType | null
  /**
   * String rendering for `console.log` / template literals, e.g.
   * `"Subscription(Trade, SPY OPTION 20261218 C 550)"` or
   * `"Subscription(full Trades, OPTION)"`. Mirrors the Python
   * `Subscription` `__repr__`. Without it a `Subscription` prints as
   * an opaque `Subscription {}` because its getters do not surface on
   * inspection.
   */
  toString(): string
}

/**
 * Cross-language lookup-table namespace. Exposes the static condition,
 * exchange, calendar, timestamp, and sequence helpers as `Util.*` static
 * methods so the JS surface mirrors the Python / C++ / C ABI utility sets.
 */
export declare class Util {
  /**
   * Symbolic name for a trade `condition` code (e.g. `0` -> `"REGULAR"`).
   * Returns `"UNKNOWN"` for codes outside the table.
   */
  static conditionName(code: number): string
  /** Human-readable description for a trade `condition` code. */
  static conditionDescription(code: number): string
  /** Whether a trade `condition` code marks a trade cancellation. */
  static isCancel(code: number): boolean
  /**
   * Whether a trade with this `condition` code contributes to the
   * running session volume.
   */
  static updatesVolume(code: number): boolean
  /** Symbolic name for a quote `condition` code. */
  static quoteConditionName(code: number): string
  /** Human-readable description for a quote `condition` code. */
  static quoteConditionDescription(code: number): string
  /** Whether a quote `condition` code marks a firm (binding) quote. */
  static isFirm(code: number): boolean
  /** Whether a quote `condition` code marks a trading halt. */
  static isHalted(code: number): boolean
  /**
   * Symbolic name for an `exchange` code (e.g. `3` ->
   * `"NewYorkStockExchange"`).
   */
  static exchangeName(code: number): string
  /**
   * Short exchange symbol for an `exchange` code (e.g. `3` ->
   * `"NYSE"`).
   */
  static exchangeSymbol(code: number): string
  /**
   * Vendor vocabulary text for a calendar-day `status` code (`0` ->
   * `"open"`, `1` -> `"early_close"`, `2` -> `"full_close"`, `3` ->
   * `"weekend"`). Returns the literal `"UNKNOWN"` for codes outside
   * the table.
   */
  static calendarStatusName(code: number): string
  /**
   * Name of the disconnect `reason` a reconnect callback receives (`12`
   * -> `"TooManyRequests"`), the name a disconnect event's `reasonName`
   * gives the same code. Returns `"Unspecified"` for codes outside the
   * table.
   */
  static reconnectReasonName(code: number): string
  /**
   * Combine an Eastern-Time `YYYYMMDD` date and milliseconds-of-day
   * into Unix epoch milliseconds (UTC, DST-aware) as a JS BigInt.
   * Usable with any `(date, *_ms_of_day)` pair on the tick structs.
   * Returns `null` when `date` is absent (`0`) or either input is out
   * of domain. BigInt matches the `*TimestampMs` tick accessors so the
   * epoch domain is uniform.
   */
  static timestampMs(date: number, msOfDay: number): bigint | null
  /**
   * Convert a signed wire-encoded trade-sequence value to its unsigned
   * monotonic form. Accepts a JS BigInt in the **32-bit signed wire
   * range** (`-2_147_483_648 ..= 2_147_483_647`); the upstream feed
   * encodes trade sequences as a 32-bit signed integer. Returns a JS
   * BigInt because the unsigned monotonic sequence id can exceed
   * `Number.MAX_SAFE_INTEGER`. Inputs outside the wire range throw so
   * silent coercion cannot produce a look-correct-but-wrong sequence id
   * downstream.
   */
  static sequenceSignedToUnsigned(signedValue: bigint): bigint
  /**
   * Convert an unsigned monotonic trade-sequence value back to its
   * signed wire encoding. Accepts a JS BigInt in the unsigned wire
   * range (`0 ..= 2^32 - 1`); returns a JS BigInt for symmetry with
   * `sequenceSignedToUnsigned`. Negative inputs and inputs above the
   * wire range throw; the unsigned monotonic sequence id is always
   * non-negative and never wider than the 32-bit wire range.
   */
  static sequenceUnsignedToSigned(unsignedValue: bigint): bigint
}

/**
 * Tuning knobs for `StreamView.batches(options?)`. Each field maps to a
 * builder setter; `None` keeps the production default. napi renders this as
 * a TypeScript object `{ batchSize?, lingerMs?, backpressure?, capacity? }`,
 * which is the documented call form. The prior positional parameters threw a
 * coercion error when a caller passed that documented options object.
 */
export interface BatchesOptions {
  batchSize?: number
  lingerMs?: number
  backpressure?: string
  capacity?: number
}

/**
 * Calendar day. Market open/close schedule.
 *
 * `status` carries the vendor's own day-type vocabulary (`open` / `early_close` / `full_close` / `weekend`); unknown wire text fails decode loudly rather than degrading to a sentinel. `date` is `0` on the single-row `calendar_on_date` / `calendar_open_today` responses, where the server omits the date column.
 */
export interface CalendarDay {
  date: number
  openTime: number
  closeTime: number
  status: string
}

/**
 * Resolve a `CalendarDay` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `calendarDayToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function calendarDayPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `CalendarDay` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `calendarDayPresentColumns` + `calendarDayToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function calendarDayToArrowIpc(rows: Array<CalendarDay>): Buffer

/**
 * Serialise a `CalendarDay` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `calendarDayPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `calendarDayToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function calendarDayToArrowIpcProjected(rows: Array<CalendarDay>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `calendarDayToArrowIpcProjected`.
 */
export interface CalendarDayWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<CalendarDay>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/**
 * Optional parameters for the `calendarOnDate` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface CalendarOnDateOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `calendarOpenToday` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface CalendarOpenTodayOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `calendarYear` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface CalendarYearOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Inline authentication + environment for [`Client::connectWith`].
 *
 * The API key is a first-class field, distinct from the email +
 * password pair and from the `credentialsFile` path. Exactly one
 * authentication field must be set; [`Self::resolve`] enforces this and
 * rejects a conflict before any network round-trip.
 */
export interface ClientConnectOptions {
  /** Inline API key — the primary, directly-passed auth field. */
  apiKey?: string
  /**
   * Source the API key strictly from the `THETADATA_API_KEY`
   * environment variable (set to `true` to select this source). Strict,
   * with no file fallback: an unset or whitespace-only value is a
   * configuration error. For the env-or-file convenience use
   * `apiKeyFromDotenv`.
   */
  apiKeyFromEnv?: boolean
  /** Source the credential from a `.env`-format file at this path. */
  apiKeyFromDotenv?: string
  /** Inline account email, paired with `password`. */
  email?: string
  /** Inline account password, paired with `email`. */
  password?: string
  /**
   * Path to a two-line `creds.txt` file (line 1 = email, line 2 =
   * password).
   */
  credentialsFile?: string
  /**
   * Market-data environment selector (`"PROD"` / `"STAGE"`,
   * case-insensitive). Defaults to production. The market-data and
   * streaming channels are selected independently. For full host-level
   * control, build a `Config` and use `Client.connect(creds, config)`.
   */
  marketDataType?: string
  /**
   * Streaming environment selector (`"PROD"` / `"STAGE"` / `"DEV"`,
   * case-insensitive). Defaults to production. Selected independently of
   * the market-data channel.
   */
  streamingType?: string
}

/**
 * The columns a streamed chunk's wire carried and the root each row belongs
 * to: the second argument of every `<method>Stream` callback. Pass
 * `presentColumns`, `symbol` and `symbols` to `<tick>ToArrowIpcProjected` for
 * a terminal-exact columnar export of the chunk.
 */
export interface ColumnPresence {
  /** The schema-column names the chunk's wire carried, in schema order. */
  presentColumns: Array<string>
  /**
   * The root every row of the chunk shares, as in option and index
   * history or a flat-file chunk inside one root, else `undefined`.
   */
  symbol?: string
  /**
   * One root per row when the chunk's rows span several, else
   * `undefined`.
   */
  symbols?: Array<string>
}

/** Streaming server connection ack (wire code 4). Carries no payload. */
export interface Connected {

}

/**
 * Streaming contract identifier. Surfaced on every decoded streaming data
 * event as `event.quote.contract` / `event.trade.contract` / etc.
 * `secType` is the symbolic uppercase name (`"STOCK"` / `"OPTION"` /
 * `"INDEX"` / `"RATE"`); `right` is `"C"` / `"P"` / `null`;
 * `strike` is the option strike in dollars — the same unit historical
 * rows carry under the same name, so streaming contracts join against
 * historical data directly. `expiration` is a `YYYYMMDD` integer.
 */
export interface Contract {
  symbol: string
  secType: string
  expiration?: number
  right?: string
  strike?: number
  strikeThousandths?: number
}

/** Streaming server assigned a contract id. The `contract` payload carries the full resolved contract (root, sec_type, expiration / strike / right for options). */
export interface ContractAssigned {
  id: number
  contract: Contract
}

/**
 * Optional parameters for the `corporateActionDividend` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface CorporateActionDividendOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `corporateActionSplit` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface CorporateActionSplitOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/** Streaming connection ended. `reason` is the integer disconnect code: the server's own when the server sent a disconnect message (wire code 12), and otherwise the code the client has always reported for the way the connection ended (4 TimedOut for its own read deadline, -1 Unspecified for a socket that closed or failed). Read the resolved reason-name field for its symbolic name, and the cause field for where the disconnect came from. */
export interface Disconnected {
  reason: number
  cause: number
  causeIoErrorKind: string
  causeTimeoutMs: bigint
  /**
   * Resolved disconnect-reason name (e.g. `"TooManyRequests"`,
   * `"InvalidCredentials"`, `"Unspecified"` for unknown codes).
   * Derived from the wire-level `reason` integer.
   */
  reasonName: string
  /**
   * Resolved disconnect-cause name: `"ServerSent"`,
   * `"ClosedByServer"`, `"ReadFailed"`, `"WriteFailed"` or
   * `"ReadTimeout"`. Derived from the `cause` integer.
   */
  causeName: string
}

/**
 * Dividend. One dividend event of a symbol.
 *
 * One row per payment, not per tax-character component, so summing `amount` over a period gives that period's total. Where the source published a payment only as its parts, those parts are returned instead and flagged with `is_component`; a payment is never returned both ways. `event_code` and `distribution_type` carry the vendor's codes as sent, so a code the vendor adds later still decodes.
 */
export interface Dividend {
  announcementDate?: number
  exDividendDate: number
  recordDate: number
  paymentDate: number
  amount?: number
  eventCode: string
  isComponent: boolean
  distributionType: string
}

/**
 * Resolve a `Dividend` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `dividendToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function dividendPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `Dividend` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `dividendPresentColumns` + `dividendToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function dividendToArrowIpc(rows: Array<Dividend>): Buffer

/**
 * Serialise a `Dividend` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `dividendPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `dividendToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function dividendToArrowIpcProjected(rows: Array<Dividend>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `dividendToArrowIpcProjected`.
 */
export interface DividendWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<Dividend>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/**
 * End-of-day tick. Full EOD snapshot with OHLC + quote.
 *
 * The two time columns carry the vendor's v3 field semantics under their v3 names: `created` is when the EOD report was generated (~17:15 ET, NOT a trade time) and `last_trade` is the time of the day's final trade. On a day with no trades the report zero-fills the trade-derived columns: `open` / `high` / `low` / `close` are `0.0` and `last_trade_ms_of_day` is `0`; the quote-side columns still carry the closing NBBO snapshot.
 */
export interface EodTick {
  createdMsOfDay: number
  lastTradeMsOfDay: number
  open: number
  high: number
  low: number
  close: number
  volume: bigint
  count: bigint
  bidSize: number
  bidExchange?: number
  bid: number
  bidCondition?: number
  askSize: number
  askExchange?: number
  ask: number
  askCondition?: number
  date: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `created_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  createdTimestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `last_trade_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  lastTradeTimestampMs?: bigint
}

/**
 * Resolve a `EodTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `eodTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function eodTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `EodTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `eodTickPresentColumns` + `eodTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function eodTickToArrowIpc(rows: Array<EodTick>): Buffer

/**
 * Serialise a `EodTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `eodTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `eodTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function eodTickToArrowIpcProjected(rows: Array<EodTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `eodTickToArrowIpcProjected`.
 */
export interface EodTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<EodTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Wire string enum `ExerciseStyle`. */
export declare const enum ExerciseStyle {
  American = 'american',
  European = 'european',
}

/**
 * Full union Greeks tick -- every Greek the v3 server publishes on the `option_*_greeks_all` endpoints.
 *
 * The vendor's per-order endpoints (`option_*_greeks_first_order`, `_second_order`, `_third_order`) emit strict subsets of these columns and bind to `GreeksFirstOrderTick`, `GreeksSecondOrderTick` and `GreeksThirdOrderTick` respectively. `option_*_greeks_implied_volatility` binds to `IvTick`, and `option_*_greeks_eod` to `GreeksEodTick`.
 */
export interface GreeksAllTick {
  msOfDay: number
  bid: number
  ask: number
  impliedVolatility: number
  delta: number
  gamma: number
  theta: number
  vega: number
  rho: number
  ivError: number
  vanna: number
  charm: number
  vomma: number
  veta: number
  speed: number
  zomma: number
  color: number
  ultima: number
  d1: number
  d2: number
  dualDelta: number
  dualGamma: number
  epsilon: number
  lambda: number
  vera: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  impliedVolSource?: string
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `GreeksAllTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `greeksAllTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function greeksAllTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `GreeksAllTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `greeksAllTickPresentColumns` + `greeksAllTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function greeksAllTickToArrowIpc(rows: Array<GreeksAllTick>): Buffer

/**
 * Serialise a `GreeksAllTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `greeksAllTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `greeksAllTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function greeksAllTickToArrowIpcProjected(rows: Array<GreeksAllTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `greeksAllTickToArrowIpcProjected`.
 */
export interface GreeksAllTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<GreeksAllTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** End-of-day union Greeks tick -- every Greek the v3 server publishes on `option_history_greeks_eod`, paired with the twelve EOD trade/quote context columns (`open`, `high`, `low`, `close`, `volume`, `count`, `bid_size`, `bid_exchange`, `bid_condition`, `ask_size`, `ask_exchange`, `ask_condition`) that identify the daily bar + closing NBBO snapshot the Greeks were calculated against. */
export interface GreeksEodTick {
  msOfDay: number
  open: number
  high: number
  low: number
  close: number
  volume: bigint
  count: bigint
  bidSize: number
  bidExchange?: number
  bid: number
  bidCondition?: number
  askSize: number
  askExchange?: number
  ask: number
  askCondition?: number
  delta: number
  theta: number
  vega: number
  rho: number
  epsilon: number
  lambda: number
  gamma: number
  vanna: number
  charm: number
  vomma: number
  veta: number
  vera: number
  speed: number
  zomma: number
  color: number
  ultima: number
  d1: number
  d2: number
  dualDelta: number
  dualGamma: number
  impliedVolatility: number
  ivError: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  impliedVolSource?: string
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `GreeksEodTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `greeksEodTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function greeksEodTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `GreeksEodTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `greeksEodTickPresentColumns` + `greeksEodTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function greeksEodTickToArrowIpc(rows: Array<GreeksEodTick>): Buffer

/**
 * Serialise a `GreeksEodTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `greeksEodTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `greeksEodTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function greeksEodTickToArrowIpcProjected(rows: Array<GreeksEodTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `greeksEodTickToArrowIpcProjected`.
 */
export interface GreeksEodTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<GreeksEodTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** First-order Greeks tick -- the strict column subset emitted by the vendor's `option_*_greeks_first_order` endpoints (delta / theta / vega / rho / epsilon / lambda) plus the bid/ask quote pair, the IV pair, and the underlying snapshot used to derive each Greek. */
export interface GreeksFirstOrderTick {
  msOfDay: number
  bid: number
  ask: number
  delta: number
  theta: number
  vega: number
  rho: number
  epsilon: number
  lambda: number
  impliedVolatility: number
  ivError: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  impliedVolSource?: string
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `GreeksFirstOrderTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `greeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function greeksFirstOrderTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `GreeksFirstOrderTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `greeksFirstOrderTickPresentColumns` + `greeksFirstOrderTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function greeksFirstOrderTickToArrowIpc(rows: Array<GreeksFirstOrderTick>): Buffer

/**
 * Serialise a `GreeksFirstOrderTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `greeksFirstOrderTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `greeksFirstOrderTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function greeksFirstOrderTickToArrowIpcProjected(rows: Array<GreeksFirstOrderTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `greeksFirstOrderTickToArrowIpcProjected`.
 */
export interface GreeksFirstOrderTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<GreeksFirstOrderTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Second-order Greeks tick -- the strict column subset emitted by the vendor's `option_*_greeks_second_order` endpoints (gamma / vanna / charm / vomma / veta) plus the bid/ask quote pair, the IV pair, and the underlying snapshot. */
export interface GreeksSecondOrderTick {
  msOfDay: number
  bid: number
  ask: number
  gamma: number
  vanna: number
  charm: number
  vomma: number
  veta: number
  impliedVolatility: number
  ivError: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  impliedVolSource?: string
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `GreeksSecondOrderTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `greeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function greeksSecondOrderTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `GreeksSecondOrderTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `greeksSecondOrderTickPresentColumns` + `greeksSecondOrderTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function greeksSecondOrderTickToArrowIpc(rows: Array<GreeksSecondOrderTick>): Buffer

/**
 * Serialise a `GreeksSecondOrderTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `greeksSecondOrderTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `greeksSecondOrderTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function greeksSecondOrderTickToArrowIpcProjected(rows: Array<GreeksSecondOrderTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `greeksSecondOrderTickToArrowIpcProjected`.
 */
export interface GreeksSecondOrderTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<GreeksSecondOrderTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Third-order Greeks tick -- the strict column subset emitted by the vendor's `option_*_greeks_third_order` endpoints (speed / zomma / color / ultima) plus the bid/ask quote pair, the IV pair, and the underlying snapshot. The vendor's third-order schema does not publish `vera`. */
export interface GreeksThirdOrderTick {
  msOfDay: number
  bid: number
  ask: number
  speed: number
  zomma: number
  color: number
  ultima: number
  impliedVolatility: number
  ivError: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  impliedVolSource?: string
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `GreeksThirdOrderTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `greeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function greeksThirdOrderTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `GreeksThirdOrderTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `greeksThirdOrderTickPresentColumns` + `greeksThirdOrderTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function greeksThirdOrderTickToArrowIpc(rows: Array<GreeksThirdOrderTick>): Buffer

/**
 * Serialise a `GreeksThirdOrderTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `greeksThirdOrderTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `greeksThirdOrderTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function greeksThirdOrderTickToArrowIpcProjected(rows: Array<GreeksThirdOrderTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `greeksThirdOrderTickToArrowIpcProjected`.
 */
export interface GreeksThirdOrderTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<GreeksThirdOrderTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Wire string enum `ImpliedVolMethod`. */
export declare const enum ImpliedVolMethod {
  OwnQuote = 'own_quote',
  OutOfTheMoney = 'out_of_the_money',
}

/**
 * Optional parameters for the `indexAtTimePrice` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface IndexAtTimePriceOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `indexFlatFileEOD` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface IndexFlatFileEodOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `indexHistoryEOD` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface IndexHistoryEodOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `indexHistoryOHLC` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface IndexHistoryOhlcOptions {
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `indexHistoryPrice` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface IndexHistoryPriceOptions {
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `indexListDates` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface IndexListDatesOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `indexListSymbols` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface IndexListSymbolsOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/** Streaming index MarketValue tick (wire code 25, index contracts): `ms_of_day`, `date` and `market_price` as the feed sent them; an index has no bid/ask. Per-contract only (no full-stream variant). */
export interface IndexMarketValue {
  contract: Contract
  msOfDay: number
  marketPrice: number
  date: number
  receivedAtNs: bigint
}

/** Index price-at-time tick -- the trade-shaped row the v3 server publishes on `index_at_time_price`. */
export interface IndexPriceAtTimeTick {
  msOfDay: number
  sequence: number
  extCondition1?: number
  extCondition2?: number
  extCondition3?: number
  extCondition4?: number
  condition?: number
  size: number
  exchange?: number
  price: number
  date: number
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
}

/**
 * Resolve a `IndexPriceAtTimeTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `indexPriceAtTimeTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function indexPriceAtTimeTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `IndexPriceAtTimeTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `indexPriceAtTimeTickPresentColumns` + `indexPriceAtTimeTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function indexPriceAtTimeTickToArrowIpc(rows: Array<IndexPriceAtTimeTick>): Buffer

/**
 * Serialise a `IndexPriceAtTimeTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `indexPriceAtTimeTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `indexPriceAtTimeTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function indexPriceAtTimeTickToArrowIpcProjected(rows: Array<IndexPriceAtTimeTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `indexPriceAtTimeTickToArrowIpcProjected`.
 */
export interface IndexPriceAtTimeTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<IndexPriceAtTimeTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/**
 * Optional parameters for the `indexSnapshotMarketValue` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface IndexSnapshotMarketValueOptions {
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `indexSnapshotOHLC` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface IndexSnapshotOhlcOptions {
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `indexSnapshotPrice` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface IndexSnapshotPriceOptions {
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `interestRateHistoryEOD` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface InterestRateHistoryEodOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/** Interest rate tick. End-of-day interest rate (percent). */
export interface InterestRateTick {
  date: number
  rate: number
}

/**
 * Resolve a `InterestRateTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `interestRateTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function interestRateTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `InterestRateTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `interestRateTickPresentColumns` + `interestRateTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function interestRateTickToArrowIpc(rows: Array<InterestRateTick>): Buffer

/**
 * Serialise a `InterestRateTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `interestRateTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `interestRateTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function interestRateTickToArrowIpcProjected(rows: Array<InterestRateTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `interestRateTickToArrowIpcProjected`.
 */
export interface InterestRateTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<InterestRateTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Wire string enum `Interval`. */
export declare const enum Interval {
  Tick = 'tick',
  Ms10 = '10ms',
  Ms100 = '100ms',
  Ms500 = '500ms',
  S1 = '1s',
  S5 = '5s',
  S10 = '10s',
  S15 = '15s',
  S30 = '30s',
  M1 = '1m',
  M5 = '5m',
  M10 = '10m',
  M15 = '15m',
  M30 = '30m',
  H1 = '1h',
}

/**
 * Interval quote tick. The NBBO in effect at one interval.
 *
 * Returned by the quote flat files (`*_flat_file_quote`), which carry one row per interval in which a new quote was reported. Each row holds two times: `interval_ms_of_day`, the interval the row samples, and `quote_ms_of_day`, when the quote in effect at that interval was reported.
 */
export interface IntervalQuoteTick {
  intervalMsOfDay: number
  quoteMsOfDay: number
  bidSize: number
  bidExchange?: number
  bid: number
  bidCondition?: number
  askSize: number
  askExchange?: number
  ask: number
  askCondition?: number
  date: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `interval_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  intervalTimestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `quote_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  quoteTimestampMs?: bigint
}

/**
 * Resolve a `IntervalQuoteTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `intervalQuoteTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function intervalQuoteTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `IntervalQuoteTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `intervalQuoteTickPresentColumns` + `intervalQuoteTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function intervalQuoteTickToArrowIpc(rows: Array<IntervalQuoteTick>): Buffer

/**
 * Serialise a `IntervalQuoteTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `intervalQuoteTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `intervalQuoteTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function intervalQuoteTickToArrowIpcProjected(rows: Array<IntervalQuoteTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `intervalQuoteTickToArrowIpcProjected`.
 */
export interface IntervalQuoteTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<IntervalQuoteTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/**
 * Implied volatility tick.
 *
 * The snapshot variant (`option_snapshot_greeks_implied_volatility`) carries only `ms_of_day`, `implied_volatility`, `iv_error` and `date`; the other fields then read zero.
 */
export interface IvTick {
  msOfDay: number
  bid: number
  bidImpliedVolatility: number
  midpoint: number
  impliedVolatility: number
  ask: number
  askImpliedVolatility: number
  ivError: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `IvTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `ivTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function ivTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `IvTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `ivTickPresentColumns` + `ivTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function ivTickToArrowIpc(rows: Array<IvTick>): Buffer

/**
 * Serialise a `IvTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `ivTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `ivTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function ivTickToArrowIpcProjected(rows: Array<IvTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `ivTickToArrowIpcProjected`.
 */
export interface IvTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<IvTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Streaming login succeeded. `permissions` is the server's opaque bundle string; diagnostic metadata only; for feature gating use the Nexus REST subscription tiers. */
export interface LoginSuccess {
  permissions: string
}

/** Streaming market-close signal (wire code 32). Carries no payload. */
export interface MarketClose {

}

/** Streaming market-open signal (wire code 30). Carries no payload. */
export interface MarketOpen {

}

/** Streaming MarketValue tick (wire code 25). A calculated theoretical market value derived from the real-time bid/ask; `market_bid` / `market_ask` are the quote bid/ask after a size-imbalance + spread-aware nudge, `market_price` is their integer midpoint. Per-contract only (no full-stream variant). */
export interface MarketValue {
  contract: Contract
  msOfDay: number
  marketBid: number
  marketAsk: number
  marketPrice: number
  date: number
  receivedAtNs: bigint
}

/** Market value tick -- quoted bid/ask/price for a symbol. */
export interface MarketValueTick {
  msOfDay: number
  marketBid: number
  marketAsk: number
  marketPrice: number
  date: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
}

/**
 * Resolve a `MarketValueTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `marketValueTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function marketValueTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `MarketValueTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `marketValueTickPresentColumns` + `marketValueTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function marketValueTickToArrowIpc(rows: Array<MarketValueTick>): Buffer

/**
 * Serialise a `MarketValueTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `marketValueTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `marketValueTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function marketValueTickToArrowIpcProjected(rows: Array<MarketValueTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `marketValueTickToArrowIpcProjected`.
 */
export interface MarketValueTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<MarketValueTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/**
 * OHLC tick. Aggregated bar data including SIP-rule VWAP.
 *
 * `stock_history_ohlc`, `option_history_ohlc` and `index_history_ohlc` carry every column. The snapshot variants (`*_snapshot_ohlc`) omit `vwap`, which then reads `0.0`, as `volume` and `count` read `0` on quote-only intraday bars.
 */
export interface OhlcTick {
  msOfDay: number
  open: number
  high: number
  low: number
  close: number
  volume: bigint
  count: bigint
  vwap: number
  date: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
}

/**
 * Resolve a `OhlcTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `ohlcTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function ohlcTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `OhlcTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `ohlcTickPresentColumns` + `ohlcTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function ohlcTickToArrowIpc(rows: Array<OhlcTick>): Buffer

/**
 * Serialise a `OhlcTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `ohlcTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `ohlcTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function ohlcTickToArrowIpcProjected(rows: Array<OhlcTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `ohlcTickToArrowIpcProjected`.
 */
export interface OhlcTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<OhlcTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Streaming OHLCVC bar. */
export interface Ohlcvc {
  contract: Contract
  msOfDay: number
  open: number
  high: number
  low: number
  close: number
  volume: bigint
  count: bigint
  date: number
  receivedAtNs: bigint
}

/** Streaming OpenInterest tick. */
export interface OpenInterest {
  contract: Contract
  msOfDay: number
  openInterest: number
  date: number
  receivedAtNs: bigint
}

/** Open interest tick. */
export interface OpenInterestTick {
  msOfDay: number
  openInterest: number
  date: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
}

/**
 * Resolve a `OpenInterestTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `openInterestTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function openInterestTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `OpenInterestTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `openInterestTickPresentColumns` + `openInterestTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function openInterestTickToArrowIpc(rows: Array<OpenInterestTick>): Buffer

/**
 * Serialise a `OpenInterestTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `openInterestTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `openInterestTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function openInterestTickToArrowIpcProjected(rows: Array<OpenInterestTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `openInterestTickToArrowIpcProjected`.
 */
export interface OpenInterestTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<OpenInterestTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/**
 * Optional parameters for the `optionAtTimeQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionAtTimeQuoteOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionAtTimeTrade` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionAtTimeTradeOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/** Option contract. Contract specification. */
export interface OptionContract {
  symbol: string
  expiration: number
  strike: number
  right: string
}

/**
 * Resolve a `OptionContract` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `optionContractToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function optionContractPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `OptionContract` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `optionContractPresentColumns` + `optionContractToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function optionContractToArrowIpc(rows: Array<OptionContract>): Buffer

/**
 * Serialise a `OptionContract` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `optionContractPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `optionContractToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function optionContractToArrowIpcProjected(rows: Array<OptionContract>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `optionContractToArrowIpcProjected`.
 */
export interface OptionContractWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<OptionContract>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/**
 * Optional parameters for the `optionFlatFileEOD` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionFlatFileEodOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionFlatFileOpenInterest` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionFlatFileOpenInterestOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionFlatFileQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionFlatFileQuoteOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionFlatFileTradeQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionFlatFileTradeQuoteOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryBinomialGreeksAll` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryBinomialGreeksAllOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /** Where each contract's implied volatility comes from: `own_quote` uses the contract's own midpoint, `out_of_the_money` the out-of-the-money option at the same strike, which smooths deep in-the-money Greeks. `out_of_the_money` requires `strike=*` and `right=both`, and an `interval` on history requests. Defaults to `own_quote`, matching the terminal, which sends `own_quote` when the value is omitted. Accepted values: `own_quote`, `out_of_the_money`. */
  impliedVolMethod?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryBinomialGreeksEOD` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryBinomialGreeksEodOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** When true, use the NBBO-derived underlyer price as the Greeks input instead of the last trade. */
  underlyerUseNbbo?: boolean
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Selects the option price used in the Greeks calculation: true uses the midpoint of the closing NBBO, false uses the last trade price. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  optionUseNbbo?: boolean
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /** Where each contract's implied volatility comes from: `own_quote` uses the contract's own midpoint, `out_of_the_money` the out-of-the-money option at the same strike, which smooths deep in-the-money Greeks. `out_of_the_money` requires `strike=*` and `right=both`, and an `interval` on history requests. Defaults to `own_quote`, matching the terminal, which sends `own_quote` when the value is omitted. Accepted values: `own_quote`, `out_of_the_money`. */
  impliedVolMethod?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryBinomialGreeksFirstOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryBinomialGreeksFirstOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /** Where each contract's implied volatility comes from: `own_quote` uses the contract's own midpoint, `out_of_the_money` the out-of-the-money option at the same strike, which smooths deep in-the-money Greeks. `out_of_the_money` requires `strike=*` and `right=both`, and an `interval` on history requests. Defaults to `own_quote`, matching the terminal, which sends `own_quote` when the value is omitted. Accepted values: `own_quote`, `out_of_the_money`. */
  impliedVolMethod?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryBinomialGreeksSecondOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryBinomialGreeksSecondOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /** Where each contract's implied volatility comes from: `own_quote` uses the contract's own midpoint, `out_of_the_money` the out-of-the-money option at the same strike, which smooths deep in-the-money Greeks. `out_of_the_money` requires `strike=*` and `right=both`, and an `interval` on history requests. Defaults to `own_quote`, matching the terminal, which sends `own_quote` when the value is omitted. Accepted values: `own_quote`, `out_of_the_money`. */
  impliedVolMethod?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryBinomialGreeksThirdOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryBinomialGreeksThirdOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /** Where each contract's implied volatility comes from: `own_quote` uses the contract's own midpoint, `out_of_the_money` the out-of-the-money option at the same strike, which smooths deep in-the-money Greeks. `out_of_the_money` requires `strike=*` and `right=both`, and an `interval` on history requests. Defaults to `own_quote`, matching the terminal, which sends `own_quote` when the value is omitted. Accepted values: `own_quote`, `out_of_the_money`. */
  impliedVolMethod?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryBinomialTradeGreeksAll` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryBinomialTradeGreeksAllOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** When true, the underlying price for a current-day query is looked up with 1-second precision instead of millisecond precision, which answers faster. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  perfBoostIntraday?: boolean
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryBinomialTradeGreeksFirstOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryBinomialTradeGreeksFirstOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** When true, the underlying price for a current-day query is looked up with 1-second precision instead of millisecond precision, which answers faster. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  perfBoostIntraday?: boolean
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryBinomialTradeGreeksSecondOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryBinomialTradeGreeksSecondOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** When true, the underlying price for a current-day query is looked up with 1-second precision instead of millisecond precision, which answers faster. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  perfBoostIntraday?: boolean
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryBinomialTradeGreeksThirdOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryBinomialTradeGreeksThirdOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** When true, the underlying price for a current-day query is looked up with 1-second precision instead of millisecond precision, which answers faster. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  perfBoostIntraday?: boolean
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryEOD` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryEodOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryGreeksAll` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryGreeksAllOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryGreeksEOD` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryGreeksEodOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** When true, use the NBBO-derived underlyer price as the Greeks input instead of the last trade. */
  underlyerUseNbbo?: boolean
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Selects the option price used in the Greeks calculation: true uses the midpoint of the closing NBBO, false uses the last trade price. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  optionUseNbbo?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryGreeksFirstOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryGreeksFirstOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryGreeksImpliedVolatility` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryGreeksImpliedVolatilityOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryGreeksSecondOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryGreeksSecondOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryGreeksThirdOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryGreeksThirdOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryOHLC` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryOhlcOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryOpenInterest` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryOpenInterestOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryQuoteOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryTradeGreeksAll` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryTradeGreeksAllOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** When true, the underlying price for a current-day query is looked up with 1-second precision instead of millisecond precision, which answers faster. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  perfBoostIntraday?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryTradeGreeksFirstOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryTradeGreeksFirstOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** When true, the underlying price for a current-day query is looked up with 1-second precision instead of millisecond precision, which answers faster. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  perfBoostIntraday?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryTradeGreeksImpliedVolatility` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryTradeGreeksImpliedVolatilityOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** When true, the underlying price for a current-day query is looked up with 1-second precision instead of millisecond precision, which answers faster. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  perfBoostIntraday?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryTradeGreeksSecondOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryTradeGreeksSecondOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** When true, the underlying price for a current-day query is looked up with 1-second precision instead of millisecond precision, which answers faster. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  perfBoostIntraday?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryTradeGreeksThirdOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryTradeGreeksThirdOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** When true, the underlying price for a current-day query is looked up with 1-second precision instead of millisecond precision, which answers faster. Defaults to true, matching the terminal, which sends true when the value is omitted. */
  perfBoostIntraday?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryTrade` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryTradeOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionHistoryTradeQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionHistoryTradeQuoteOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** When true, quotes whose timestamp equals the trade timestamp are excluded; only quotes strictly before the trade are paired. Defaults to true, matching the terminal, which injects exclusive=true when the value is omitted. */
  exclusive?: boolean
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** Affects requests for current-day data only. When true, each trade is matched with a quote by millisecond timestamp, as for historical data. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  useTimeBasedTradeQuote?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * The expiration / strike / right of an option leg, passed to
 * `Contract.option(symbol, leg)` as a single object with named keys.
 *
 * Naming the three values — all of which are strings — keeps the
 * contract identity non-transposable: `{ expiration, strike, right }`
 * cannot silently accept a swapped pair the way three adjacent
 * positional string arguments could.
 */
export interface OptionLeg {
  /** Expiration date as `YYYYMMDD` (e.g. `"20261218"`). */
  expiration: string
  /**
   * Strike price in dollars, as a number or string (`550`, `550.5`,
   * `"550"` are equivalent).
   */
  strike: number | string
  /**
   * Option right: `"C"` / `"CALL"` / `"P"` / `"PUT"`
   * (case-insensitive).
   */
  right: string
}

/**
 * Optional parameters for the `optionListContracts` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionListContractsOptions {
  /** Ticker symbol to filter by (e.g. AAPL), or a comma-separated list (AAPL,SPY) for the contracts of each. Omit to list every contract for the date. */
  symbol?: string
  /** Maximum days to expiration */
  maxDte?: number
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionListDates` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionListDatesOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionListExpirations` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionListExpirationsOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionListStrikes` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionListStrikesOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionListSymbols` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionListSymbolsOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotBinomialGreeksAll` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotBinomialGreeksAllOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Underlying price in dollars used in the Greeks calculation, overriding the observed underlying when set. */
  stockPrice?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, calculate Greeks against the option market value (mid-price) instead of the NBBO bid/ask pair. */
  useMarketValue?: boolean
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /** Where each contract's implied volatility comes from: `own_quote` uses the contract's own midpoint, `out_of_the_money` the out-of-the-money option at the same strike, which smooths deep in-the-money Greeks. `out_of_the_money` requires `strike=*` and `right=both`, and an `interval` on history requests. Defaults to `own_quote`, matching the terminal, which sends `own_quote` when the value is omitted. Accepted values: `own_quote`, `out_of_the_money`. */
  impliedVolMethod?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotBinomialGreeksFirstOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotBinomialGreeksFirstOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Underlying price in dollars used in the Greeks calculation, overriding the observed underlying when set. */
  stockPrice?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, calculate Greeks against the option market value (mid-price) instead of the NBBO bid/ask pair. */
  useMarketValue?: boolean
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /** Where each contract's implied volatility comes from: `own_quote` uses the contract's own midpoint, `out_of_the_money` the out-of-the-money option at the same strike, which smooths deep in-the-money Greeks. `out_of_the_money` requires `strike=*` and `right=both`, and an `interval` on history requests. Defaults to `own_quote`, matching the terminal, which sends `own_quote` when the value is omitted. Accepted values: `own_quote`, `out_of_the_money`. */
  impliedVolMethod?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotBinomialGreeksSecondOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotBinomialGreeksSecondOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Underlying price in dollars used in the Greeks calculation, overriding the observed underlying when set. */
  stockPrice?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, calculate Greeks against the option market value (mid-price) instead of the NBBO bid/ask pair. */
  useMarketValue?: boolean
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /** Where each contract's implied volatility comes from: `own_quote` uses the contract's own midpoint, `out_of_the_money` the out-of-the-money option at the same strike, which smooths deep in-the-money Greeks. `out_of_the_money` requires `strike=*` and `right=both`, and an `interval` on history requests. Defaults to `own_quote`, matching the terminal, which sends `own_quote` when the value is omitted. Accepted values: `own_quote`, `out_of_the_money`. */
  impliedVolMethod?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotBinomialGreeksThirdOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotBinomialGreeksThirdOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Underlying price in dollars used in the Greeks calculation, overriding the observed underlying when set. */
  stockPrice?: number
  /** Number of steps in the binomial tree used for the Greeks calculation. Accurate at higher values and cheaper at lower ones; the server's cost grows with the square of the value. An even value is rounded up to the next odd one, and an `expiration=*` request is capped at 101 steps. */
  binomialSteps?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, calculate Greeks against the option market value (mid-price) instead of the NBBO bid/ask pair. */
  useMarketValue?: boolean
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /** Exercise style used to price the option on the binomial tree: `american` allows early exercise at every node, `european` only at expiration. When omitted, European-style index options (such as SPX, SPXW, XSP, NDX, RUT and VIX) are priced as European and every other root as American. Accepted values: `american`, `european`. */
  exerciseStyle?: string
  /** Where each contract's implied volatility comes from: `own_quote` uses the contract's own midpoint, `out_of_the_money` the out-of-the-money option at the same strike, which smooths deep in-the-money Greeks. `out_of_the_money` requires `strike=*` and `right=both`, and an `interval` on history requests. Defaults to `own_quote`, matching the terminal, which sends `own_quote` when the value is omitted. Accepted values: `own_quote`, `out_of_the_money`. */
  impliedVolMethod?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotGreeksAll` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotGreeksAllOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Underlying price in dollars used in the Greeks calculation, overriding the observed underlying when set. */
  stockPrice?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, calculate Greeks against the option market value (mid-price) instead of the NBBO bid/ask pair. */
  useMarketValue?: boolean
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotGreeksFirstOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotGreeksFirstOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Underlying price in dollars used in the Greeks calculation, overriding the observed underlying when set. */
  stockPrice?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, calculate Greeks against the option market value (mid-price) instead of the NBBO bid/ask pair. */
  useMarketValue?: boolean
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotGreeksImpliedVolatility` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotGreeksImpliedVolatilityOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Underlying price in dollars used in the Greeks calculation, overriding the observed underlying when set. */
  stockPrice?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, calculate Greeks against the option market value (mid-price) instead of the NBBO bid/ask pair. */
  useMarketValue?: boolean
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotGreeksSecondOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotGreeksSecondOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Underlying price in dollars used in the Greeks calculation, overriding the observed underlying when set. */
  stockPrice?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, calculate Greeks against the option market value (mid-price) instead of the NBBO bid/ask pair. */
  useMarketValue?: boolean
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotGreeksThirdOrder` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotGreeksThirdOrderOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Annualized continuous dividend yield used in the Greeks calculation, as a decimal (e.g. 0.0042 for a 0.42% yield). Must be non-negative; to pass a dollar amount per share, use `annual_dividend_amount`. */
  annualDividend?: number
  /** Annual dividend per share, in dollars, used in the Greeks calculation (e.g. 0.96 for $0.96 per year). Must be non-negative, and the server refuses it beside a non-zero `annual_dividend`. */
  annualDividendAmount?: number
  /** Risk-free-rate source used in the Greeks calculation. Accepted values: `sofr`, `treasury_m1`, `treasury_m3`, `treasury_m6`, `treasury_y1`, `treasury_y2`, `treasury_y3`, `treasury_y5`, `treasury_y7`, `treasury_y10`, `treasury_y20`, `treasury_y30`. */
  rateType?: string
  /** Interest rate as a percent (4.36 means 4.36%, matching the InterestRateTick.rate convention) used in the Greeks calculation. Applied when rate_type selects a manual rate. */
  rateValue?: number
  /** Underlying price in dollars used in the Greeks calculation, overriding the observed underlying when set. */
  stockPrice?: number
  /** Greeks model version. Accepted values: `latest`, `1`. */
  version?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, calculate Greeks against the option market value (mid-price) instead of the NBBO bid/ask pair. */
  useMarketValue?: boolean
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotMarketValue` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotMarketValueOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotOHLC` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotOhlcOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotOpenInterest` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotOpenInterestOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotQuoteOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Maximum days to expiration */
  maxDte?: number
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `optionSnapshotTrade` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface OptionSnapshotTradeOptions {
  /** Strike price in dollars as a string (e.g. 500 or 17.5). Use `*` for wildcard selection. */
  strike?: string
  /** Option side. Use `both` or `*` (alias) for calls and puts. Accepted values: `call`, `put`, `both`, `*`. */
  right?: string
  /** Strike range filter */
  strikeRange?: number
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/** Streaming protocol-level parse error. Named `ParseError` on every binding so it never collides with the language's own error types (Python's exception classes, the JS global `Error`). */
export interface ParseError {
  message: string
}

/** Streaming server heartbeat (wire code 10). The server emits PING frames (observed 1-byte payload `[0]`) the client heartbeat logic does not have to answer; payload preserved for diagnostics. */
export interface Ping {
  payload: Array<number>
}

/** Price tick. Generic price data point. */
export interface PriceTick {
  msOfDay: number
  price: number
  date: number
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
}

/**
 * Resolve a `PriceTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `priceTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function priceTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `PriceTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `priceTickPresentColumns` + `priceTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function priceTickToArrowIpc(rows: Array<PriceTick>): Buffer

/**
 * Serialise a `PriceTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `priceTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `priceTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function priceTickToArrowIpcProjected(rows: Array<PriceTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `priceTickToArrowIpcProjected`.
 */
export interface PriceTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<PriceTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Streaming Quote tick. */
export interface Quote {
  contract: Contract
  msOfDay: number
  bidSize: number
  bidExchange: number
  bid: number
  bidCondition: number
  askSize: number
  askExchange: number
  ask: number
  askCondition: number
  date: number
  receivedAtNs: bigint
}

/**
 * Quote tick. NBBO quote data.
 *
 * Some storage tiers return only `ms_of_day`, `bid_size`, `bid`, `ask_size`, `ask` and `date`; the exchange and condition fields are then absent.
 */
export interface QuoteTick {
  msOfDay: number
  bidSize: number
  bidExchange?: number
  bid: number
  bidCondition?: number
  askSize: number
  askExchange?: number
  ask: number
  askCondition?: number
  date: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
}

/**
 * Resolve a `QuoteTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `quoteTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function quoteTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `QuoteTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `quoteTickPresentColumns` + `quoteTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function quoteTickToArrowIpc(rows: Array<QuoteTick>): Buffer

/**
 * Serialise a `QuoteTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `quoteTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `quoteTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function quoteTickToArrowIpcProjected(rows: Array<QuoteTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `quoteTickToArrowIpcProjected`.
 */
export interface QuoteTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<QuoteTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Wire string enum `RateType`. */
export declare const enum RateType {
  Sofr = 'sofr',
  TreasuryM1 = 'treasury_m1',
  TreasuryM3 = 'treasury_m3',
  TreasuryM6 = 'treasury_m6',
  TreasuryY1 = 'treasury_y1',
  TreasuryY2 = 'treasury_y2',
  TreasuryY3 = 'treasury_y3',
  TreasuryY5 = 'treasury_y5',
  TreasuryY7 = 'treasury_y7',
  TreasuryY10 = 'treasury_y10',
  TreasuryY20 = 'treasury_y20',
  TreasuryY30 = 'treasury_y30',
}

/**
 * `(reason, attempt)` argument object handed to the JS reconnect
 * callback registered via `Config.setReconnectCallback`. `reason` is
 * the integer disconnect code, which `Util.reconnectReasonName(reason)`
 * names; `attempt` is the 1-based consecutive-reconnect counter.
 */
export interface ReconnectDecisionArgs {
  reason: number
  attempt: number
}

/** Streaming auto-reconnect succeeded; connection is live again. Carries no payload. */
export interface Reconnected {

}

/** Streaming server-side reconnect ack (wire code 13). Distinct from `Reconnected`, which the client emits from its auto-reconnect state machine once the new TLS session is authenticated. */
export interface ReconnectedServer {

}

/** Streaming auto-reconnect is about to attempt reconnection. Emitted before sleeping for `delay_ms` milliseconds. `attempt` is 1-based and saturates at the maximum 32-bit signed value if the reconnect loop exceeds 2^31 attempts. `reason` and the cause fields describe the disconnect that triggered the attempt. */
export interface Reconnecting {
  reason: number
  cause: number
  causeIoErrorKind: string
  causeTimeoutMs: bigint
  attempt: number
  delayMs: bigint
  /**
   * Resolved disconnect-reason name (e.g. `"TooManyRequests"`,
   * `"InvalidCredentials"`, `"Unspecified"` for unknown codes).
   * Derived from the wire-level `reason` integer.
   */
  reasonName: string
  /**
   * Resolved disconnect-cause name: `"ServerSent"`,
   * `"ClosedByServer"`, `"ReadFailed"`, `"WriteFailed"` or
   * `"ReadTimeout"`. Derived from the `cause` integer.
   */
  causeName: string
}

/** Streaming auto-reconnect stopped without a user-initiated shutdown; terminal for the session. Emitted when the reconnect budget (attempt count or wall-clock envelope) is exhausted, a permanent disconnect reason short-circuits recovery, a manual policy declines to reconnect, or a custom policy returns no delay. `reason` is the integer disconnect code of the final drop; read the resolved reason-name field for the symbolic name and the cause field for where that drop came from. `attempts` is the number of consecutive reconnect attempts consumed before giving up (0 when no reconnect was attempted). */
export interface ReconnectsExhausted {
  reason: number
  cause: number
  causeIoErrorKind: string
  causeTimeoutMs: bigint
  attempts: number
  /**
   * Resolved disconnect-reason name (e.g. `"TooManyRequests"`,
   * `"InvalidCredentials"`, `"Unspecified"` for unknown codes).
   * Derived from the wire-level `reason` integer.
   */
  reasonName: string
  /**
   * Resolved disconnect-cause name: `"ServerSent"`,
   * `"ClosedByServer"`, `"ReadFailed"`, `"WriteFailed"` or
   * `"ReadTimeout"`. Derived from the `cause` integer.
   */
  causeName: string
}

/** Streaming subscription response (wire code 40). `result` is the integer outcome code; read the resolved result-name field for its name, the one the local server's WebSocket publishes: `SUBSCRIBED`, `ERROR`, `MAX_STREAMS_REACHED` or `INVALID_PERMS`. */
export interface ReqResponse {
  reqId: number
  result: number
  /**
   * Resolved subscription-result name, as the local server's WebSocket
   * publishes it: `"SUBSCRIBED"`, `"ERROR"`, `"MAX_STREAMS_REACHED"` or
   * `"INVALID_PERMS"`. Derived from the `result` integer.
   */
  resultName: string
}

/** Wire string enum `RequestType`. */
export declare const enum RequestType {
  Trade = 'trade',
  Quote = 'quote',
  Eod = 'eod',
  Ohlc = 'ohlc',
}

/** Streaming server stream restart (wire code 31). The server restarts the stream without dropping the TCP connection; delta decode state should be cleared on receipt. */
export interface Restart {

}

/** Wire string enum `Right`. */
export declare const enum Right {
  Call = 'call',
  Put = 'put',
  Both = 'both',
}

/** Streaming server-error message (wire code 11). */
export interface ServerError {
  message: string
}

/**
 * Split. One split event of a symbol.
 *
 * A 4-for-1 forward split reports `before_shares` 1, `after_shares` 4, `split_ratio` 0.25 and `event_code` `SD`. A 1-for-10 reverse split reports `before_shares` 10, `after_shares` 1, `split_ratio` 10 and `event_code` `CONSD`.
 */
export interface Split {
  effectiveDate: number
  beforeShares: number
  afterShares: number
  splitRatio: number
  eventCode: string
}

/**
 * Resolve a `Split` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `splitToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function splitPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `Split` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `splitPresentColumns` + `splitToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function splitToArrowIpc(rows: Array<Split>): Buffer

/**
 * Serialise a `Split` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `splitPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `splitToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function splitToArrowIpcProjected(rows: Array<Split>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `splitToArrowIpcProjected`.
 */
export interface SplitWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<Split>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/**
 * Optional parameters for the `stockAtTimeQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockAtTimeQuoteOptions {
  /** Venue/exchange filter. Accepted values: `nqb`, `utp_cta`. */
  venue?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockAtTimeTrade` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockAtTimeTradeOptions {
  /** Venue/exchange filter. Accepted values: `nqb`, `utp_cta`. */
  venue?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockFlatFileEOD` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockFlatFileEodOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockFlatFileQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockFlatFileQuoteOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockFlatFileTradeQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockFlatFileTradeQuoteOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockHistoryEOD` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockHistoryEodOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockHistoryOHLC` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockHistoryOhlcOptions {
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Venue/exchange filter. Accepted values: `nqb`, `utp_cta`. */
  venue?: string
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockHistoryQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockHistoryQuoteOptions {
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Interval preset. Defaults to `1s` when omitted, matching the upstream ThetaData Python library. Accepted values: `tick`, `10ms`, `100ms`, `500ms`, `1s`, `5s`, `10s`, `15s`, `30s`, `1m`, `5m`, `10m`, `15m`, `30m`, `1h`. */
  interval?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Venue/exchange filter. Accepted values: `nqb`, `utp_cta`. */
  venue?: string
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockHistoryTrade` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockHistoryTradeOptions {
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** Venue/exchange filter. Accepted values: `nqb`, `utp_cta`. */
  venue?: string
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockHistoryTradeQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockHistoryTradeQuoteOptions {
  /** Single date YYYYMMDD. Supply this for a single-day pull, or supply `start_date`/`end_date` for a range. When present, `date` takes precedence over the range. */
  date?: string
  /** Start time filter */
  startTime?: string
  /** End time filter */
  endTime?: string
  /** When true, quotes whose timestamp equals the trade timestamp are excluded; only quotes strictly before the trade are paired. Defaults to true, matching the terminal, which injects exclusive=true when the value is omitted. */
  exclusive?: boolean
  /** Venue/exchange filter. Accepted values: `nqb`, `utp_cta`. */
  venue?: string
  /** Start date YYYYMMDD */
  startDate?: string
  /** End date YYYYMMDD */
  endDate?: string
  /** Affects requests for current-day data only. When true, each trade is matched with a quote by millisecond timestamp, as for historical data. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  useTimeBasedTradeQuote?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockListDates` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockListDatesOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockListSymbols` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockListSymbolsOptions {
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockSnapshotMarketValue` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockSnapshotMarketValueOptions {
  /** Venue/exchange filter. Accepted values: `nqb`, `utp_cta`. */
  venue?: string
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockSnapshotOHLC` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockSnapshotOhlcOptions {
  /** Venue/exchange filter. Accepted values: `nqb`, `utp_cta`. */
  venue?: string
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockSnapshotQuote` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockSnapshotQuoteOptions {
  /** Venue/exchange filter. Accepted values: `nqb`, `utp_cta`. */
  venue?: string
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * Optional parameters for the `stockSnapshotTrade` method. Keys are
 * the camelCase parameter names; absent keys behave exactly like an
 * omitted parameter. `timeoutMs` bounds the whole call: on expiry the
 * returned Promise rejects and the underlying request is cancelled.
 */
export interface StockSnapshotTradeOptions {
  /** Venue/exchange filter. Accepted values: `nqb`, `utp_cta`. */
  venue?: string
  /** Minimum time filter */
  minTime?: string
  /** When true, only snapshot data from the current trading day (New York date) is returned. Applied before `min_time`. Defaults to false, matching the terminal, which sends false when the value is omitted. */
  currentDayOnly?: boolean
  /**
   * Per-call deadline as a non-negative whole number of milliseconds;
   * on expiry the returned Promise rejects and the underlying request
   * is cancelled. A non-finite, negative, or fractional value is
   * rejected with `InvalidParameterError` rather than coerced.
   */
  timeoutMs?: number
}

/**
 * A single streaming event surfaced to JS/TS.
 *
 * `kind` is the discriminator; switch on it and read the matching
 * payload field. The shape is stable and every payload is typed, so
 * consumers never fall back to untyped `any`.
 */
export interface StreamEvent {
  /**
   * Discriminator matching one of the typed payload fields below.
   * Narrowed to a literal union in TS so `switch (event.kind)`
   * correctly narrows the optional payload fields.
   */
  kind: 'connected' | 'contract_assigned' | 'disconnected' | 'index_market_value' | 'login_success' | 'market_close' | 'market_open' | 'market_value' | 'ohlcvc' | 'open_interest' | 'parse_error' | 'ping' | 'quote' | 'reconnected' | 'reconnected_server' | 'reconnecting' | 'reconnects_exhausted' | 'req_response' | 'restart' | 'server_error' | 'trade' | 'unknown_control' | 'unknown_frame'
  indexMarketValue?: IndexMarketValue
  marketValue?: MarketValue
  ohlcvc?: Ohlcvc
  openInterest?: OpenInterest
  quote?: Quote
  trade?: Trade
  connected?: Connected
  contractAssigned?: ContractAssigned
  disconnected?: Disconnected
  loginSuccess?: LoginSuccess
  marketClose?: MarketClose
  marketOpen?: MarketOpen
  parseError?: ParseError
  ping?: Ping
  reconnected?: Reconnected
  reconnectedServer?: ReconnectedServer
  reconnecting?: Reconnecting
  reconnectsExhausted?: ReconnectsExhausted
  reqResponse?: ReqResponse
  restart?: Restart
  serverError?: ServerError
  unknownControl?: UnknownControl
  unknownFrame?: UnknownFrame
}

/** Streaming Trade tick. */
export interface Trade {
  contract: Contract
  msOfDay: number
  sequence: number
  condition: number
  size: number
  exchange: number
  price: number
  date: number
  receivedAtNs: bigint
}

/** Per-trade union Greeks tick -- every Greek the v3 server publishes on `option_history_trade_greeks_all`, paired with the trade-side execution columns (`sequence`, `ext_condition1..4`, `condition`, `size`, `exchange`, `price`) that identify which OPRA print each Greek was calculated against. */
export interface TradeGreeksAllTick {
  msOfDay: number
  sequence: number
  extCondition1?: number
  extCondition2?: number
  extCondition3?: number
  extCondition4?: number
  condition?: number
  size: number
  exchange?: number
  price: number
  delta: number
  theta: number
  vega: number
  rho: number
  epsilon: number
  lambda: number
  gamma: number
  vanna: number
  charm: number
  vomma: number
  veta: number
  vera: number
  speed: number
  zomma: number
  color: number
  ultima: number
  d1: number
  d2: number
  dualDelta: number
  dualGamma: number
  impliedVolatility: number
  ivError: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `TradeGreeksAllTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `tradeGreeksAllTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function tradeGreeksAllTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `TradeGreeksAllTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `tradeGreeksAllTickPresentColumns` + `tradeGreeksAllTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function tradeGreeksAllTickToArrowIpc(rows: Array<TradeGreeksAllTick>): Buffer

/**
 * Serialise a `TradeGreeksAllTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `tradeGreeksAllTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `tradeGreeksAllTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function tradeGreeksAllTickToArrowIpcProjected(rows: Array<TradeGreeksAllTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `tradeGreeksAllTickToArrowIpcProjected`.
 */
export interface TradeGreeksAllTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<TradeGreeksAllTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Per-trade first-order Greeks tick (delta / theta / vega / rho / epsilon / lambda) paired with the trade-side execution columns identifying the OPRA print each Greek was calculated against. */
export interface TradeGreeksFirstOrderTick {
  msOfDay: number
  sequence: number
  extCondition1?: number
  extCondition2?: number
  extCondition3?: number
  extCondition4?: number
  condition?: number
  size: number
  exchange?: number
  price: number
  delta: number
  theta: number
  vega: number
  rho: number
  epsilon: number
  lambda: number
  impliedVolatility: number
  ivError: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `TradeGreeksFirstOrderTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `tradeGreeksFirstOrderTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function tradeGreeksFirstOrderTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `TradeGreeksFirstOrderTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `tradeGreeksFirstOrderTickPresentColumns` + `tradeGreeksFirstOrderTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function tradeGreeksFirstOrderTickToArrowIpc(rows: Array<TradeGreeksFirstOrderTick>): Buffer

/**
 * Serialise a `TradeGreeksFirstOrderTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `tradeGreeksFirstOrderTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `tradeGreeksFirstOrderTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function tradeGreeksFirstOrderTickToArrowIpcProjected(rows: Array<TradeGreeksFirstOrderTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `tradeGreeksFirstOrderTickToArrowIpcProjected`.
 */
export interface TradeGreeksFirstOrderTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<TradeGreeksFirstOrderTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Per-trade implied-volatility tick (single `implied_volatility` + `iv_error` pair, NOT the bid/mid/ask IV triple of the interval-sampled `IvTick`) paired with the trade-side execution columns identifying the OPRA print the IV was calculated against. */
export interface TradeGreeksImpliedVolatilityTick {
  msOfDay: number
  sequence: number
  extCondition1?: number
  extCondition2?: number
  extCondition3?: number
  extCondition4?: number
  condition?: number
  size: number
  exchange?: number
  price: number
  impliedVolatility: number
  ivError: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `TradeGreeksImpliedVolatilityTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `tradeGreeksImpliedVolatilityTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function tradeGreeksImpliedVolatilityTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `TradeGreeksImpliedVolatilityTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `tradeGreeksImpliedVolatilityTickPresentColumns` + `tradeGreeksImpliedVolatilityTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function tradeGreeksImpliedVolatilityTickToArrowIpc(rows: Array<TradeGreeksImpliedVolatilityTick>): Buffer

/**
 * Serialise a `TradeGreeksImpliedVolatilityTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `tradeGreeksImpliedVolatilityTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `tradeGreeksImpliedVolatilityTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function tradeGreeksImpliedVolatilityTickToArrowIpcProjected(rows: Array<TradeGreeksImpliedVolatilityTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `tradeGreeksImpliedVolatilityTickToArrowIpcProjected`.
 */
export interface TradeGreeksImpliedVolatilityTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<TradeGreeksImpliedVolatilityTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Per-trade second-order Greeks tick (gamma / vanna / charm / vomma / veta) paired with the trade-side execution columns identifying the OPRA print each Greek was calculated against. */
export interface TradeGreeksSecondOrderTick {
  msOfDay: number
  sequence: number
  extCondition1?: number
  extCondition2?: number
  extCondition3?: number
  extCondition4?: number
  condition?: number
  size: number
  exchange?: number
  price: number
  gamma: number
  vanna: number
  charm: number
  vomma: number
  veta: number
  impliedVolatility: number
  ivError: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `TradeGreeksSecondOrderTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `tradeGreeksSecondOrderTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function tradeGreeksSecondOrderTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `TradeGreeksSecondOrderTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `tradeGreeksSecondOrderTickPresentColumns` + `tradeGreeksSecondOrderTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function tradeGreeksSecondOrderTickToArrowIpc(rows: Array<TradeGreeksSecondOrderTick>): Buffer

/**
 * Serialise a `TradeGreeksSecondOrderTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `tradeGreeksSecondOrderTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `tradeGreeksSecondOrderTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function tradeGreeksSecondOrderTickToArrowIpcProjected(rows: Array<TradeGreeksSecondOrderTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `tradeGreeksSecondOrderTickToArrowIpcProjected`.
 */
export interface TradeGreeksSecondOrderTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<TradeGreeksSecondOrderTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Per-trade third-order Greeks tick (speed / zomma / color / ultima) paired with the trade-side execution columns identifying the OPRA print each Greek was calculated against. The vendor's third-order schema does not publish `vera`. */
export interface TradeGreeksThirdOrderTick {
  msOfDay: number
  sequence: number
  extCondition1?: number
  extCondition2?: number
  extCondition3?: number
  extCondition4?: number
  condition?: number
  size: number
  exchange?: number
  price: number
  speed: number
  zomma: number
  color: number
  ultima: number
  impliedVolatility: number
  ivError: number
  underlyingMsOfDay: number
  underlyingPrice: number
  date: number
  underlyingDate: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `underlying_date` with
   * `underlying_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `underlying_date` is absent (`0`).
   */
  underlyingTimestampMs?: bigint
}

/**
 * Resolve a `TradeGreeksThirdOrderTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `tradeGreeksThirdOrderTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function tradeGreeksThirdOrderTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `TradeGreeksThirdOrderTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `tradeGreeksThirdOrderTickPresentColumns` + `tradeGreeksThirdOrderTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function tradeGreeksThirdOrderTickToArrowIpc(rows: Array<TradeGreeksThirdOrderTick>): Buffer

/**
 * Serialise a `TradeGreeksThirdOrderTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `tradeGreeksThirdOrderTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `tradeGreeksThirdOrderTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function tradeGreeksThirdOrderTickToArrowIpcProjected(rows: Array<TradeGreeksThirdOrderTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `tradeGreeksThirdOrderTickToArrowIpcProjected`.
 */
export interface TradeGreeksThirdOrderTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<TradeGreeksThirdOrderTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Combined trade + quote tick. */
export interface TradeQuoteTick {
  msOfDay: number
  sequence: number
  extCondition1?: number
  extCondition2?: number
  extCondition3?: number
  extCondition4?: number
  condition?: number
  size: number
  exchange?: number
  price: number
  conditionFlags: number
  priceFlags: number
  volumeType: number
  recordsBack: number
  quoteMsOfDay: number
  bidSize: number
  bidExchange?: number
  bid: number
  bidCondition?: number
  askSize: number
  askExchange?: number
  ask: number
  askCondition?: number
  date: number
  expiration?: number
  strike?: number
  right?: string
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `quote_ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  quoteTimestampMs?: bigint
}

/**
 * Resolve a `TradeQuoteTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `tradeQuoteTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function tradeQuoteTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `TradeQuoteTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `tradeQuoteTickPresentColumns` + `tradeQuoteTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function tradeQuoteTickToArrowIpc(rows: Array<TradeQuoteTick>): Buffer

/**
 * Serialise a `TradeQuoteTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `tradeQuoteTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `tradeQuoteTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function tradeQuoteTickToArrowIpcProjected(rows: Array<TradeQuoteTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `tradeQuoteTickToArrowIpcProjected`.
 */
export interface TradeQuoteTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<TradeQuoteTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Trade tick. Core unit of trade data. */
export interface TradeTick {
  msOfDay: number
  sequence: number
  extCondition1?: number
  extCondition2?: number
  extCondition3?: number
  extCondition4?: number
  condition?: number
  size: number
  exchange?: number
  price: number
  conditionFlags: number
  priceFlags: number
  volumeType: number
  recordsBack: number
  date: number
  expiration?: number
  strike?: number
  right?: string
  /** True when the trade carries a cancelled-trade condition (codes 40-44). */
  isCancelled: boolean
  /**
   * Unix epoch milliseconds (UTC, DST-aware) combining `date` with
   * `ms_of_day` (Eastern-Time milliseconds-of-day). `undefined` when
   * `date` is absent (`0`).
   */
  timestampMs?: bigint
}

/**
 * Resolve a `TradeTick` history response's wire header names to the schema
 * columns it carried, in schema order. Feed the result to
 * `tradeTickToArrowIpcProjected` for a terminal-exact columnar export. Mirrors the
 * C ABI `thetadatadx_<tick>_present_columns` producer and Python's
 * `<TickName>List.columns`.
 */
export declare function tradeTickPresentColumns(headers: Array<string>): Array<string>

/**
 * Serialise a hand-built `TradeTick` row vector to a full-schema Arrow
 * IPC stream (the `apache-arrow` wire form) carrying every column the
 * tick type defines. For rows decoded from a history response, use
 * `tradeTickPresentColumns` + `tradeTickToArrowIpcProjected` for a terminal-exact
 * frame carrying only the wire's columns, mirroring Python's
 * projected `<TickName>List.to_arrow()`.
 */
export declare function tradeTickToArrowIpc(rows: Array<TradeTick>): Buffer

/**
 * Serialise a `TradeTick` history result to a projected Arrow IPC stream
 * carrying ONLY the columns named in `presentColumns` (build it with
 * `tradeTickPresentColumns` from the response headers), optionally broadcasting
 * `symbol` as the leading column, or emitting a per-row `symbols` column
 * for a multi-symbol snapshot or a flat file (one value per row; takes precedence over
 * `symbol`). The decode-fed sibling of
 * `tradeTickToArrowIpc`: same wire format, projected to the wire's exact column
 * set, matching Python's projected `<TickName>List.to_arrow()` and the C
 * ABI `thetadatadx_<tick>_to_arrow_ipc_projected`.
 */
export declare function tradeTickToArrowIpcProjected(rows: Array<TradeTick>, presentColumns: Array<string>, symbol?: string | undefined | null, symbols?: Array<string> | undefined | null): Buffer

/**
 * A decoded history result paired with the columns the response's wire
 * actually carried. Returned by the `<method>WithColumns` variant so a
 * live caller can serialize a projected Arrow-IPC frame (only the wire's
 * columns, matching the terminal's columnar output) without hand-supplying
 * the header list: pass `presentColumns` and `symbol` to `tradeTickToArrowIpcProjected`.
 */
export interface TradeTickWithColumns {
  /**
   * The decoded rows, identical to the `Array<Tick>` the buffered
   * method returns.
   */
  rows: Array<TradeTick>
  /**
   * The schema-column names the response's wire carried, in schema
   * order; the projection set for a terminal-exact Arrow frame.
   */
  presentColumns: Array<string>
  /**
   * The response's constant `symbol` (root) when the wire carried one
   * constant across every row (option, index, and single-symbol snapshot
   * responses), else `undefined`.
   */
  symbol?: string
  /**
   * The response's per-row `symbol` values when the wire carried a
   * `symbol` column that varies across rows (a multi-symbol snapshot or a
   * flat file), one
   * value per row so each row is attributable to its underlying, else
   * `undefined`. Pass straight to `<tick>ToArrowIpcProjected`'s `symbols`.
   */
  symbols?: Array<string>
}

/** Streaming control variant the SDK does not yet recognise. Surfaced when a newer protocol revision adds a control event this build predates; keep dispatch logic forward-compatible by handling this variant. Carries no payload. */
export interface UnknownControl {

}

/** Streaming server sent a frame with an unrecognised wire code. Raw bytes preserved for diagnostics / upstream bug reports. */
export interface UnknownFrame {
  code: number
  payload: Array<number>
}

/** Wire string enum `Venue`. */
export declare const enum Venue {
  Nqb = 'nqb',
  UtpCta = 'utp_cta',
}

/** Wire string enum `Version`. */
export declare const enum Version {
  Latest = 'latest',
  V1 = '1',
}

// `Contract` is the public name for the fluent contract builder; it
// is an alias for the `ContractRef` class, so the two are
// interchangeable.
export const Contract: typeof ContractRef;
