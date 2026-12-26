//! The OHLC bar of each traded contract, kept current as the terminal does.

use std::sync::Arc;

use super::delta::TickFields;
use super::events::{FpssEventInternal, StreamData};
use super::protocol::Contract;
use crate::tdbe::types::price::{Price, PriceError, PriceType};

const CENTS: PriceType = match PriceType::new(8) {
    Ok(cents) => cents,
    Err(_) => unreachable!(),
};

/// The vendor sends one bar per contract and session, ahead of the contract's
/// first trade and with that trade counted. The terminal adds every later
/// trade to it, whatever the trade's condition, and sends the bar ahead of the
/// trade.
///
/// A trade's price is cut to the unit of the vendor's bar, as in the terminal,
/// but never to less than cents. The vendor sends some bars in tenths or
/// whole dollars, 1.3 for a trade at 1.39, and the terminal then cuts every
/// later trade in the same way.
pub(super) struct Bar {
    ms_of_day: i32,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: i64,
    count: i64,
    /// The unit a trade's price is cut to.
    price_type: PriceType,
    date: i32,
    /// The next trade is the one the vendor's bar already counts.
    counts_next: bool,
}

impl Bar {
    /// The vendor's bar, from its row: `[ms_of_day, open, high, low, close,
    /// volume, count, price_type, date]`.
    pub(super) fn from_row(row: &TickFields) -> Result<Self, PriceError> {
        let price_type = PriceType::new(row[7])?;
        let price = |value| Price { value, price_type }.to_f64();
        // Volume and count are unsigned on the wire: a full session of a
        // liquid symbol is above `i32::MAX`.
        let unsigned = |value: i32| i64::from(value.cast_unsigned());
        Ok(Self {
            ms_of_day: row[0],
            open: price(row[1]),
            high: price(row[2]),
            low: price(row[3]),
            close: price(row[4]),
            volume: unsigned(row[5]),
            count: unsigned(row[6]),
            price_type: price_type.min(CENTS),
            date: row[8],
            counts_next: true,
        })
    }

    /// Add a trade. Returns whether the bar goes out again: the first trade is
    /// counted in the vendor's, so it brings only the decimals that one lost.
    pub(super) fn add(&mut self, ms_of_day: i32, price: Price, size: i32) -> bool {
        self.close = price.cut_to(self.price_type).to_f64();
        self.high = self.high.max(self.close);
        self.low = self.low.min(self.close);
        if std::mem::take(&mut self.counts_next) {
            return false;
        }
        self.ms_of_day = ms_of_day;
        self.volume += i64::from(size);
        self.count += 1;
        true
    }

    pub(super) fn event(&self, contract: Arc<Contract>, received_at_ns: u64) -> FpssEventInternal {
        FpssEventInternal::Data(StreamData::Ohlcvc {
            contract,
            ms_of_day: self.ms_of_day,
            open: self.open,
            high: self.high,
            low: self.low,
            close: self.close,
            volume: self.volume,
            count: self.count,
            date: self.date,
            received_at_ns,
        })
    }
}
