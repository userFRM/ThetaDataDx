//! Typed ticks decoded row by row, from either source of cells.
//!
//! Every typed request decodes each chunk from its bytes as they arrived
//! ([`decode_chunk`]), running the type's row decoder over each row's
//! [`Cell`]s.

use super::error::DecodeError;
use super::wire::{Cell, WireTable, read_row};
use crate::error::Error;

/// A tick type decoded one row at a time.
///
/// Declared `pub` only so the feature-gated [`decode_response`] can name it
/// in its bound; it is unreachable outside the crate.
///
/// [`decode_response`]: crate::mdds::stream::decode_response
pub trait DecodeRow: Sized {
    /// The wire position of each column the type reads.
    type Layout;

    /// Resolve the layout from a response's headers, once per response.
    /// `rows` is the response's row count, for the diagnostic.
    ///
    /// # Errors
    ///
    /// [`DecodeError::MissingRequiredHeader`] when a column the type needs
    /// is absent.
    fn layout(headers: &[&str], rows: usize) -> Result<Self::Layout, DecodeError>;

    /// Decode one row's cells. `row` is the row's index, for diagnostics.
    ///
    /// # Errors
    ///
    /// The first cell that breaks its column's rules.
    fn decode_row(
        cells: &[Cell<'_>],
        layout: &Self::Layout,
        row: usize,
    ) -> Result<Self, DecodeError>;
}

/// Decode one chunk's rows onto `out`, under `headers` (the chunk's own, or
/// the response's for a chunk that carries none). A row's diagnostic index
/// is its position in `out`.
///
/// Returns each row's text in column `root`, or nothing when `root` is
/// `None`.
///
/// A malformed message fails as protobuf even when a cell before the
/// malformed bytes fails its column's rules, as when the chunk was decoded
/// whole before any cell was read.
///
/// # Errors
///
/// A protobuf error for malformed bytes, otherwise the first cell or
/// layout error.
pub(crate) fn decode_chunk<'a, T: DecodeRow>(
    table: &WireTable<'a>,
    headers: &[&str],
    root: Option<usize>,
    out: &mut Vec<T>,
) -> Result<Vec<Option<&'a str>>, Error> {
    let mut roots = Vec::new();
    if table.rows.is_empty() {
        return Ok(roots);
    }
    let mut cells = Vec::new();
    let layout = match T::layout(headers, table.rows.len()) {
        Ok(layout) => layout,
        Err(err) => return Err(reject(table, 0, err, &mut cells)),
    };
    out.reserve(table.rows.len());
    if root.is_some() {
        roots.reserve(table.rows.len());
    }
    for (index, row) in table.rows.iter().enumerate() {
        read_row(row, &mut cells)?;
        match T::decode_row(&cells, &layout, out.len()) {
            Ok(tick) => out.push(tick),
            Err(err) => return Err(reject(table, index + 1, err, &mut cells)),
        }
        if let Some(column) = root {
            roots.push(match cells.get(column) {
                Some(Cell::Text(text)) => Some(*text),
                _ => None,
            });
        }
    }
    Ok(roots)
}

/// The error a chunk fails with once `err` was raised before row `from`:
/// the first malformed row after it, or else `err`.
#[cold]
fn reject<'a>(
    table: &WireTable<'a>,
    from: usize,
    err: DecodeError,
    cells: &mut Vec<Cell<'a>>,
) -> Error {
    table.rows[from..]
        .iter()
        .find_map(|row| read_row(row, cells).err())
        .unwrap_or_else(|| err.into())
}

/// Re-shape a single-cell decode error with its column and row: a
/// [`DecodeError::TypeMismatch`] becomes [`DecodeError::ColumnTypeMismatch`]
/// with the schema column name and the row index; every other error
/// (`MissingCell`, `InvalidDate`, `NumericOverflow`, ...) already carries its
/// diagnostic payload and passes through verbatim.
pub(crate) fn column_context(err: DecodeError, header: &'static str, row: usize) -> DecodeError {
    match err {
        DecodeError::TypeMismatch {
            column,
            expected,
            observed,
        } => DecodeError::ColumnTypeMismatch {
            header,
            column,
            row,
            expected,
            observed,
        },
        other => other,
    }
}
