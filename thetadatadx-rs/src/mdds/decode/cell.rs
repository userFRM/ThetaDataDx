//! Per-cell strict decoders (`row_*`) and the generated parser surface.
//!
//! Each `row_*` function dispatches on the cell's wire type rather than
//! coalescing silently — wire-protocol anomalies (`DataValue` with the
//! `data_type` oneof unset) surface as
//! [`DecodeError::TypeMismatch { observed: "Unset" }`] rather than collapsing
//! to a default value.
//!
//! These are the canonical single-cell decoders: the generated row decoders
//! below and the hand-written v3 parsers (`super::dual_type_columns`) call
//! them per cell, over a row read in place or taken from a built table.
//!
//! The tick parsers are expanded here from the tick table
//! (`crate::__ticks!`), next to the single-cell decoders they drive.

use super::dual_type_columns::parse_iso_date;
use super::error::DecodeError;
use super::headers::find_header;
use super::rows::{DecodeRow, column_context};
use super::wire::Cell;
use crate::tdbe::types::tick::{
    CalendarDay, Dividend, EodTick, GreeksAllTick, GreeksEodTick, GreeksFirstOrderTick,
    GreeksSecondOrderTick, GreeksThirdOrderTick, IndexPriceAtTimeTick, InterestRateTick,
    IntervalQuoteTick, IvTick, MarketValueTick, OhlcTick, OpenInterestTick, OptionContract,
    PriceTick, QuoteTick, Split, TradeGreeksAllTick, TradeGreeksFirstOrderTick,
    TradeGreeksImpliedVolatilityTick, TradeGreeksSecondOrderTick, TradeGreeksThirdOrderTick,
    TradeQuoteTick, TradeTick,
};

/// Extract a date (YYYYMMDD) from a `Number`, `Timestamp`, or `Text` cell,
/// strictly.
///
/// Used by generated parsers when the schema declares a `date` field. The
/// v3 MDDS server is consistent about Number/Timestamp for most date columns
/// but the `interest_rate/history/eod` endpoint emits an ISO `"YYYY-MM-DD"`
/// string under the header `created`; accepting `Text` here keeps every
/// `date`-typed parser tolerant of either wire shape with no per-parser
/// branching. `Number` carries the date already in YYYYMMDD form and is
/// validated via [`crate::tdbe::time::is_valid_yyyymmdd`]; `Timestamp` is
/// converted to an Eastern-Time YYYYMMDD integer; `Text` flows through
/// [`parse_iso_date`]. `NullValue` yields `Ok(None)`; any other type
/// yields `Err(TypeMismatch)`.
///
/// # Errors
///
/// Returns [`DecodeError::TypeMismatch`] when the cell is not one of
/// `Number`, `Timestamp`, `Text`, or `NullValue` (including the
/// `data_type` oneof being unset). Returns [`DecodeError::MissingCell`]
/// when the row has fewer cells than `idx`. Returns
/// [`DecodeError::InvalidDate`] when a `Number` cell does not fit `i32`
/// or fails [`crate::tdbe::time::is_valid_yyyymmdd`].
#[inline]
pub(crate) fn row_date(row: &[Cell<'_>], idx: usize) -> Result<Option<i32>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Number(n) => {
            let n32 = match i32::try_from(n) {
                Ok(v) => v,
                Err(_) => return Err(DecodeError::InvalidDate { raw: n.to_string() }),
            };
            if !crate::tdbe::time::is_valid_yyyymmdd(n32) {
                return Err(DecodeError::InvalidDate { raw: n.to_string() });
            }
            Ok(Some(n32))
        }
        Cell::Timestamp { epoch_ms } => crate::tdbe::time::try_timestamp_to_date(epoch_ms)
            .map(Some)
            .ok_or(DecodeError::TimestampOutOfRange { raw: epoch_ms }),
        Cell::Text(s) => Ok(Some(parse_iso_date(s)?)),
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Number|Timestamp|Text",
            observed: other.observed_name(),
        }),
    }
}

/// Decode an `i32`-valued cell with strict wire-matching semantics.
///
/// Accepts:
/// - `Number(n)` → `Ok(Some(n))` after bounds-checking the wire `int64`
///   against the destination `i32` range.
/// - `Timestamp(ts)` → `Ok(Some(ms_of_day))` — v3 MDDS sends time columns as
///   proto `Timestamp`; the parser expects milliseconds-of-day in Eastern Time.
/// - `NullValue` → `Ok(None)`, matching the wire's null sentinel.
///
/// Any other variant produces [`DecodeError::TypeMismatch`], including the
/// case where the `DataValue` arrived with its `data_type` oneof unset
/// (`observed: "Unset"`) — a wire anomaly we fail loud on. A row shorter than
/// `idx` (index out of bounds) produces [`DecodeError::MissingCell`].
///
/// # Errors
///
/// Returns [`DecodeError::NumericOverflow`] when the wire `int64` value
/// does not fit `i32`. See the [`DecodeError::TypeMismatch`] /
/// [`DecodeError::MissingCell`] variants for the remaining error modes
/// above.
#[inline]
pub(crate) fn row_number(row: &[Cell<'_>], idx: usize) -> Result<Option<i32>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Number(n) => {
            let n32 = i32::try_from(n)
                .map_err(|_| DecodeError::NumericOverflow { raw: n.to_string() })?;
            Ok(Some(n32))
        }
        Cell::Timestamp { epoch_ms } => crate::tdbe::time::try_timestamp_to_ms_of_day(epoch_ms)
            .map(Some)
            .ok_or(DecodeError::TimestampOutOfRange { raw: epoch_ms }),
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Number|Timestamp",
            observed: other.observed_name(),
        }),
    }
}

/// Decode a price-valued cell to `f64`, using the cell's own `price_type`.
///
/// Accepts both `Price` (the schema type) and `Number` — v3 MDDS occasionally
/// sends whole-dollar quantities as plain `Number` cells where the schema
/// would otherwise expect `Price`, and the flat-file responses send prices as
/// decimal `Text`, which must parse to a finite number. `NullValue` returns
/// `Ok(None)`.
///
/// # Errors
///
/// Returns [`DecodeError::TypeMismatch`] on any other cell type and
/// [`DecodeError::MissingCell`] on a missing cell. Returns
/// [`DecodeError::InvalidPriceType`] when the wire `price_type` falls
/// outside `0..=crate::tdbe::types::price::MAX_PRICE_TYPE`.
// Reason: protocol-defined integer widths from the FPSS wire specification.
#[allow(clippy::cast_possible_truncation)]
#[inline]
pub(crate) fn row_price_f64(row: &[Cell<'_>], idx: usize) -> Result<Option<f64>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Price { value, price_type } => {
            let price = crate::tdbe::types::price::Price::with_value_and_type(value, price_type)
                .map_err(|_| DecodeError::InvalidPriceType { raw: price_type })?;
            Ok(Some(price.to_f64()))
        }
        Cell::Number(n) => Ok(Some(n as f64)),
        // The flat-file responses send every price as its decimal text.
        Cell::Text(s) => match s.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(Some(v)),
            _ => Err(DecodeError::TypeMismatch {
                column: idx,
                expected: "Price|Number|decimal Text",
                observed: "Text",
            }),
        },
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Price|Number|decimal Text",
            observed: other.observed_name(),
        }),
    }
}

/// Decode a text-valued cell.
///
/// `Text(s)` → `Ok(Some(s))`, `NullValue` → `Ok(None)`.
///
/// # Errors
///
/// Errors on any other cell type or missing cell.
#[inline]
pub(crate) fn row_text(row: &[Cell<'_>], idx: usize) -> Result<Option<String>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Text(s) => Ok(Some(s.to_owned())),
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Text",
            observed: other.observed_name(),
        }),
    }
}

/// Decode a boolean cell.
///
/// `Boolean(b)` → `Ok(Some(b))`, `NullValue` → `Ok(None)`.
///
/// # Errors
///
/// Returns [`DecodeError::TypeMismatch`] on any other cell type and
/// [`DecodeError::MissingCell`] when the row is shorter than `idx`.
#[inline]
pub(crate) fn row_bool(row: &[Cell<'_>], idx: usize) -> Result<Option<bool>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Boolean(b) => Ok(Some(b)),
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Boolean",
            observed: other.observed_name(),
        }),
    }
}

/// Decode an `i64`-valued cell.
///
/// `Number(n)` → `Ok(Some(n))`; `Price(p)` → scaled with i64-native
/// arithmetic (no f64 hop), so values past `2^53` round-trip bit-exact;
/// `NullValue` → `Ok(None)`.
///
/// Used by the generated parsers for schema columns typed `i64` — added
/// with the EodTick `volume`/`count` widening (where on high-volume
/// symbols the values exceed `i32::MAX`).
///
/// # Errors
///
/// Returns [`DecodeError::TypeMismatch`] for any other cell variant.
/// Returns [`DecodeError::MissingCell`] for an out-of-bounds column
/// index. Returns [`DecodeError::InvalidPriceType`] when `price_type`
/// is outside `0..=crate::tdbe::types::price::MAX_PRICE_TYPE`.
#[inline]
pub(crate) fn row_number_i64(row: &[Cell<'_>], idx: usize) -> Result<Option<i64>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Number(n) => Ok(Some(n)),
        Cell::Price { value, price_type } => {
            // Vendor convention: real_value = value * 10^(type - 10).
            let v = i64::from(value);
            if v == 0 {
                return Ok(Some(0));
            }
            if !(0..=crate::tdbe::types::price::MAX_PRICE_TYPE).contains(&price_type) {
                return Err(DecodeError::InvalidPriceType { raw: price_type });
            }
            let exp = price_type - 10;
            // exp ∈ [-10, 9] after the range check; scale-up tops out
            // at i32::MAX * 10^9 ≈ 2.15e18 < i64::MAX.
            let scaled = if exp >= 0 {
                10i64
                    .checked_pow(exp.unsigned_abs())
                    .and_then(|m| v.checked_mul(m))
            } else {
                Some(v / 10i64.pow(exp.unsigned_abs()))
            };
            match scaled {
                Some(n) => Ok(Some(n)),
                None => Err(DecodeError::TypeMismatch {
                    column: idx,
                    expected: "i64-fitting Price",
                    observed: "Price overflowing i64",
                }),
            }
        }
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Number|Price",
            observed: other.observed_name(),
        }),
    }
}

/// Borrow the cell at `idx`, returning an error if the row is too short.
pub(crate) fn cell_type<'a>(row: &[Cell<'a>], idx: usize) -> Result<Cell<'a>, DecodeError> {
    row.get(idx)
        .copied()
        .ok_or(DecodeError::MissingCell { column: idx })
}

/// Decode an EOD numeric/time cell to `i32`.
///
/// The wildcard EOD report mixes wire shapes per column: plain
/// `Number` (bounds-checked against `i32`), `Price` (raw `value`,
/// no scaling — the report publishes whole integers under the
/// `Price` shape), and proto `Timestamp` (converted to Eastern-Time
/// milliseconds-of-day). `NullValue` yields `Ok(None)`.
///
/// # Errors
///
/// Returns [`DecodeError::NumericOverflow`] when a `Number` cell does
/// not fit `i32`, [`DecodeError::TypeMismatch`] on any other variant
/// (including an unset `data_type` oneof), and
/// [`DecodeError::MissingCell`] when the row is shorter than `idx`.
#[inline]
pub(crate) fn row_eod_number(row: &[Cell<'_>], idx: usize) -> Result<Option<i32>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Number(n) => i32::try_from(n)
            .map(Some)
            .map_err(|_| DecodeError::NumericOverflow { raw: n.to_string() }),
        Cell::Price { value, .. } => Ok(Some(value)),
        Cell::Timestamp { epoch_ms } => crate::tdbe::time::try_timestamp_to_ms_of_day(epoch_ms)
            .map(Some)
            .ok_or(DecodeError::TimestampOutOfRange { raw: epoch_ms }),
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Number|Price|Timestamp",
            observed: other.observed_name(),
        }),
    }
}

/// Decode an EOD numeric cell widened to `i64` (volume / count).
///
/// Same accept-set as [`row_eod_number`] with an `i64` target: `Number`
/// passes through unbounded, `Price` contributes its raw `value`
/// (no scaling), `Timestamp` converts to milliseconds-of-day.
/// `NullValue` yields `Ok(None)`.
///
/// # Errors
///
/// Returns [`DecodeError::TypeMismatch`] on any other variant and
/// [`DecodeError::MissingCell`] when the row is shorter than `idx`.
#[inline]
pub(crate) fn row_eod_number_i64(row: &[Cell<'_>], idx: usize) -> Result<Option<i64>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Number(n) => Ok(Some(n)),
        Cell::Price { value, .. } => Ok(Some(i64::from(value))),
        Cell::Timestamp { epoch_ms } => crate::tdbe::time::try_timestamp_to_ms_of_day(epoch_ms)
            .map(|ms| Some(i64::from(ms)))
            .ok_or(DecodeError::TimestampOutOfRange { raw: epoch_ms }),
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Number|Price|Timestamp",
            observed: other.observed_name(),
        }),
    }
}

/// Decode an EOD date cell to a `YYYYMMDD` integer.
///
/// Numeric payloads (`Number` after an `i32` bounds check, `Price`
/// via its raw `value`) validate through
/// [`crate::tdbe::time::is_valid_yyyymmdd`]; `Timestamp` converts to an
/// Eastern-Time `YYYYMMDD`. `NullValue` yields `Ok(None)`.
///
/// # Errors
///
/// Returns [`DecodeError::InvalidDate`] for calendar-impossible
/// numeric payloads (or a `Number` outside `i32`),
/// [`DecodeError::TypeMismatch`] on any other variant, and
/// [`DecodeError::MissingCell`] when the row is shorter than `idx`.
#[inline]
pub(crate) fn row_eod_date(row: &[Cell<'_>], idx: usize) -> Result<Option<i32>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Number(n) => {
            let n32 = match i32::try_from(n) {
                Ok(v) => v,
                Err(_) => return Err(DecodeError::InvalidDate { raw: n.to_string() }),
            };
            if !crate::tdbe::time::is_valid_yyyymmdd(n32) {
                return Err(DecodeError::InvalidDate { raw: n.to_string() });
            }
            Ok(Some(n32))
        }
        Cell::Price { value, .. } => {
            if !crate::tdbe::time::is_valid_yyyymmdd(value) {
                return Err(DecodeError::InvalidDate {
                    raw: value.to_string(),
                });
            }
            Ok(Some(value))
        }
        Cell::Timestamp { epoch_ms } => crate::tdbe::time::try_timestamp_to_date(epoch_ms)
            .map(Some)
            .ok_or(DecodeError::TimestampOutOfRange { raw: epoch_ms }),
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Number|Price|Timestamp",
            observed: other.observed_name(),
        }),
    }
}

/// Decode a contract `expiration` cell to a `YYYYMMDD` integer.
///
/// Wildcard responses inject the contract-identity columns, and the
/// `expiration` column legitimately arrives as `Number` (`YYYYMMDD`)
/// or `Text` (ISO `"2026-04-13"`) depending on upstream version —
/// dispatch on the cell's own type rather than coalescing silently.
/// `NullValue` yields `Ok(None)`.
///
/// # Errors
///
/// Returns [`DecodeError::InvalidDate`] for calendar-impossible or
/// non-`i32` numeric payloads and malformed text,
/// [`DecodeError::TypeMismatch`] on any other variant, and
/// [`DecodeError::MissingCell`] when the row is shorter than `idx`.
#[inline]
pub(crate) fn row_contract_expiration(
    row: &[Cell<'_>],
    idx: usize,
) -> Result<Option<i32>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Number(n) => {
            let n32 = match i32::try_from(n) {
                Ok(v) => v,
                Err(_) => return Err(DecodeError::InvalidDate { raw: n.to_string() }),
            };
            if !crate::tdbe::time::is_valid_yyyymmdd(n32) {
                return Err(DecodeError::InvalidDate { raw: n.to_string() });
            }
            Ok(Some(n32))
        }
        Cell::Text(s) => Ok(Some(parse_iso_date(s)?)),
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Number|Text",
            observed: other.observed_name(),
        }),
    }
}

/// Decode a contract `right` cell to its logical character (`'C'` for
/// a call, `'P'` for a put).
///
/// Wildcard responses inject the contract-identity columns; `right`
/// arrives as a `Number` ASCII code (67 / 80) or as `Text`
/// (`"CALL"`/`"C"`/`"PUT"`/`"P"`). Both wire encodings decode to the
/// character so the typed surface never carries the undecoded wire
/// integer. `NullValue` yields `Ok(None)` (the absent-contract-id
/// fill is `'\0'`).
///
/// # Errors
///
/// Returns [`DecodeError::UnknownEnumVariant`] for any value outside
/// the documented vocabulary (including numeric payloads outside
/// `i32`), [`DecodeError::TypeMismatch`] on any other variant, and
/// [`DecodeError::MissingCell`] when the row is shorter than `idx`.
#[inline]
pub(crate) fn row_contract_right(
    row: &[Cell<'_>],
    idx: usize,
) -> Result<Option<char>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Number(n) => match n {
            67 => Ok(Some('C')),
            80 => Ok(Some('P')),
            other => Err(DecodeError::UnknownEnumVariant {
                field: "right",
                raw: other.to_string(),
            }),
        },
        Cell::Text(s) => match s {
            "CALL" | "C" => Ok(Some('C')),
            "PUT" | "P" => Ok(Some('P')),
            other => Err(DecodeError::UnknownEnumVariant {
                field: "right",
                raw: other.to_string(),
            }),
        },
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Number|Text",
            observed: other.observed_name(),
        }),
    }
}

/// Decode an `implied_vol_source` cell to its [`ImpliedVolSource`].
///
/// The binomial Greeks routes send the source as `Text`. `NullValue` yields
/// `Ok(None)`.
///
/// # Errors
///
/// Returns [`DecodeError::UnknownEnumVariant`] for text outside the vendor's
/// vocabulary, [`DecodeError::TypeMismatch`] on any other variant, and
/// [`DecodeError::MissingCell`] when the row is shorter than `idx`.
///
/// [`ImpliedVolSource`]: crate::tdbe::types::enums::ImpliedVolSource
#[inline]
pub(crate) fn row_implied_vol_source(
    row: &[Cell<'_>],
    idx: usize,
) -> Result<Option<crate::tdbe::types::enums::ImpliedVolSource>, DecodeError> {
    let Some(&cell) = row.get(idx) else {
        return Err(DecodeError::MissingCell { column: idx });
    };
    match cell {
        Cell::Text(s) => crate::tdbe::types::enums::ImpliedVolSource::from_wire_text(s)
            .map(Some)
            .ok_or_else(|| DecodeError::UnknownEnumVariant {
                field: "implied_vol_source",
                raw: s.to_owned(),
            }),
        Cell::Null => Ok(None),
        other => Err(DecodeError::TypeMismatch {
            column: idx,
            expected: "Text",
            observed: other.observed_name(),
        }),
    }
}

// The tick decoders, expanded from the tick table: one row decoder per type,
// its public table parser, and its wire-column presence and chain sort key.
//
// An empty response (a holiday, a symbol with no activity) decodes to no rows.
// Otherwise the layout is resolved once, and a required header missing from it
// is schema drift that fails the decode rather than yielding zero-seeded ticks.
// Each row starts from the seeds; a column the response omitted, or a null
// cell, keeps its seed, and a nullable column's presence flag stays false. A
// wildcard response carries the contract columns under their exact wire names.
//
// `CalendarDay` and `OptionContract` are decoded by hand in
// `dual_type_columns`.
macro_rules! tick_decoders {
    ($($(#[$attr:ident])* $name:ident $body:tt)*) => {
        $(crate::__tick! { [$(#[$attr])* $name $body] => tick_decoder {} })*
    };
}

macro_rules! tick_decoder {
    ($name:ident $kind:ident contract $contract:tt doc $doc:tt summary $summary:tt more $more:tt
        required $required:tt columns [$({ $f:ident $w:ident $ty:ident $has:tt $d:tt })*]
        timestamps $timestamps:tt flags $flags:tt) => {
        tick_decoder! { @parse $name $required $contract [$({ $f $w $ty $has })*] }

        impl crate::columns::WireColumns for crate::tdbe::types::tick::$name {
            fn present_columns(headers: &[&str]) -> crate::columns::ColumnPresence {
                tick_decoder!(@present $name headers $contract [$(($w, $f))*])
            }

            fn all_columns() -> crate::columns::ColumnPresence {
                tick_decoder!(@all $contract [$($f)*])
            }
        }

        tick_decoder! { @chain $name $contract }
    };
    (@parse CalendarDay $($rest:tt)*) => {};
    (@parse OptionContract $($rest:tt)*) => {};
    (@parse $name:ident [$($req:ident)*] [$($exp:ident $strike:ident $right:ident)?]
        [$({ $f:ident $w:ident $ty:ident [$($has:ident)?] })*]) => {
        crate::__paste! {
            mod [<$name:snake _layout>] {
                /// Wire position of each column the row decoder reads.
                pub struct Layout {
                    $(pub(super) $w: Option<usize>,)*
                    $(pub(super) $exp: Option<usize>, pub(super) $strike: Option<usize>, pub(super) $right: Option<usize>,)?
                }
            }

            impl DecodeRow for $name {
                type Layout = [<$name:snake _layout>]::Layout;

                fn layout(h: &[&str], rows: usize) -> Result<Self::Layout, DecodeError> {
                    let layout = Self::Layout {
                        $($w: find_header(h, stringify!($w)),)*
                        $(
                            $exp: h.iter().position(|c| *c == stringify!($exp)),
                            $strike: h.iter().position(|c| *c == stringify!($strike)),
                            $right: h.iter().position(|c| *c == stringify!($right)),
                        )?
                    };
                    $(if layout.$req.is_none() {
                        return Err(DecodeError::MissingRequiredHeader {
                            header: stringify!($req),
                            rows,
                            available: h.join(","),
                        });
                    })*
                    Ok(layout)
                }

                fn decode_row(cells: &[Cell<'_>], layout: &Self::Layout, row: usize) -> Result<Self, DecodeError> {
                    let mut tick = $name {
                        $($f: tick_decoder!(@seed $ty), $($has: false,)?)*
                        $($exp: 0, $strike: 0.0, $right: '\0',)?
                    };
                    $(if let Some(idx) = layout.$w
                        && let Some(value) = tick_decoder!(@decoder $f $ty)(cells, idx)
                            .map_err(|err| column_context(err, stringify!($w), row))?
                    {
                        tick.$f = value;
                        $(tick.$has = true;)?
                    })*
                    $(
                        if let Some(idx) = layout.$exp
                            && let Some(value) = row_contract_expiration(cells, idx)
                                .map_err(|err| column_context(err, stringify!($exp), row))?
                        {
                            tick.$exp = value;
                        }
                        if let Some(idx) = layout.$strike
                            && let Some(value) = row_price_f64(cells, idx)
                                .map_err(|err| column_context(err, stringify!($strike), row))?
                        {
                            tick.$strike = value;
                        }
                        if let Some(idx) = layout.$right
                            && let Some(value) = row_contract_right(cells, idx)
                                .map_err(|err| column_context(err, stringify!($right), row))?
                        {
                            tick.$right = value;
                        }
                    )?
                    Ok(tick)
                }
            }
        }
    };
    // The calendar parser renames its wire columns, so its presence has its
    // own table.
    (@present CalendarDay $headers:ident $($rest:tt)*) => {
        crate::columns::present_calendar_day_columns($headers)
    };
    (@present $name:ident $headers:ident [$($cid:ident)*] [$(($w:ident, $f:ident))*]) => {
        crate::columns::present_columns_from(
            $headers,
            &[$((stringify!($w), stringify!($f))),*],
            tick_decoder!(@contract $($cid)*),
        )
    };
    (@contract) => { false };
    (@contract $exp:ident $strike:ident $right:ident) => { true };
    (@all [$($cid:ident)*] [$($f:ident)*]) => {
        crate::columns::ColumnPresence::from_names([$(stringify!($f),)* $(stringify!($cid)),*])
    };
    (@chain $name:ident [$exp:ident $strike:ident $right:ident]) => {
        impl crate::mdds::shard::ChainSortKey for $name {
            fn chain_sort_key(&self) -> Option<crate::mdds::shard::ChainKey> {
                Some(crate::mdds::shard::ChainKey::new(self.$exp, self.$strike, self.$right))
            }
        }
    };
    (@chain $name:ident []) => {
        impl crate::mdds::shard::ChainSortKey for $name {
            fn chain_sort_key(&self) -> Option<crate::mdds::shard::ChainKey> {
                None
            }
        }
    };
    (@seed String) => { String::new() };
    (@seed bool) => { false };
    (@seed right) => { '\0' };
    (@seed implied_vol_source) => { crate::tdbe::types::enums::ImpliedVolSource::OwnQuote };
    (@seed f64) => { 0.0 };
    (@seed price) => { 0.0 };
    (@seed eod_price) => { 0.0 };
    (@seed $ty:ident) => { 0 };
    (@decoder date i32) => { row_date };
    (@decoder underlying_date i32) => { row_date };
    (@decoder $f:ident i32) => { row_number };
    (@decoder $f:ident i64) => { row_number_i64 };
    (@decoder $f:ident f64) => { row_price_f64 };
    (@decoder $f:ident bool) => { row_bool };
    (@decoder $f:ident price) => { row_price_f64 };
    (@decoder $f:ident date) => { row_date };
    (@decoder $f:ident String) => { row_text };
    (@decoder $f:ident right) => { row_contract_right };
    (@decoder $f:ident implied_vol_source) => { row_implied_vol_source };
    (@decoder $f:ident eod_num) => { row_eod_number };
    (@decoder $f:ident eod_num64) => { row_eod_number_i64 };
    (@decoder $f:ident eod_date) => { row_eod_date };
    (@decoder $f:ident eod_price) => { row_price_f64 };
}

crate::__ticks! { tick_decoders {} }
