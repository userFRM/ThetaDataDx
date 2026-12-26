//! FIT nibble decoder — the core compression codec for FPSS tick data.
//!
//! FIT delta-decode codec for the FPSS tick wire format.
//!
//! # Wire Format
//!
//! Each byte encodes two nibbles: high (bits 7-4) and low (bits 3-0).
//!
//! | Nibble | Meaning                                                           |
//! |--------|-------------------------------------------------------------------|
//! | 0-9    | Decimal digit — accumulated left-to-right into current integer    |
//! | 0xB    | `FIELD_SEPARATOR` — flush integer to output, advance slot index     |
//! | 0xC    | `ROW_SEPARATOR` — flush, zero-fill slots to index 4, jump to 5      |
//! | 0xD    | END — flush current integer, terminate, return field count        |
//! | 0xE    | NEGATIVE — next flushed integer is negated                        |
//!
//! Digits accumulate as they arrive, `value = value * 10 + digit`, in wrapping
//! i32 like the reference client's 32-bit accumulator. A field without digits
//! flushes as 0, so back-to-back separators emit a 0 field.
//!
//! # Special Prefix
//!
//! If the first byte is `0xCE` (DATE marker), skip it and set `is_date = true`.
//! When a row ends after a DATE marker, `read_changes` returns 0.

/// Sentinel nibble values decoded from the FIT wire format.
const FIELD_SEP: u8 = 0xB;
const ROW_SEP: u8 = 0xC;
const END: u8 = 0xD;
const NEGATIVE: u8 = 0xE;

/// Row spacing constant in the FIT wire format: after a `ROW_SEPARATOR`, the
/// field index jumps to this value (zero-filling slots 0..4, skipping to 5).
const SPACING: usize = 5;

/// Maximum number of decimal digits that can accumulate before a flush.
/// 10 digits covers the full range of i32 (`2_147_483_647` = 10 digits).
const MAX_DIGITS: usize = 10;

/// DATE marker byte (`0xCE`) prefixing a date row in the FIT wire format.
const DATE_MARKER: u8 = 0xCE;

/// Stateful FIT stream reader.
///
/// Holds a position cursor into a byte buffer and decodes one row at a time
/// via [`FitReader::read_changes`]. The caller is responsible for delta-accumulation
/// across rows (see module-level docs).
pub struct FitReader<'a> {
    buf: &'a [u8],
    pos: usize,
    /// Set to `true` when the current row was preceded by a DATE marker (0xCE).
    pub is_date: bool,
    /// Set by [`FitReader::read_changes`] to `true` when the row terminated on
    /// an `END` nibble and `false` when the buffer was exhausted before an
    /// `END` was seen. A `false` value flags a truncated row: the decoder
    /// flushed whatever partial integer it had, so the field count and the
    /// trailing slots are not trustworthy. Callers on the live stream reject
    /// such a row rather than emit a zero-filled tick.
    pub row_complete: bool,
}

impl<'a> FitReader<'a> {
    /// Create a new reader over `buf`, starting at byte offset 0.
    #[inline]
    #[must_use]
    pub fn new(buf: &'a [u8]) -> Self {
        Self {
            buf,
            pos: 0,
            is_date: false,
            row_complete: false,
        }
    }

    /// Decode one row of FIT-encoded changes into `alloc`.
    ///
    /// Returns the number of fields written (i.e. `idx + 1` after the END nibble),
    /// or `0` if the row was a DATE marker row.
    ///
    /// A DATE marker row reports `0` fields; callers use `is_date` to
    /// distinguish a DATE row from a legitimate 0-field row.
    ///
    /// After the call, [`row_complete`](Self::row_complete) reports whether the
    /// row terminated on an `END` nibble (`true`) or the buffer ran out first
    /// (`false`). A `false` result means the returned field count came from a
    /// truncated row and the trailing slots are not trustworthy; callers that
    /// read fixed field positions reject such a row instead of treating the
    /// zero-filled buffer as a valid tick.
    ///
    /// # Panics
    ///
    /// Does **not** panic — if `alloc` is too short, excess fields are silently
    /// dropped, leaving the caller-sized array intact.
    #[inline]
    pub fn read_changes(&mut self, alloc: &mut [i32]) -> usize {
        self.is_date = false;
        self.row_complete = false;

        // Check for DATE marker prefix.
        if self.pos < self.buf.len() && self.buf[self.pos] == DATE_MARKER {
            self.is_date = true;
            self.pos += 1;
            // Consume until END nibble, then return 0. `row_complete` mirrors
            // whether the marker row actually carried its terminating END.
            self.row_complete = self.skip_to_end();
            return 0;
        }

        let mut idx: usize = 0;
        let mut value: i32 = 0;
        let mut count: usize = 0;
        let mut negative = false;
        let mut row_overflowed = false;

        while self.pos < self.buf.len() {
            let byte = self.buf[self.pos];
            self.pos += 1;

            let high = byte >> 4;
            let low = byte & 0x0F;

            // Process high nibble, then low nibble.
            // Each returns true if the row has ended (END nibble encountered).
            if Self::process_nibble(
                high,
                alloc,
                &mut idx,
                &mut value,
                &mut count,
                &mut negative,
                &mut row_overflowed,
            ) {
                self.row_complete = !row_overflowed;
                return idx;
            }
            if Self::process_nibble(
                low,
                alloc,
                &mut idx,
                &mut value,
                &mut count,
                &mut negative,
                &mut row_overflowed,
            ) {
                self.row_complete = !row_overflowed;
                return idx;
            }
        }

        // Buffer exhausted without END nibble, so flush whatever we have. The
        // row is truncated: `row_complete` stays `false` so callers can reject
        // it rather than emit a partial/zero-filled tick.
        if count > 0 || negative {
            let val = signed(value, negative);
            if idx < alloc.len() {
                alloc[idx] = val;
            }
            idx += 1;
        }
        idx
    }

    /// Process a single nibble.
    ///
    /// Returns `true` if this nibble was an END marker (row complete).
    #[inline]
    fn process_nibble(
        nibble: u8,
        alloc: &mut [i32],
        idx: &mut usize,
        value: &mut i32,
        count: &mut usize,
        negative: &mut bool,
        row_overflowed: &mut bool,
    ) -> bool {
        match nibble {
            0..=9 => {
                // Accumulate decimal digit.
                if *count < MAX_DIGITS {
                    *value = value.wrapping_mul(10).wrapping_add(i32::from(nibble));
                    *count += 1;
                } else {
                    // The reference client has no budget here: it indexes a
                    // ten-entry power table and throws on an eleventh digit,
                    // so the row never reaches its consumer. Mark the row
                    // unusable rather than delivering a value it would never
                    // have produced.
                    *row_overflowed = true;
                }
                false
            }
            FIELD_SEP => {
                // Flush current integer, advance to next slot.
                let val = signed(*value, *negative);
                if *idx < alloc.len() {
                    alloc[*idx] = val;
                }
                *idx += 1;
                *value = 0;
                *count = 0;
                *negative = false;
                false
            }
            ROW_SEP => {
                // Flush current integer.
                let val = signed(*value, *negative);
                if *idx < alloc.len() {
                    alloc[*idx] = val;
                }
                *idx += 1;
                *value = 0;
                *count = 0;
                *negative = false;
                // Zero-fill up to index SPACING-1, advancing idx to SPACING.
                while *idx < SPACING {
                    if *idx < alloc.len() {
                        alloc[*idx] = 0;
                    }
                    *idx += 1;
                }
                // Align the next row at SPACING. A spec-conforming row ends
                // exactly at SPACING after the zero-fill above. Guard against
                // a hostile row that already advanced past SPACING: resetting
                // `idx` downward would rewind it over already-decoded slots
                // and silently corrupt them. Never move `idx` backward.
                if *idx < SPACING {
                    *idx = SPACING;
                }
                false
            }
            END => {
                // Flush and terminate.
                let val = signed(*value, *negative);
                if *idx < alloc.len() {
                    alloc[*idx] = val;
                }
                *idx += 1;
                true
            }
            NEGATIVE => {
                *negative = true;
                false
            }
            _ => {
                // Nibble 0xA (10) and 0xF (15) are unused in the FIT decode path.
                // The wire format ignores them silently.
                false
            }
        }
    }

    /// Consume bytes until an END nibble is found (used after DATE marker).
    ///
    /// Returns `true` if an `END` nibble was reached, `false` if the buffer was
    /// exhausted first (a truncated DATE row).
    fn skip_to_end(&mut self) -> bool {
        while self.pos < self.buf.len() {
            let byte = self.buf[self.pos];
            self.pos += 1;
            if (byte >> 4) == END || (byte & 0x0F) == END {
                return true;
            }
        }
        false
    }
}

/// The accumulated magnitude with its sign applied.
#[inline]
fn signed(value: i32, negative: bool) -> i32 {
    if negative {
        value.wrapping_neg()
    } else {
        value
    }
}

/// Apply delta decompression to a tick row.
///
/// `n_fields` is the number of fields returned by `read_changes` for this row.
/// For fields `0..n_fields`, `tick[i] += prev[i]` (delta accumulation).
/// For fields `n_fields..total_slots`, `tick[i] = prev[i]` (carry forward).
///
/// The first row of a stream should be passed through without calling this
/// (its values are absolute).
///
/// Uses `wrapping_add` for protocol parity: the wire format's 32-bit
/// addition wraps silently on overflow, so this yields identical bit
/// patterns for extreme delta values near i32 boundaries.
#[inline]
pub fn apply_deltas(tick: &mut [i32], prev: &[i32], n_fields: usize) {
    let len = tick.len().min(prev.len());
    let n = n_fields.min(len);
    for i in 0..n {
        tick[i] = tick[i].wrapping_add(prev[i]);
    }
    // Carry forward remaining fields from previous tick.
    if n < len {
        tick[n..len].copy_from_slice(&prev[n..len]);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // Helper: pack two nibbles into a byte.
    fn pack(high: u8, low: u8) -> u8 {
        (high << 4) | (low & 0x0F)
    }

    /// A digit run longer than the reference client can represent must not
    /// reach a caller. Its power-of-ten table has ten entries and it throws
    /// on an eleventh digit, so the row never arrives; this decoder marks the
    /// row unusable instead of delivering a saturated value the reference
    /// would never have produced.
    #[test]
    fn an_overlong_digit_run_makes_the_row_unusable() {
        // Eleven digits, then END.
        let mut nibbles: Vec<u8> = vec![1];
        nibbles.extend(std::iter::repeat_n(0u8, 10));
        nibbles.push(END);
        let mut bytes = Vec::new();
        for pair in nibbles.chunks(2) {
            let hi = pair[0];
            let lo = if pair.len() > 1 { pair[1] } else { END };
            bytes.push((hi << 4) | lo);
        }
        let mut alloc = [0i32; 8];
        let mut reader = FitReader::new(&bytes);
        let _ = reader.read_changes(&mut alloc);
        assert!(
            !reader.row_complete,
            "a run the reference cannot represent must leave the row unusable"
        );
    }

    #[test]
    fn single_field_end() {
        // Encode "42" then END.
        // High nibble 4, low nibble 2 → byte 0x42
        // High nibble END (0xD), low nibble 0 (don't care) → byte 0xD0
        let data = [pack(4, 2), pack(END, 0)];
        let mut alloc = [0i32; 8];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 1);
        assert_eq!(alloc[0], 42);
    }

    #[test]
    fn two_fields_comma_then_end() {
        // "12,34\n"
        // 1, 2 → 0x12
        // COMMA(B), 3 → 0xB3
        // 4, END(D) → 0x4D
        let data = [pack(1, 2), pack(FIELD_SEP, 3), pack(4, END)];
        let mut alloc = [0i32; 8];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 2);
        assert_eq!(alloc[0], 12);
        assert_eq!(alloc[1], 34);
    }

    #[test]
    fn negative_value() {
        // "-5\n"
        // NEGATIVE(E), 5 → 0xE5
        // END(D), 0 → 0xD0
        let data = [pack(NEGATIVE, 5), pack(END, 0)];
        let mut alloc = [0i32; 8];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 1);
        assert_eq!(alloc[0], -5);
    }

    #[test]
    fn negative_multi_digit() {
        // "-123,45\n"
        // NEGATIVE(E), 1 → 0xE1
        // 2, 3 → 0x23
        // COMMA(B), 4 → 0xB4
        // 5, END(D) → 0x5D
        let data = [
            pack(NEGATIVE, 1),
            pack(2, 3),
            pack(FIELD_SEP, 4),
            pack(5, END),
        ];
        let mut alloc = [0i32; 8];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 2);
        assert_eq!(alloc[0], -123);
        assert_eq!(alloc[1], 45);
    }

    #[test]
    fn row_separator_zero_fills() {
        // "7/99\n"
        // 7, SLASH(C) → 0x7C
        // 9, 9 → 0x99
        // END(D), 0 → 0xD0
        //
        // Expected: alloc[0]=7, alloc[1..4]=0, alloc[5]=99 → n=6
        let data = [pack(7, ROW_SEP), pack(9, 9), pack(END, 0)];
        let mut alloc = [0i32; 16];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 6);
        assert_eq!(alloc[0], 7);
        assert_eq!(alloc[1], 0);
        assert_eq!(alloc[2], 0);
        assert_eq!(alloc[3], 0);
        assert_eq!(alloc[4], 0);
        assert_eq!(alloc[5], 99);
    }

    #[test]
    fn row_separator_does_not_rewind_past_decoded_slots() {
        // Hostile row: more than SPACING fields precede a ROW_SEP, so `idx`
        // has already advanced beyond SPACING when the separator is read.
        // Resetting `idx` down to SPACING here would rewind it over the slot
        // holding the sixth value and let the trailing field overwrite it.
        // Encode: 1,2,3,4,5,6 then ROW_SEP then 7 then END.
        // 1, FIELD_SEP   → 0x1B
        // 2, FIELD_SEP   → 0x2B
        // 3, FIELD_SEP   → 0x3B
        // 4, FIELD_SEP   → 0x4B
        // 5, FIELD_SEP   → 0x5B
        // 6, ROW_SEP     → 0x6C
        // 7, END         → 0x7D
        let data = [
            pack(1, FIELD_SEP),
            pack(2, FIELD_SEP),
            pack(3, FIELD_SEP),
            pack(4, FIELD_SEP),
            pack(5, FIELD_SEP),
            pack(6, ROW_SEP),
            pack(7, END),
        ];
        let mut alloc = [0i32; 16];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        // The first six slots keep their decoded values — none are clobbered.
        assert_eq!(alloc[0], 1);
        assert_eq!(alloc[1], 2);
        assert_eq!(alloc[2], 3);
        assert_eq!(alloc[3], 4);
        assert_eq!(alloc[4], 5);
        assert_eq!(alloc[5], 6, "decoded slot was rewound and overwritten");
        // The trailing field lands in the next slot, not on top of slot 5.
        assert_eq!(alloc[6], 7);
        assert_eq!(n, 7);
    }

    #[test]
    fn empty_fields_flush_as_zero() {
        // ",," → two commas then END = three fields, all zero.
        // COMMA(B), COMMA(B) → 0xBB
        // END(D), 0 → 0xD0
        let data = [pack(FIELD_SEP, FIELD_SEP), pack(END, 0)];
        let mut alloc = [99i32; 8]; // Fill with sentinel to verify overwrites.
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 3);
        assert_eq!(alloc[0], 0);
        assert_eq!(alloc[1], 0);
        assert_eq!(alloc[2], 0);
    }

    #[test]
    fn date_marker_returns_zero() {
        // DATE marker prefix (0xCE) followed by some content and END.
        // 0xCE, then anything, then a byte containing END nibble.
        let data = [DATE_MARKER, pack(1, 2), pack(END, 0)];
        let mut alloc = [0i32; 8];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 0);
        assert!(reader.is_date);
    }

    #[test]
    fn multi_row_sequential() {
        // Two rows back-to-back.
        // Row 1: "5,3\n"   → 5, COMMA, 3, END
        // Row 2: "1,2\n"   → 1, COMMA, 2, END
        let data = [
            pack(5, FIELD_SEP),
            pack(3, END),
            pack(1, FIELD_SEP),
            pack(2, END),
        ];
        let mut alloc = [0i32; 8];
        let mut reader = FitReader::new(&data);

        let n1 = reader.read_changes(&mut alloc);
        assert_eq!(n1, 2);
        assert_eq!(alloc[0], 5);
        assert_eq!(alloc[1], 3);

        let mut alloc2 = [0i32; 8];
        let n2 = reader.read_changes(&mut alloc2);
        assert_eq!(n2, 2);
        assert_eq!(alloc2[0], 1);
        assert_eq!(alloc2[1], 2);
    }

    #[test]
    fn delta_decompression() {
        // First row absolute: [100, 200, 50]
        // Second row deltas:  [  5,  -3, 10]
        // After apply_deltas: [105, 197, 60]
        let prev = [100i32, 200, 50];
        let mut tick = [5i32, -3, 10];
        apply_deltas(&mut tick, &prev, 3);
        assert_eq!(tick, [105, 197, 60]);
    }

    #[test]
    fn delta_trailing_fields_carried_forward() {
        // prev has 5 fields, delta row only updates first 2.
        // Fields 2..5 are copied from prev.
        let prev = [10i32, 20, 30, 40, 50];
        let mut tick = [1i32, -2, 0, 0, 0];
        apply_deltas(&mut tick, &prev, 2);
        assert_eq!(tick, [11, 18, 30, 40, 50]);
    }

    #[test]
    fn large_value() {
        // Encode 1_999_999_999 → close to i32 max.
        // Digits: 1, 9, 9, 9, 9, 9, 9, 9, 9, 9
        let data = [
            pack(1, 9),
            pack(9, 9),
            pack(9, 9),
            pack(9, 9),
            pack(9, 9),
            pack(END, 0),
        ];
        let mut alloc = [0i32; 4];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 1);
        assert_eq!(alloc[0], 1_999_999_999);
    }

    #[test]
    fn realistic_trade_tick_row() {
        // Simulate a trade tick: ms_of_day=34200000, seq=1, ext1-4=0, cond=0,
        // size=100, exchange=4, price=15025, cond_flags=0, price_flags=0,
        // volume_type=0, records_back=0, price_type=1, date=20240315
        //
        // FIT encoding (before ROW_SEP, fields 0-3 are ms/seq/ext1/ext2):
        //   "34200000,1/100,4,15025,,,,,1,20240315\n"
        //
        // Let's encode: 34200000 COMMA 1 SLASH 100 COMMA 4 COMMA 15025 COMMA
        //   COMMA COMMA COMMA COMMA 1 COMMA 20240315 END
        //
        // We'll build this byte-by-byte.
        let data = vec![
            // 34200000: digits 3,4,2,0,0,0,0,0
            pack(3, 4),
            pack(2, 0),
            pack(0, 0),
            pack(0, 0),
            // COMMA, 1
            pack(FIELD_SEP, 1),
            // SLASH (zero-fills ext1..ext4), then 100: 1,0,0
            pack(ROW_SEP, 1),
            pack(0, 0),
            // COMMA, 4
            pack(FIELD_SEP, 4),
            // COMMA, 15025: 1,5,0,2,5
            pack(FIELD_SEP, 1),
            pack(5, 0),
            pack(2, 5),
            // Five empty COMMAd fields (cond_flags, price_flags, volume_type,
            // records_back, then price_type=1)
            pack(FIELD_SEP, FIELD_SEP),
            pack(FIELD_SEP, FIELD_SEP),
            pack(FIELD_SEP, 1),
            // COMMA, 20240315: 2,0,2,4,0,3,1,5
            pack(FIELD_SEP, 2),
            pack(0, 2),
            pack(4, 0),
            pack(3, 1),
            pack(5, END),
        ];

        let mut alloc = [0i32; 32];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);

        // Fields: [0]=ms_of_day, [1]=seq, [2..4]=zero (ext1..ext4 from slash),
        //         [5]=size(100), [6]=exchange(4), [7]=price(15025),
        //         [8..11]=0 (empty commas), [12]=price_type(1), [13]=date(20240315)
        assert_eq!(n, 14);
        assert_eq!(alloc[0], 34200000); // ms_of_day
        assert_eq!(alloc[1], 1); // sequence
        assert_eq!(alloc[2], 0); // ext_condition1
        assert_eq!(alloc[3], 0); // ext_condition2
        assert_eq!(alloc[4], 0); // ext_condition3 (zero-filled by ROW_SEP)
        assert_eq!(alloc[5], 100); // size
        assert_eq!(alloc[6], 4); // exchange
        assert_eq!(alloc[7], 15025); // price
        assert_eq!(alloc[8], 0); // condition_flags
        assert_eq!(alloc[9], 0); // price_flags
        assert_eq!(alloc[10], 0); // volume_type
        assert_eq!(alloc[11], 0); // records_back
        assert_eq!(alloc[12], 1); // price_type
        assert_eq!(alloc[13], 20240315); // date
    }

    #[test]
    fn zero_value_end() {
        // Just END immediately — should produce one field with value 0.
        let data = [pack(END, 0)];
        let mut alloc = [99i32; 4];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 1);
        assert_eq!(alloc[0], 0);
    }

    #[test]
    fn negative_zero_flushes_as_zero() {
        // NEGATIVE then immediately END → -0 = 0.
        let data = [pack(NEGATIVE, END)];
        let mut alloc = [99i32; 4];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 1);
        assert_eq!(alloc[0], 0);
    }

    #[test]
    fn row_sep_with_empty_pre_slash_field() {
        // "/" immediately — empty field (value 0) before slash, then "8\n"
        // SLASH, 8 → 0xC8
        // END, 0 → 0xD0
        let data = [pack(ROW_SEP, 8), pack(END, 0)];
        let mut alloc = [99i32; 16];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 6);
        assert_eq!(alloc[0], 0); // empty pre-slash field
        assert_eq!(alloc[1], 0); // zero-filled
        assert_eq!(alloc[2], 0);
        assert_eq!(alloc[3], 0);
        assert_eq!(alloc[4], 0);
        assert_eq!(alloc[5], 8);
    }

    #[test]
    fn delta_full_round_trip() {
        // Simulate a two-row FIT stream with delta decompression.
        // Row 1 (absolute): [1000, 50, 200]
        // Row 2 (delta):    [   5, -3,  10]
        // After delta:      [1005, 47, 210]

        // Encode row 1: "1000,50,200\n"
        let row1 = [
            pack(1, 0),
            pack(0, 0),
            pack(FIELD_SEP, 5),
            pack(0, FIELD_SEP),
            pack(2, 0),
            pack(0, END),
        ];
        // Encode row 2: "5,-3,10\n"
        let row2 = [
            pack(5, FIELD_SEP),
            pack(NEGATIVE, 3),
            pack(FIELD_SEP, 1),
            pack(0, END),
        ];
        let mut data = Vec::new();
        data.extend_from_slice(&row1);
        data.extend_from_slice(&row2);

        let mut reader = FitReader::new(&data);

        // Read row 1 (absolute).
        let mut prev = [0i32; 8];
        let n1 = reader.read_changes(&mut prev);
        assert_eq!(n1, 3);
        assert_eq!(prev[0], 1000);
        assert_eq!(prev[1], 50);
        assert_eq!(prev[2], 200);

        // Read row 2 (deltas).
        let mut tick = [0i32; 8];
        let n2 = reader.read_changes(&mut tick);
        assert_eq!(n2, 3);
        assert_eq!(tick[0], 5);
        assert_eq!(tick[1], -3);
        assert_eq!(tick[2], 10);

        // Apply deltas.
        apply_deltas(&mut tick, &prev, n2);
        assert_eq!(tick[0], 1005);
        assert_eq!(tick[1], 47);
        assert_eq!(tick[2], 210);
    }

    #[test]
    fn alloc_too_small_does_not_panic() {
        // More fields than alloc has space. Should not panic.
        // "1,2,3,4,5\n"
        let data = [
            pack(1, FIELD_SEP),
            pack(2, FIELD_SEP),
            pack(3, FIELD_SEP),
            pack(4, FIELD_SEP),
            pack(5, END),
        ];
        let mut alloc = [0i32; 2]; // Only room for 2.
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        // Should return total field count (5), even though alloc only stored 2.
        assert_eq!(n, 5);
        assert_eq!(alloc[0], 1);
        assert_eq!(alloc[1], 2);
    }

    #[test]
    fn complete_row_reports_row_complete() {
        // A well-formed row terminating on END sets `row_complete`.
        let data = [pack(4, 2), pack(END, 0)];
        let mut alloc = [0i32; 8];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 1);
        assert_eq!(alloc[0], 42);
        assert!(reader.row_complete, "END-terminated row must be complete");
    }

    #[test]
    fn truncated_row_missing_end_is_not_complete() {
        // "123" with NO END nibble: buffer is exhausted mid-row. The reader
        // flushes the partial integer but must flag the row as incomplete so
        // the caller can reject it rather than emit a partial tick.
        let data = [pack(1, 2), pack(3, 0)];
        let mut alloc = [0i32; 8];
        let mut reader = FitReader::new(&data);
        let _ = reader.read_changes(&mut alloc);
        assert!(
            !reader.row_complete,
            "row without an END nibble must report incomplete"
        );
    }

    #[test]
    fn truncated_mid_field_is_not_complete() {
        // A field separator then digits, then EOF with no END.
        // "12," then "34" and the buffer ends with no terminating END.
        let data = [pack(1, 2), pack(FIELD_SEP, 3), pack(4, 0)];
        let mut alloc = [0i32; 8];
        let mut reader = FitReader::new(&data);
        let _ = reader.read_changes(&mut alloc);
        assert!(
            !reader.row_complete,
            "truncated multi-field row must report incomplete"
        );
    }

    #[test]
    fn empty_buffer() {
        let data: [u8; 0] = [];
        let mut alloc = [0i32; 4];
        let mut reader = FitReader::new(&data);
        let n = reader.read_changes(&mut alloc);
        assert_eq!(n, 0);
    }

    // ---------------------------------------------------------------------------
    // Property-based tests
    // ---------------------------------------------------------------------------
    //
    // FIT is a wire format the SDK only DECODES; the protocol-level encoder
    // lives on the server side. To run a round-trip property test
    // we build a minimal in-test encoder that emits a single-row FIT byte
    // stream from a sequence of `i32` field values, then assert that the
    // production `FitReader` decodes the same values back. The encoder is
    // strictly a test fixture — it lives in `cfg(test)` and never ships.
    //
    // Boundary coverage:
    //   * Field values cover the full `i32` range, including `i32::MIN`,
    //     `i32::MAX`, and zero.
    //   * Row widths cover `1..=8` fields, exercising the FIELD_SEPARATOR
    //     path between adjacent integers and the END-only single-field
    //     row.

    use proptest::prelude::*;

    /// Test-only single-row FIT encoder.
    ///
    /// Mirrors the wire spec from the module header: each value becomes a
    /// run of decimal-digit nibbles, optionally prefixed by `NEGATIVE`,
    /// joined by `FIELD_SEPARATOR`, and terminated by `END`. The output
    /// is right-padded to a byte boundary by writing the END nibble as
    /// the high nibble of the final byte and a benign filler nibble (0)
    /// in the low position when needed — matching the layout the
    /// production decoder accepts (see `single_field_end` above).
    fn encode_fit_row(values: &[i32]) -> Vec<u8> {
        let mut nibbles: Vec<u8> = Vec::new();

        for (i, &v) in values.iter().enumerate() {
            if i > 0 {
                nibbles.push(FIELD_SEP);
            }
            if v < 0 {
                nibbles.push(NEGATIVE);
            }
            // Emit the magnitude as decimal digit nibbles.
            // Use the absolute value via i64 to avoid overflow on i32::MIN.
            let mag = i64::from(v).unsigned_abs();
            let s = mag.to_string();
            for ch in s.bytes() {
                nibbles.push(ch - b'0');
            }
        }
        nibbles.push(END);

        // Pack pairwise into bytes; pad the trailing odd nibble with 0.
        let mut out = Vec::with_capacity(nibbles.len() / 2 + 1);
        let mut i = 0;
        while i < nibbles.len() {
            let high = nibbles[i];
            let low = if i + 1 < nibbles.len() {
                nibbles[i + 1]
            } else {
                0
            };
            out.push((high << 4) | (low & 0x0F));
            i += 2;
        }
        out
    }

    /// Strategy for a single FIT row of `1..=8` `i32` field values.
    fn arbitrary_fit_row() -> impl Strategy<Value = Vec<i32>> {
        proptest::collection::vec(any::<i32>(), 1..=8)
    }

    proptest! {
        /// Round-trip: encode a row of `i32` values into the FIT wire
        /// format, then decode via `FitReader::read_changes`. The
        /// recovered field count and per-field values match the input
        /// byte-for-byte.
        ///
        /// Covers byte boundaries through:
        ///   * variable-width digit runs (1..=10 digits per value)
        ///   * NEGATIVE prefix + digit-run interleaving
        ///   * FIELD_SEPARATOR between adjacent values
        ///   * trailing END nibble at byte boundary or mid-byte
        #[test]
        fn fit_encode_decode_roundtrips(row in arbitrary_fit_row()) {
            let bytes = encode_fit_row(&row);
            let mut alloc = vec![0i32; row.len() + 4];
            let mut reader = FitReader::new(&bytes);
            let n = reader.read_changes(&mut alloc);
            prop_assert_eq!(n, row.len());
            prop_assert_eq!(&alloc[..row.len()], row.as_slice());
        }

        /// A run of up to ten digits, leading zeros included, decodes to its
        /// value in wrapping 32-bit arithmetic, because the reference client
        /// accumulates into a 32-bit signed integer. Clamping would return a
        /// number the reference never produces from these bytes, and the value
        /// seeds the delta baseline for the contract, so the disagreement
        /// compounds across every later row for that field.
        #[test]
        fn digit_runs_wrap_like_the_reference_accumulator(
            digits in proptest::collection::vec(0u8..=9u8, 1..=MAX_DIGITS),
            negative in any::<bool>(),
        ) {
            let mut nibbles = if negative { vec![NEGATIVE] } else { vec![] };
            nibbles.extend(&digits);
            nibbles.push(END);
            let bytes: Vec<u8> = nibbles
                .chunks(2)
                .map(|pair| pack(pair[0], *pair.get(1).unwrap_or(&0)))
                .collect();
            let exact = digits.iter().fold(0i64, |n, &d| n * 10 + i64::from(d));

            let mut alloc = [0i32; 1];
            let mut reader = FitReader::new(&bytes);
            prop_assert_eq!(reader.read_changes(&mut alloc), 1);
            prop_assert!(reader.row_complete);
            prop_assert_eq!(alloc[0], if negative { -exact } else { exact } as i32);
        }
    }
}
