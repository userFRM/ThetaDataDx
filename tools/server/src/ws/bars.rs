//! The OHLC bar of each traded contract, kept current as the terminal does.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use thetadatadx::fpss::protocol::Contract;
use thetadatadx::fpss::{StreamControl, StreamData, StreamEvent};
use thetadatadx::{Price, SecType};

/// The vendor sends one bar per contract, ahead of its first trade and with
/// that trade counted. The terminal adds every later trade to it, whatever the
/// trade's condition, and sends the bar ahead of the trade.
///
/// Keyed by the address of the contract: the stream allocates one per contract
/// and id, however often it is assigned, and the bar kept here holds it, so no
/// other can take its place.
#[derive(Default)]
pub(super) struct Bars(HashMap<usize, Bar>);

struct Bar {
    event: StreamEvent,
    /// The next trade is the one the vendor's bar already counts.
    counts_next: bool,
}

impl Bars {
    /// Take the next event of the stream and return the events to send for it,
    /// in order: a trade that changes its contract's bar goes behind the bar,
    /// and a second bar of the vendor's is not sent.
    pub(super) fn update<'a>(&'a mut self, event: &'a StreamEvent) -> [Option<&'a StreamEvent>; 2] {
        match event {
            StreamEvent::Data(StreamData::Ohlcvc { contract, .. })
                if contract.sec_type != SecType::Unknown =>
            {
                match self.0.entry(key(contract)) {
                    Entry::Vacant(slot) => {
                        slot.insert(Bar {
                            event: event.clone(),
                            counts_next: true,
                        });
                    }
                    // The terminal keeps its own, which holds every trade since.
                    Entry::Occupied(_) => {
                        tracing::warn!(%contract, "a contract that has an OHLC bar got another; ignored");
                        return [None, None];
                    }
                }
            }
            StreamEvent::Data(StreamData::Trade {
                contract,
                ms_of_day,
                size,
                price,
                ..
            }) => {
                if let Some(bar) = self.0.get_mut(&key(contract))
                    && !std::mem::take(&mut bar.counts_next)
                {
                    if let StreamEvent::Data(StreamData::Ohlcvc {
                        ms_of_day: time,
                        high,
                        low,
                        close,
                        volume,
                        count,
                        price_type,
                        ..
                    }) = &mut bar.event
                    {
                        *time = *ms_of_day;
                        *close = in_price_type(*price, *price_type);
                        *high = high.max(*close);
                        *low = low.min(*close);
                        *volume += i64::from(*size);
                        *count += 1;
                    }
                    return [Some(&bar.event), Some(event)];
                }
            }
            // The contracts, and their bars, start over with the session.
            StreamEvent::Control(
                StreamControl::MarketOpen
                | StreamControl::MarketClose
                | StreamControl::Restart
                | StreamControl::ReconnectedServer
                | StreamControl::Disconnected { .. },
            ) => self.0.clear(),
            _ => {}
        }
        [None, Some(event)]
    }
}

fn key(contract: &Arc<Contract>) -> usize {
    Arc::as_ptr(contract).addr()
}

/// `price` in a bar's price type, cut off towards zero like the terminal's
/// integer division: 206.425 in cents is 206.42.
fn in_price_type(price: f64, price_type: i32) -> f64 {
    let units = price / Price::new(1, price_type).to_f64();
    // A price of the wire is a 32-bit integer in some price type, so a whole
    // number of units comes out off by a few parts in 10^16 and any other is
    // at least 4 parts in 10^10 away from one.
    Price::new((units * (1.0 + 1e-12)) as i32, price_type).to_f64()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(contract: &Arc<Contract>) -> StreamEvent {
        StreamEvent::Data(StreamData::Ohlcvc {
            contract: Arc::clone(contract),
            ms_of_day: 1_000,
            open: 206.0,
            high: 206.5,
            low: 205.0,
            close: 206.0,
            volume: 1_000,
            count: 10,
            price_type: 8,
            date: 20_260_701,
            received_at_ns: 0,
        })
    }

    fn trade(contract: &Arc<Contract>, ms_of_day: i32, price: f64, size: i32) -> StreamEvent {
        StreamEvent::Data(StreamData::Trade {
            contract: Arc::clone(contract),
            ms_of_day,
            sequence: 0,
            condition: 0,
            size,
            exchange: 0,
            price,
            date: 20_260_701,
            received_at_ns: 0,
        })
    }

    /// `(ms_of_day, open, high, low, close, volume, count)` of the bar sent
    /// ahead of `event`, or `None` for `event` alone.
    fn ahead(bars: &mut Bars, event: &StreamEvent) -> Option<(i32, f64, f64, f64, f64, i64, i64)> {
        let [bar, sent] = bars.update(event);
        assert!(sent.is_some_and(|sent| std::ptr::eq(sent, event)));
        match bar? {
            StreamEvent::Data(StreamData::Ohlcvc {
                ms_of_day,
                open,
                high,
                low,
                close,
                volume,
                count,
                ..
            }) => Some((*ms_of_day, *open, *high, *low, *close, *volume, *count)),
            other => panic!("expected a bar, got {other:?}"),
        }
    }

    #[test]
    fn a_bar_follows_the_trades_of_its_contract() {
        let mut bars = Bars::default();
        let (nvda, mu) = (
            Arc::new(Contract::stock("NVDA")),
            Arc::new(Contract::stock("MU")),
        );
        assert_eq!(ahead(&mut bars, &bar(&nvda)), None);
        // The vendor's bar counts the first trade already.
        assert_eq!(ahead(&mut bars, &trade(&nvda, 1_000, 206.0, 5)), None);
        // No bar has come for this contract.
        assert_eq!(ahead(&mut bars, &trade(&mu, 1_500, 1053.7, 5)), None);
        assert_eq!(
            ahead(&mut bars, &trade(&nvda, 2_000, 206.525, 7)),
            Some((2_000, 206.0, 206.52, 205.0, 206.52, 1_007, 11))
        );
        // Another bar for the contract is neither sent nor kept.
        assert!(matches!(bars.update(&bar(&nvda)), [None, None]));
        assert_eq!(
            ahead(&mut bars, &trade(&nvda, 3_000, 204.1, 3)),
            Some((3_000, 206.0, 206.52, 204.1, 204.1, 1_010, 12))
        );

        let stop = StreamEvent::Control(StreamControl::MarketClose);
        assert_eq!(ahead(&mut bars, &stop), None);
        assert_eq!(ahead(&mut bars, &trade(&nvda, 4_000, 206.0, 1)), None);
    }

    #[test]
    fn a_price_is_cut_to_the_bar_s_price_type() {
        for (price, price_type, cut) in [
            (206.425, 8, 206.42),
            // In binary, 1.15 and 0.29 are just under the cents they stand for.
            (1.15, 8, 1.15),
            (0.29, 8, 0.29),
            (1053.7, 6, 1053.7),
            (1056.3356, 8, 1056.33),
            (-1.239, 8, -1.23),
            (0.0099, 8, 0.0),
        ] {
            assert_eq!(in_price_type(price, price_type), cut, "{price}");
        }
    }
}
