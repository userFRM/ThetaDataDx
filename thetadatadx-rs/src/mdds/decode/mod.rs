//! `ResponseData` to typed rows, and to a `DataTable` for the raw table calls.
//!
//! Split of the original `thetadatadx-rs/src/decode.rs` god-file:
//!
//! | Submodule    | Concern                                                       |
//! |--------------|---------------------------------------------------------------|
//! | [`error`]    | [`DecodeError`] enum                                          |
//! | [`headers`]  | `HEADER_ALIASES` v3 ↔ schema map + `find_header` lookup       |
//! | [`transport`]| `decompress_response` / `decode_data_table` zstd path         |
//! | [`extract`]  | `extract_{number,text,price}_column` column projections       |
//! | [`cell`]     | Per-cell strict decoders (`row_*`) + generated row decoders   |
//! | `rows`       | Row-by-row typed decode of a chunk's bytes                    |
//! | `wire`       | A decompressed `DataTable` read in place                      |
//! | [`dual_type_columns`] | Hand-written row decoders for columns that arrive as either `Number` or `Text` on the v3 wire (`OptionContract`, `CalendarDay`) |
//!
//! Public API surface is preserved at `thetadatadx::decode::*` via the
//! crate-root re-export of this module. Eastern-time / DST primitives live in
//! [`crate::tdbe::time`] and are reused by the FPSS latency path.

pub mod cell;
pub mod dual_type_columns;
pub mod error;
pub mod extract;
pub mod headers;
pub(crate) mod rows;
pub mod transport;
pub(crate) mod wire;

pub use error::DecodeError;
// `extract_number_column` and `extract_price_column` are used by workspace
// bindings only; gate them under `__internal`. `extract_text_column` may be
// used in the `cell` generated parsers — keep it always-available.
pub use extract::extract_text_column;
#[cfg(feature = "__internal")]
pub use extract::{extract_number_column, extract_price_column};
// `decode_data_table` and `decompress_response` (non-`_with_max` variants)
// plus `decompress_response_with_max` are only used by workspace
// bindings and tests; gate them under `__internal`.
// `decode_data_table_with_max` is the production per-chunk decode used
// by `mdds/stream.rs` — keep it always-available.
pub use transport::decode_data_table_with_max;
#[cfg(feature = "__test-helpers")]
pub use transport::record_responses;
#[cfg(feature = "__internal")]
pub use transport::{decode_data_table, decompress_response, decompress_response_with_max};
// The request path's own decode of a recorded response, for benchmarks and
// the bindings' offline decode.
#[cfg(feature = "__internal")]
pub use crate::mdds::stream::decode_response;

#[cfg(test)]
mod tests;
