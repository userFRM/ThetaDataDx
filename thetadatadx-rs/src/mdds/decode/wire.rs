//! A decompressed `DataTable` read in place.
//!
//! The typed decoders read a response chunk from its bytes as they arrived,
//! without first building the generic [`crate::proto::DataTable`]: one pass over the
//! top-level message collects the headers and each row's bytes, and each row's
//! cells are then read into a reused buffer of [`Cell`]s that borrow their text
//! from the chunk. Building the table instead costs a vector per row and a
//! string per text cell, which the decoders read once and drop.
//!
//! The reader follows prost's rules for these messages, so it rejects what
//! `prost::Message::decode` rejects and reads the same values from what it
//! accepts: unknown fields are skipped, a later `data_type` member replaces an
//! earlier one (a repeated `price` or `timestamp` merges into it, field by
//! field), and text must be UTF-8. Every failure is
//! [`DecodeErrorKind::Protobuf`](crate::error::DecodeErrorKind::Protobuf).

use prost::encoding::{DecodeContext, WireType, check_wire_type, decode_key, decode_varint};

use crate::error::Error;

/// One cell of a row, its text borrowed from the response.
///
/// `pub` only because the row decoders' trait names it; the module keeps it
/// inside the crate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cell<'a> {
    /// The `data_type` oneof was not set.
    Unset,
    Text(&'a str),
    Number(i64),
    Price {
        value: i32,
        price_type: i32,
    },
    /// A zoned timestamp; the decoders read only its instant.
    Timestamp {
        epoch_ms: u64,
    },
    Null,
    Boolean(bool),
}

impl Cell<'_> {
    /// The wire type's name, for diagnostics.
    pub(crate) fn observed_name(self) -> &'static str {
        match self {
            Self::Number(_) => "Number",
            Self::Text(_) => "Text",
            Self::Price { .. } => "Price",
            Self::Timestamp { .. } => "Timestamp",
            Self::Null => "NullValue",
            Self::Boolean(_) => "Boolean",
            Self::Unset => "Unset",
        }
    }
}

#[cfg(test)]
impl<'a> From<&'a crate::proto::DataValue> for Cell<'a> {
    fn from(value: &'a crate::proto::DataValue) -> Self {
        use crate::proto::data_value::DataType;
        match &value.data_type {
            None => Self::Unset,
            Some(DataType::Text(text)) => Self::Text(text),
            Some(DataType::Number(n)) => Self::Number(*n),
            Some(DataType::Price(p)) => Self::Price {
                value: p.value,
                price_type: p.r#type,
            },
            Some(DataType::Timestamp(ts)) => Self::Timestamp {
                epoch_ms: ts.epoch_ms,
            },
            Some(DataType::NullValue(_)) => Self::Null,
            Some(DataType::Boolean(b)) => Self::Boolean(*b),
        }
    }
}

/// A decompressed `DataTable`: its headers, and each row's undecoded
/// `DataValueList` bytes.
#[derive(Debug, Default)]
pub(crate) struct WireTable<'a> {
    pub(crate) headers: Vec<&'a str>,
    pub(crate) rows: Vec<&'a [u8]>,
}

impl<'a> WireTable<'a> {
    /// Read the table's top level. A row's own bytes are checked when
    /// [`read_row`] reads it.
    pub(crate) fn parse(mut buf: &'a [u8]) -> Result<Self, Error> {
        let mut table = Self::default();
        while !buf.is_empty() {
            let (tag, wire_type) = decode_key(&mut buf).map_err(protobuf)?;
            match tag {
                1 => table.headers.push(text(wire_type, &mut buf)?),
                2 => table.rows.push(message(wire_type, &mut buf)?),
                _ => skip(wire_type, tag, &mut buf, RECURSION_LIMIT)?,
            }
        }
        Ok(table)
    }

    /// The error of the first row from `from` on that is not a well-formed
    /// row message: the error prost raised for the whole chunk before any of
    /// its cells could fail.
    #[cold]
    pub(crate) fn malformed_row(&self, from: usize) -> Option<Error> {
        let mut cells = Vec::new();
        self.rows[from..]
            .iter()
            .find_map(|row| read_row(row, &mut cells).err())
    }
}

/// Read one row's cells into `cells`, replacing what it held.
pub(crate) fn read_row<'a>(mut buf: &'a [u8], cells: &mut Vec<Cell<'a>>) -> Result<(), Error> {
    cells.clear();
    while !buf.is_empty() {
        let (tag, wire_type) = decode_key(&mut buf).map_err(protobuf)?;
        if tag == 1 {
            cells.push(read_value(message(wire_type, &mut buf)?)?);
        } else {
            skip(wire_type, tag, &mut buf, RECURSION_LIMIT - 1)?;
        }
    }
    Ok(())
}

/// Read one `DataValue`.
// Reason: prost reads `int64` and `int32` fields as the varint's low bits.
#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
fn read_value(mut buf: &[u8]) -> Result<Cell<'_>, Error> {
    let mut cell = Cell::Unset;
    while !buf.is_empty() {
        let (tag, wire_type) = decode_key(&mut buf).map_err(protobuf)?;
        cell = match tag {
            1 => Cell::Text(text(wire_type, &mut buf)?),
            2 => Cell::Number(varint(wire_type, &mut buf)? as i64),
            3 => {
                let (mut value, mut price_type) = match cell {
                    Cell::Price { value, price_type } => (value, price_type),
                    _ => (0, 0),
                };
                let mut price = message(wire_type, &mut buf)?;
                while !price.is_empty() {
                    let (tag, wire_type) = decode_key(&mut price).map_err(protobuf)?;
                    match tag {
                        1 => value = varint(wire_type, &mut price)? as i32,
                        2 => price_type = varint(wire_type, &mut price)? as i32,
                        _ => skip(wire_type, tag, &mut price, RECURSION_LIMIT - 3)?,
                    }
                }
                Cell::Price { value, price_type }
            }
            4 => {
                let mut epoch_ms = match cell {
                    Cell::Timestamp { epoch_ms } => epoch_ms,
                    _ => 0,
                };
                let mut timestamp = message(wire_type, &mut buf)?;
                while !timestamp.is_empty() {
                    let (tag, wire_type) = decode_key(&mut timestamp).map_err(protobuf)?;
                    match tag {
                        1 => epoch_ms = varint(wire_type, &mut timestamp)?,
                        // The zone: checked, and unread by every decoder.
                        2 => {
                            varint(wire_type, &mut timestamp)?;
                        }
                        _ => skip(wire_type, tag, &mut timestamp, RECURSION_LIMIT - 3)?,
                    }
                }
                Cell::Timestamp { epoch_ms }
            }
            5 => {
                varint(wire_type, &mut buf)?;
                Cell::Null
            }
            6 => Cell::Boolean(varint(wire_type, &mut buf)? != 0),
            _ => {
                skip(wire_type, tag, &mut buf, RECURSION_LIMIT - 2)?;
                cell
            }
        };
    }
    Ok(cell)
}

fn varint(wire_type: WireType, buf: &mut &[u8]) -> Result<u64, Error> {
    check_wire_type(WireType::Varint, wire_type).map_err(protobuf)?;
    decode_varint(buf).map_err(protobuf)
}

/// A length-delimited field's bytes.
fn message<'a>(wire_type: WireType, buf: &mut &'a [u8]) -> Result<&'a [u8], Error> {
    check_wire_type(WireType::LengthDelimited, wire_type).map_err(protobuf)?;
    let len = decode_varint(buf).map_err(protobuf)?;
    let len = usize::try_from(len)
        .ok()
        .filter(|len| *len <= buf.len())
        .ok_or_else(|| malformed("buffer underflow"))?;
    let (field, rest) = buf.split_at(len);
    *buf = rest;
    Ok(field)
}

fn text<'a>(wire_type: WireType, buf: &mut &'a [u8]) -> Result<&'a str, Error> {
    std::str::from_utf8(message(wire_type, buf)?)
        .map_err(|_| malformed("invalid string value: data is not UTF-8 encoded"))
}

/// prost's nesting budget for a message it decodes (`prost::RECURSION_LIMIT`,
/// which is private); each nested message has one level less, so a row reads
/// with one less than its table, a cell two less, a price or timestamp three.
const RECURSION_LIMIT: u32 = 100;

/// Skip an unknown field as prost does, with `budget` levels of nesting left
/// for a group's own fields.
fn skip(wire_type: WireType, tag: u32, buf: &mut &[u8], budget: u32) -> Result<(), Error> {
    if wire_type == WireType::StartGroup {
        return skip_group(tag, buf, budget);
    }
    prost::encoding::skip_field(wire_type, tag, buf, DecodeContext::default()).map_err(protobuf)
}

/// Skip a group's fields up to its end. prost keeps the nesting budget inside
/// its decode context, which cannot be built at a lower level from outside
/// the crate, so the group is walked here; protobuf 3 senders never write
/// one.
#[cold]
fn skip_group(tag: u32, buf: &mut &[u8], budget: u32) -> Result<(), Error> {
    loop {
        let (inner_tag, inner_wire_type) = decode_key(buf).map_err(protobuf)?;
        if inner_wire_type == WireType::EndGroup {
            return if inner_tag == tag {
                Ok(())
            } else {
                Err(malformed("unexpected end group tag"))
            };
        }
        if budget <= 1 {
            return Err(malformed("recursion limit reached"));
        }
        skip(inner_wire_type, inner_tag, buf, budget - 1)?;
    }
}

fn protobuf(err: prost::DecodeError) -> Error {
    Error::decode_protobuf(err.to_string())
}

/// A failure the reader detects itself, worded as prost words it.
#[cold]
fn malformed(description: &str) -> Error {
    Error::decode_protobuf(format!("failed to decode Protobuf message: {description}"))
}

#[cfg(test)]
mod tests {
    use prost::Message;

    use super::*;
    use crate::proto;
    use crate::proto::data_value::DataType;

    fn dv(data_type: DataType) -> proto::DataValue {
        proto::DataValue {
            data_type: Some(data_type),
        }
    }

    /// Every cell type, an unset cell, and a header, as prost writes them.
    fn table() -> proto::DataTable {
        proto::DataTable {
            headers: vec!["a".into(), "é".into()],
            data_table: vec![
                proto::DataValueList {
                    values: vec![
                        dv(DataType::Text("SPY".into())),
                        dv(DataType::Number(-7)),
                        dv(DataType::Price(proto::Price {
                            value: -12_345,
                            r#type: 8,
                        })),
                        dv(DataType::Timestamp(proto::ZonedDateTime {
                            epoch_ms: 1_718_371_800_000,
                            zone: 1,
                        })),
                        dv(DataType::NullValue(0)),
                        dv(DataType::Boolean(true)),
                        proto::DataValue { data_type: None },
                    ],
                },
                proto::DataValueList { values: vec![] },
            ],
        }
    }

    fn read_all(bytes: &[u8]) -> Result<(Vec<&str>, Vec<Vec<Cell<'_>>>), Error> {
        let table = WireTable::parse(bytes)?;
        let mut rows = Vec::new();
        for row in &table.rows {
            let mut cells = Vec::new();
            read_row(row, &mut cells)?;
            rows.push(cells);
        }
        Ok((table.headers, rows))
    }

    #[test]
    fn reads_what_prost_writes() {
        let table = table();
        let bytes = table.encode_to_vec();
        let (headers, rows) = read_all(&bytes).unwrap();
        assert_eq!(headers, ["a", "é"]);
        let expected: Vec<Vec<Cell<'_>>> = table
            .data_table
            .iter()
            .map(|row| row.values.iter().map(Cell::from).collect())
            .collect();
        assert_eq!(rows, expected);
    }

    /// The cases where reading in place could part from prost: hand-built
    /// encodings prost never writes but must accept or reject.
    #[test]
    fn accepts_and_rejects_as_prost_does() {
        // DataTable { data_table: [DataValueList { values: [DataValue { .. }] }] }
        // around one `DataValue` body.
        fn field(key: u8, body: &[u8]) -> Vec<u8> {
            let mut out = vec![key];
            prost::encoding::encode_varint(body.len() as u64, &mut out);
            out.extend_from_slice(body);
            out
        }
        fn wrap(value: &[u8]) -> Vec<u8> {
            field(0x12, &field(0x0a, value))
        }
        // `depth` unknown groups of the field `start` opens, each inside the last.
        fn nested_groups(start: u8, depth: usize) -> Vec<u8> {
            [vec![start; depth], vec![start + 1; depth]].concat()
        }
        let cases: &[(&str, Vec<u8>)] = &[
            (
                "later member replaces",
                wrap(&[0x10, 0x05, 0x0a, 0x01, b'x']),
            ),
            (
                "repeated price merges",
                wrap(&[0x1a, 0x02, 0x08, 0x07, 0x1a, 0x02, 0x10, 0x04]),
            ),
            (
                "price after number starts fresh",
                wrap(&[0x10, 0x05, 0x1a, 0x02, 0x10, 0x04]),
            ),
            (
                "repeated timestamp merges",
                wrap(&[0x22, 0x02, 0x08, 0x07, 0x22, 0x02, 0x10, 0x01]),
            ),
            ("boolean varint above one", wrap(&[0x30, 0x02])),
            ("unknown varint field", wrap(&[0x38, 0x01, 0x10, 0x02])),
            (
                "unknown varint field after a member",
                wrap(&[0x10, 0x02, 0x38, 0x01]),
            ),
            (
                "unknown group field",
                wrap(&[0x3b, 0x08, 0x01, 0x3c, 0x10, 0x02]),
            ),
            (
                "negative int32 price",
                wrap(&[
                    0x1a, 0x0b, 0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01,
                ]),
            ),
            ("unknown top-level field", vec![0x18, 0x01]),
            ("number as length-delimited", wrap(&[0x12, 0x00])),
            ("null as length-delimited", wrap(&[0x2a, 0x00])),
            (
                "time zone as length-delimited",
                wrap(&[0x22, 0x02, 0x12, 0x00]),
            ),
            ("text not UTF-8", wrap(&[0x0a, 0x01, 0xff])),
            ("header not UTF-8", vec![0x0a, 0x01, 0xff]),
            ("row length past the end", vec![0x12, 0x05, 0x0a]),
            (
                "price field past its message",
                wrap(&[0x1a, 0x01, 0x08, 0x01]),
            ),
            ("truncated varint", wrap(&[0x10, 0xff])),
            ("tag zero", wrap(&[0x00, 0x01])),
            ("unmatched end group", wrap(&[0x3c])),
            (
                "unknown groups at the table's nesting budget",
                nested_groups(0x1b, 100),
            ),
            (
                "unknown groups past the table's nesting budget",
                nested_groups(0x1b, 101),
            ),
            (
                "unknown groups at a row's nesting budget",
                field(0x12, &nested_groups(0x13, 99)),
            ),
            (
                "unknown groups past a row's nesting budget",
                field(0x12, &nested_groups(0x13, 100)),
            ),
            (
                "unknown groups at a cell's nesting budget",
                wrap(&nested_groups(0x3b, 98)),
            ),
            (
                "unknown groups past a cell's nesting budget",
                wrap(&nested_groups(0x3b, 99)),
            ),
            (
                "unknown groups past a price's nesting budget",
                wrap(&field(0x1a, &nested_groups(0x1b, 98))),
            ),
            (
                "unknown groups past a timestamp's nesting budget",
                wrap(&field(0x22, &nested_groups(0x1b, 98))),
            ),
        ];
        for (name, bytes) in cases {
            let prost = proto::DataTable::decode(bytes.as_slice());
            match (prost, read_all(bytes)) {
                (Ok(table), Ok((headers, rows))) => {
                    let expected: Vec<Vec<Cell<'_>>> = table
                        .data_table
                        .iter()
                        .map(|row| row.values.iter().map(Cell::from).collect())
                        .collect();
                    assert_eq!(headers, table.headers, "{name}");
                    assert_eq!(rows, expected, "{name}");
                }
                (Err(_), Err(Error::Decode { kind, .. })) => {
                    assert!(
                        matches!(kind, crate::error::DecodeErrorKind::Protobuf(_)),
                        "{name}: {kind:?}"
                    );
                }
                (prost, ours) => panic!("{name}: prost {prost:?}, in place {ours:?}"),
            }
        }
    }
}
