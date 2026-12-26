//! Hand-written parsers for v3 MDDS payload shapes that the macro-generated
//! parser cannot model directly.
//!
//! v3 publishes some columns as text (ISO dates, "PUT"/"CALL" rights, the
//! calendar `type` column) where the schema would otherwise expect numeric
//! cells. The hand-written parsers here dispatch on the cell's own wire
//! type, surfacing mismatches as [`DecodeError::TypeMismatch`] rather than
//! coalescing silently.

use crate::tdbe::types::tick::{CalendarDay, OptionContract};

use super::cell::{
    cell_type, row_contract_expiration, row_contract_right, row_date, row_price_f64, row_text,
};
use super::error::DecodeError;
use super::headers::find_header;
use super::rows::DecodeRow;
use super::wire::Cell;

mod layout {
    /// Wire positions of an `OptionContract` row's columns.
    pub struct OptionContract {
        pub(super) symbol: usize,
        pub(super) expiration: Option<usize>,
        pub(super) strike: Option<usize>,
        pub(super) right: Option<usize>,
    }

    /// Wire positions of a `CalendarDay` row's columns.
    pub struct CalendarDay {
        pub(super) date: Option<usize>,
        pub(super) status: usize,
        pub(super) open: Option<usize>,
        pub(super) close: Option<usize>,
    }
}

/// Hand-written row decoder for `OptionContract` that handles the v3 server's
/// text-formatted fields (expiration as ISO date, right as "PUT"/"CALL").
///
/// The `expiration` and `right` columns legitimately arrive as either `Number`
/// or `Text` depending on the upstream version, so the decoder dispatches on
/// the cell's own type rather than coalescing silently. Mismatched types
/// propagate as [`DecodeError::TypeMismatch`].
impl DecodeRow for OptionContract {
    type Layout = layout::OptionContract;

    fn layout(h: &[&str], rows: usize) -> Result<Self::Layout, DecodeError> {
        // Same schema-drift guard as the generated parsers: "no contracts
        // today" is legitimate, but a rows-present response missing the
        // required `root` column is a silent data-loss trap. The wire column
        // is still named `root` (or `symbol` via the v3 alias in
        // `decode::HEADER_ALIASES`); the `symbol` binding here is the
        // public-API field name documented in the v3 vendor migration guide.
        let Some(symbol) = find_header(h, "root") else {
            return Err(DecodeError::MissingRequiredHeader {
                header: "root",
                rows,
                available: h.join(","),
            });
        };
        Ok(layout::OptionContract {
            symbol,
            expiration: find_header(h, "expiration"),
            strike: find_header(h, "strike"),
            right: find_header(h, "right"),
        })
    }

    fn decode_row(row: &[Cell<'_>], layout: &Self::Layout, _: usize) -> Result<Self, DecodeError> {
        let symbol = row_text(row, layout.symbol)?.unwrap_or_default();

        // Expiration: `Number` carries YYYYMMDD directly; `Text`
        // carries an ISO "YYYY-MM-DD". `NullValue` / absent column -> 0.
        let expiration = match layout.expiration {
            Some(i) => row_contract_expiration(row, i)?.unwrap_or(0),
            None => 0,
        };

        let strike = match layout.strike {
            Some(i) => row_price_f64(row, i)?.unwrap_or(0.0),
            None => 0.0,
        };

        // Right: both wire encodings decode to the logical
        // character — `Number` carries the ASCII code (67 / 80),
        // `Text` carries "PUT"/"CALL"/"P"/"C". Any other value
        // surfaces as `UnknownEnumVariant`. `NullValue` / absent
        // column -> '\0'.
        let right = match layout.right {
            Some(i) => row_contract_right(row, i)?.unwrap_or('\0'),
            None => '\0',
        };

        Ok(OptionContract {
            symbol,
            expiration,
            strike,
            right,
        })
    }
}

/// Parse an ISO date string to a YYYYMMDD integer.
///
/// Accepts both compact `YYYYMMDD` (e.g. `"20260413"`) and ISO
/// `YYYY-MM-DD` (e.g. `"2026-04-13"`). Both shapes are validated
/// through [`crate::tdbe::time::is_valid_yyyymmdd`] /
/// [`crate::tdbe::time::is_valid_gregorian_date`].
///
/// # Errors
///
/// Returns [`DecodeError::InvalidDate`] when the input matches neither
/// documented shape, or when the parsed `(year, month, day)` triple is
/// not a real Gregorian date.
// Reason: date parsing with known-safe integer ranges.
#[allow(clippy::cast_possible_truncation, clippy::missing_panics_doc)]
pub(crate) fn parse_iso_date(s: &str) -> Result<i32, DecodeError> {
    // `YYYY-MM-DD` arrives on every option row, so it is read before the
    // integer parse it always fails.
    if let &[y1, y2, y3, y4, b'-', m1, m2, b'-', d1, d2] = s.as_bytes() {
        let digits = [y1, y2, y3, y4, m1, m2, d1, d2];
        if digits.iter().all(u8::is_ascii_digit) {
            let date = digits.iter().fold(0, |n, d| n * 10 + i32::from(d - b'0'));
            if crate::tdbe::time::is_valid_yyyymmdd(date) {
                return Ok(date);
            }
        }
    }
    if let Ok(n) = s.parse::<i32>() {
        if crate::tdbe::time::is_valid_yyyymmdd(n) {
            return Ok(n);
        }
        return Err(DecodeError::InvalidDate { raw: s.to_string() });
    }
    let mut parts = s.split('-');
    if let (Some(y), Some(m), Some(d), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
        && let (Ok(y), Ok(m), Ok(d)) = (y.parse::<i32>(), m.parse::<u32>(), d.parse::<u32>())
        && crate::tdbe::time::is_valid_gregorian_date(y, m, d)
    {
        return Ok(y * 10_000 + (m as i32) * 100 + (d as i32));
    }
    Err(DecodeError::InvalidDate { raw: s.to_string() })
}

/// Parse a time string `"HH:MM:SS"` to milliseconds from midnight.
///
/// Used on the v3 calendar `open` / `close` columns. Components are
/// validated against `0..=23` / `0..=59` / `0..=59`.
///
/// # Errors
///
/// Returns [`DecodeError::InvalidTime`] when the input does not split
/// into three colon-delimited integer components, or when any
/// component is outside its clock range.
pub(crate) fn parse_time_text(s: &str) -> Result<i32, DecodeError> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() == 3
        && let (Ok(h), Ok(m), Ok(sec)) = (
            parts[0].parse::<i32>(),
            parts[1].parse::<i32>(),
            parts[2].parse::<i32>(),
        )
        && (0..=23).contains(&h)
        && (0..=59).contains(&m)
        && (0..=59).contains(&sec)
    {
        return Ok((h * 3_600 + m * 60 + sec) * 1_000);
    }
    Err(DecodeError::InvalidTime { raw: s.to_string() })
}

/// Map a v3 calendar `type` text to a [`crate::tdbe::CalendarStatus`].
///
/// The status vocabulary is the exported [`crate::tdbe::CalendarStatus`] enum
/// — the typed form of the vendor's text values (`open` /
/// `early_close` / `full_close` / `weekend`). Returns
/// [`DecodeError::UnknownEnumVariant`] when the text falls outside the
/// documented vendor vocabulary so a future schema change surfaces as
/// a loud typed error instead of a silent mis-classification.
fn calendar_type_text(s: &str) -> Result<crate::tdbe::CalendarStatus, DecodeError> {
    crate::tdbe::CalendarStatus::from_wire_text(s).ok_or(DecodeError::UnknownEnumVariant {
        field: "calendar.type",
        raw: s.to_string(),
    })
}

/// Hand-written row decoder for `CalendarDay` that handles the v3 server's
/// text-formatted fields.
///
/// The v3 MDDS server sends calendar data with different column names and types
/// than the generated parser expects:
///
/// | Schema field | Server header | Server type | Mapping                               |
/// |--------------|---------------|-------------|---------------------------------------|
/// | `date`       | `date`        | Text        | "2025-01-01" -> 20250101              |
/// | `open_time`  | `open`        | Text / Null | "09:30:00" -> 34200000 ms             |
/// | `close_time` | `close`       | Text / Null | "16:00:00" -> 57600000 ms             |
/// | `status`     | `type`        | Text        | [`crate::tdbe::CalendarStatus`] vocabulary   |
///
/// Note: `calendar_on_date` and `calendar_open_today` omit the `date`
/// column (the `date` field is `0` on those rows). The `type` column is
/// required whenever the response has rows — it is the source of
/// `status`, so its absence is schema drift and
/// surfaces as [`DecodeError::MissingRequiredHeader`] rather than a
/// silent closed-day fill. Each column dispatches on the cell's own
/// type rather than coalescing silently — mismatched types propagate as
/// [`DecodeError::TypeMismatch`].
impl DecodeRow for CalendarDay {
    type Layout = layout::CalendarDay;

    fn layout(h: &[&str], rows: usize) -> Result<Self::Layout, DecodeError> {
        let Some(status) = h.iter().position(|&s| s == "type") else {
            return Err(DecodeError::MissingRequiredHeader {
                header: "type",
                rows,
                available: h.join(","),
            });
        };
        Ok(layout::CalendarDay {
            date: h.iter().position(|&s| s == "date"),
            status,
            open: h.iter().position(|&s| s == "open"),
            close: h.iter().position(|&s| s == "close"),
        })
    }

    fn decode_row(row: &[Cell<'_>], layout: &Self::Layout, _: usize) -> Result<Self, DecodeError> {
        // date: Number carries YYYYMMDD (bounds-checked against i32
        // then validated as a Gregorian date), Timestamp converts to
        // ET date, Text "YYYY-MM-DD" parses to YYYYMMDD. `NullValue`
        // / absent column -> 0.
        let date = match layout.date {
            Some(i) => row_date(row, i)?.unwrap_or(0),
            None => 0,
        };

        // type: Text "open"/"full_close"/"early_close"/"weekend"
        // (the documented v3 wire shape). The `type` column is the
        // source of `status`, so a present-
        // but-null cell on a rows-present response is malformed: a
        // calendar row that carries no day type cannot be classified.
        // Reject it as a typed decode error rather than coalescing to
        // a conservative closed-day fill, matching the strict policy
        // `row_calendar_status` applies on every other typed column.
        let status = match cell_type(row, layout.status)? {
            Cell::Text(s) => calendar_type_text(s)?,
            other => {
                return Err(DecodeError::TypeMismatch {
                    column: layout.status,
                    expected: "Text",
                    observed: match other {
                        Cell::Null => "Null",
                        other => other.observed_name(),
                    },
                });
            }
        };

        Ok(CalendarDay {
            date,
            open_time: decode_calendar_time(row, layout.open)?,
            close_time: decode_calendar_time(row, layout.close)?,
            status,
        })
    }
}

/// Decode a calendar `open`/`close` column to ms-of-day.
///
/// `Text "HH:MM:SS"` flows through [`parse_time_text`]. `Number`
/// carries ms-of-day directly; the wire `int64` is bounds-checked
/// against `i32` and the resulting value against `0..=86_400_000`.
/// `NullValue` / absent column -> `0`.
///
/// # Errors
///
/// Returns [`DecodeError::NumericOverflow`] when the wire `int64`
/// exceeds `i32`, [`DecodeError::InvalidTime`] when the value is
/// outside the ms-of-day window, and [`DecodeError::TypeMismatch`]
/// for any other cell variant.
fn decode_calendar_time(row: &[Cell<'_>], idx: Option<usize>) -> Result<i32, DecodeError> {
    let Some(i) = idx else {
        return Ok(0);
    };
    match cell_type(row, i)? {
        Cell::Text(s) => parse_time_text(s),
        Cell::Number(n) => {
            let n32 = i32::try_from(n)
                .map_err(|_| DecodeError::NumericOverflow { raw: n.to_string() })?;
            if !(0..=86_400_000).contains(&n32) {
                return Err(DecodeError::InvalidTime { raw: n.to_string() });
            }
            Ok(n32)
        }
        Cell::Null => Ok(0),
        other => Err(DecodeError::TypeMismatch {
            column: i,
            expected: "Text|Number",
            observed: other.observed_name(),
        }),
    }
}
