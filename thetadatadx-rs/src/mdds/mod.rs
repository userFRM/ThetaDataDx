//! MDDS (Market Data Distribution Server) gRPC client.
//!
//! [`MarketDataClient`] authenticates against the Nexus HTTP API, opens a gRPC
//! channel to the MDDS server, and exposes typed methods for every market-data
//! data endpoint. Macro-driven builder patterns (`list_endpoint!`,
//! `parsed_endpoint!`, `stream_endpoint!`) live in the in-crate `macros`
//! module; `endpoints` applies them to the endpoint table in
//! `src/surface/endpoints.rs`.
//!
//! # Architecture
//!
//! ```text
//! Credentials --> nexus::authenticate() --> AuthResponse.session_id
//!                                              |
//!              +-------------------------------+
//!              |
//!       MarketDataClient
//!        |-- mdds_stub: BetaThetaTerminalClient  (gRPC, historical data)
//!        \-- session_uuid: String                (UUID in every QueryInfo)
//! ```
//!
//! Every MDDS request wraps parameters in a `QueryInfo` that carries the session
//! UUID obtained from Nexus auth. Responses are `stream ResponseData` — zstd-
//! compressed `DataTable` payloads decoded by [`crate::decode`].
//!
//! # Layout
//!
//! This module mirrors the [`crate::fpss`] layout for symmetry between the two
//! upstream services:
//!
//! - `client` — [`MarketDataClient`] struct, `connect`, transport/session state
//! - `stream` — gRPC response stream helpers (`collect_stream`, `for_each_chunk`)
//! - `validate` — runtime parameter validators invoked by generated macros
//! - `endpoints` — generated endpoint method bodies (`include!` sites);
//!   wire-format canonicalizers (`normalize_time_of_day`,
//!   `contract_spec!`) live at the top of that file. The cross-cutting wire
//!   helpers (`normalize_expiration`, `wire_strike_opt`, `wire_right_opt`)
//!   live in the in-crate `wire_semantics` module.

// macros must come first so the macro_rules they declare are textually
// in scope for every later submodule in this `mdds/mod.rs` file (in
// particular `endpoints`, which `include!`s the generated endpoint
// bodies that call `list_endpoint!` / `parsed_endpoint!`).
#[macro_use]
pub(crate) mod macros;

mod client;
pub mod decode;
pub mod endpoint_args;
mod endpoints;
pub(crate) mod registry;
pub mod shard;
mod stream;
mod tier;
pub(crate) mod validate;
pub(crate) mod wire_semantics;

pub use client::MarketDataClient;
pub use tier::SubscriptionTier;
