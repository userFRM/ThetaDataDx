//! FPSS message types, contract serialization, and subscription protocol.
//!
//! # Wire protocol
//!
//! ## Message codes
//!
//! See [`crate::tdbe::types::enums::StreamMsgType`] for the per-direction byte-code enum.
//!
//! ## Contract serialization
//!
//! Contracts are serialized as a compact binary format on the wire:
//!
//! - **Stock/Index**: `[total_size: u8] [root_len: u8] [root ASCII] [sec_type: u8]`
//! - **Option**:      `[total_size: u8] [root_len: u8] [root ASCII] [sec_type: u8]
//!                      [exp_date: i32 BE] [is_call: u8] [strike: i32 BE]`
//!
//! ## Authentication
//!
//! CREDENTIALS message (code 0) payload:
//! ```text
//! [0x00] [username_len: u16 BE] [username bytes] [password bytes]
//! ```
//!
//! ## Subscription
//!
//! Subscribe payload: `[req_id: i32 BE] [contract bytes]`
//! Full-type subscribe: `[req_id: i32 BE] [sec_type: u8]` (5 bytes, subscribes all of that type)
//! Unsubscribe payload: same format as subscribe, using REMOVE_* codes.
//!
//! Response (code 40): `[req_id: i32 BE] [resp_code: i32 BE]`
//!   - 0 = OK, 1 = ERROR, 2 = `MAX_STREAMS`, 3 = `INVALID_PERMS`
//!
//! # Sub-modules
//!
//! - [`contract`] — `Contract` struct, OCC-21 parser, wire codec.
//! - `wire` (crate-private) — payload builders / parsers (credentials, subscribe, ping, stop, REQ_RESPONSE, CONTRACT, DISCONNECTED).
//! - [`subscription`] — `SubscriptionKind` enum (Quote / Trade / OpenInterest).
//!
//! Behaviour conforms to the ThetaData FPSS wire protocol.

pub mod contract;
pub mod subscription;

// Wire-internal payload builders / parsers — these construct the bytes
// for outbound FPSS frames and decode response codes. Not a supported
// public API; the SDK's high-level methods (`subscribe`, `start_streaming`,
// etc.) are the supported surface.
//
// The module stays accessible inside the crate (and under the private
// `__test-helpers` feature for integration-test fixture builders) but
// drops from the published `protocol::*` re-export surface. The
// builders / parsers no longer appear on the public SemVer commitment.
pub(crate) mod wire;

pub use self::contract::{Contract, ContractParseError, OptionLeg};
pub(crate) use self::subscription::PendingSub;
pub use self::subscription::{FullSubscriptionKind, SecTypeExt, Subscription, SubscriptionKind};

// Crate-internal re-exports — keep the historical `protocol::build_*`
// paths working for in-crate callers while removing the symbols from
// the published surface.
pub(crate) use self::wire::{
    build_full_type_subscribe_payload, build_login_payload, build_ping_payload, build_stop_payload,
    build_subscribe_payload, parse_contract_message, parse_disconnect_reason, parse_req_response,
};

/// Test-only wire-builder re-exports used by integration tests under
/// `tests/` that hand-build FPSS frame fixtures (replay_capture,
/// vendor_schema_drift, decode_fuzz_property). Feature-gated on
/// `__test-helpers` so the symbols never enter the shipped rlib.
/// `cargo-semver-checks` runs with default features and never sees
/// this module — the helpers stay off the public SemVer commitment.
#[cfg(feature = "__test-helpers")]
#[doc(hidden)]
pub mod test_wire {
    pub use super::wire::{
        build_credentials_payload, build_full_type_subscribe_payload, build_ping_payload,
        build_stop_payload, build_subscribe_payload, parse_contract_message,
        parse_disconnect_reason, parse_req_response,
    };
}

/// Maximum payload size for a single FPSS frame (1-byte length field).
pub const MAX_PAYLOAD: usize = u8::MAX as usize;

/// Ping interval in milliseconds. Heartbeat sends PING every 100ms after login.
pub const PING_INTERVAL_MS: u64 = 100;

/// Reconnect delay in milliseconds after `IOException`.
pub const RECONNECT_DELAY_MS: u64 = 2_000;

/// Delay before reconnecting after `TOO_MANY_REQUESTS` disconnect (milliseconds).
pub const TOO_MANY_REQUESTS_DELAY_MS: u64 = 130_000;

/// Socket connect timeout in milliseconds.
pub const CONNECT_TIMEOUT_MS: u64 = 2_000;

/// Socket read timeout in milliseconds.
pub const READ_TIMEOUT_MS: u64 = 30_000;

/// The most a TLS handshake, a login or a socket write may take: the read
/// timeout, up to 10 seconds. Closing a client waits for the one under way, and
/// that wait has a limit of its own.
pub(crate) fn step_timeout(read_timeout: std::time::Duration) -> std::time::Duration {
    read_timeout.min(std::time::Duration::from_secs(10))
}
