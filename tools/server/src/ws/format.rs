//! JSON payload shaping for outgoing WebSocket frames.
//!
//! Every message is written from typed values, so its keys come out in the
//! order the terminal writes them: an object built as a `sonic_rs` value is a
//! hash map with a random seed, whose key order can change from one message
//! to the next.

use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use sonic_rs::format::{CompactFormatter, Formatter};
use thetadatadx::fpss::protocol::Contract;
use thetadatadx::fpss::{StreamControl, StreamData, StreamEvent};
use thetadatadx::{SecType, StreamResponseType};

use crate::state::StrikeFormat;

/// Total events dropped because their JSON serialization failed.
///
/// Distinct from the count of events a full client queue refused: this counts
/// the upstream "the message could not be written" branch in
/// [`fpss_event_to_ws_json`]. Without this counter a serialization failure
/// returns `None` silently, so the operator cannot tell whether the WS feed
/// is healthy + idle or quietly leaking events to a serialization bug.
static JSON_SERIALIZE_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Serialize `msg`; a failure logs (rate-limited at every 1024 failures),
/// bumps the public counter and returns `None`.
fn try_serialize(msg: &impl Serialize) -> Option<String> {
    // Sized for an option quote, so the buffer does not grow while it is
    // written.
    let mut buf = Vec::with_capacity(512);
    match msg.serialize(&mut sonic_rs::Serializer::with_formatter(
        &mut buf,
        JavaDoubleFormatter,
    )) {
        // The serializer writes UTF-8 only.
        Ok(()) => String::from_utf8(buf).ok(),
        Err(e) => {
            let prev = JSON_SERIALIZE_FAILURES.fetch_add(1, Ordering::Relaxed);
            if prev.is_multiple_of(1024) {
                tracing::error!(
                    target: "thetadatadx_server::ws::format",
                    failure_count = prev + 1,
                    error = %e,
                    "fpss_event_to_ws_json: serialization failed; \
                     event dropped from the WS broadcast feed",
                );
            }
            None
        }
    }
}

/// The header status of every message but the `STATUS` heartbeat. The
/// terminal writes `CONNECTED` there whatever the connection's state: the
/// heartbeat alone reports it.
pub(super) const CONNECTED: &str = "CONNECTED";

/// The `type` and `status` a message's header opens with.
#[derive(Serialize)]
struct Header {
    #[serde(rename = "type")]
    kind: &'static str,
    status: &'static str,
}

impl Header {
    /// The header of every message but the `STATUS` heartbeat.
    fn connected(kind: &'static str) -> Self {
        Self {
            kind,
            status: CONNECTED,
        }
    }
}

/// A message that is its header alone.
#[derive(Serialize)]
struct HeaderOnly<H> {
    header: H,
}

/// The `STATUS` heartbeat, the one message whose header reports the
/// connection's state.
pub(super) fn heartbeat(status: &'static str) -> impl Serialize {
    HeaderOnly {
        header: Header {
            kind: "STATUS",
            status,
        },
    }
}

/// The answer to request `req_id`, all of it in the header. `response` is
/// written as its wire token, never the Rust variant name, as clients match
/// on `SUBSCRIBED`, `ERROR`, `MAX_STREAMS_REACHED` and `INVALID_PERMS`.
/// `error` is the server's own diagnostic for a refused request, which the
/// terminal does not send: it comes last, and only when there is one.
pub(super) fn build_req_response(
    response: StreamResponseType,
    req_id: i64,
    error: Option<String>,
) -> impl Serialize {
    #[derive(Serialize)]
    struct ReqResponseHeader {
        #[serde(rename = "type")]
        kind: &'static str,
        status: &'static str,
        response: &'static str,
        req_id: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    }
    HeaderOnly {
        header: ReqResponseHeader {
            kind: "REQ_RESPONSE",
            status: CONNECTED,
            response: response.as_wire_str(),
            req_id,
            error,
        },
    }
}

/// The terminal's `STATE` message: the stream starting or stopping.
fn state_json(state: &'static str) -> Option<String> {
    #[derive(Serialize)]
    struct StateHeader {
        #[serde(rename = "type")]
        kind: &'static str,
        status: &'static str,
        state: &'static str,
    }
    try_serialize(&HeaderOnly {
        header: StateHeader {
            kind: "STATE",
            status: CONNECTED,
            state,
        },
    })
}

/// The terminal's WebSocket message for `event`, or `None` for an event the
/// terminal sends nothing for. `strike_format` selects the encoding of an
/// option's `strike` (see [`StrikeFormat`]).
pub(super) fn fpss_event_to_ws_json(
    event: &StreamEvent,
    strike_format: StrikeFormat,
) -> Option<String> {
    match event {
        StreamEvent::Data(data) => match *data {
            StreamData::Quote {
                ref contract,
                ms_of_day,
                bid_size,
                bid_exchange,
                bid,
                bid_condition,
                ask_size,
                ask_exchange,
                ask,
                ask_condition,
                date,
                ..
            } => tick_json(&TickMessage {
                kind: "QUOTE",
                key: "quote",
                contract,
                strike_format,
                body: QuoteBody {
                    ms_of_day,
                    bid_size,
                    bid_exchange,
                    bid,
                    bid_condition,
                    ask_size,
                    ask_exchange,
                    ask,
                    ask_condition,
                    date,
                },
            }),
            StreamData::Trade {
                ref contract,
                ms_of_day,
                sequence,
                condition,
                size,
                exchange,
                price,
                date,
                ..
            } => tick_json(&TickMessage {
                kind: "TRADE",
                key: "trade",
                contract,
                strike_format,
                body: TradeBody {
                    ms_of_day,
                    sequence,
                    size,
                    condition,
                    price,
                    exchange,
                    date,
                },
            }),
            StreamData::Ohlcvc {
                ref contract,
                ms_of_day,
                open,
                high,
                low,
                close,
                volume,
                count,
                date,
                ..
            } => tick_json(&TickMessage {
                kind: "OHLC",
                key: "ohlc",
                contract,
                strike_format,
                body: OhlcBody {
                    ms_of_day,
                    open,
                    high,
                    low,
                    close,
                    volume,
                    count,
                    date,
                },
            }),
            StreamData::MarketValue {
                ref contract,
                ms_of_day,
                market_bid,
                market_ask,
                market_price,
                date,
                ..
            } => tick_json(&TickMessage {
                kind: "MARKET_VALUE",
                key: "market_value",
                contract,
                strike_format,
                body: MarketValueBody {
                    date,
                    ms_of_day,
                    market_bid: Some(market_bid),
                    market_ask: Some(market_ask),
                    market_price,
                },
            }),
            // The terminal writes an index's market value under the same type
            // as a contract's, without the bid and ask an index does not have:
            // a type of its own would be one a strict client does not know.
            StreamData::IndexMarketValue {
                ref contract,
                ms_of_day,
                market_price,
                date,
                ..
            } => tick_json(&TickMessage {
                kind: "MARKET_VALUE",
                key: "market_value",
                contract,
                strike_format,
                body: MarketValueBody {
                    date,
                    ms_of_day,
                    market_bid: None,
                    market_ask: None,
                    market_price,
                },
            }),
            // The terminal writes no open-interest message, so an open-interest
            // tick sends none: a strict client never meets a type it does not
            // know, and the data stays on the REST surface.
            _ => None,
        },

        StreamEvent::Control(ctrl) => match *ctrl {
            StreamControl::ReqResponse { req_id, result } => {
                try_serialize(&build_req_response(result, i64::from(req_id), None))
            }
            // The streaming `START` (code 30) and `STOP` (code 32) frames, which
            // the SDK decodes to `MarketOpen` and `MarketClose`, are the
            // terminal's `STATE` message. The terminal has no `MARKET_OPEN` or
            // `MARKET_CLOSE` status.
            StreamControl::MarketOpen => state_json("START"),
            StreamControl::MarketClose => state_json("STOP"),
            // The heartbeat's message, ahead of the next heartbeat. It carries
            // no `reason`, as no `STATUS` message of the terminal does.
            StreamControl::Disconnected { .. } => try_serialize(&heartbeat("DISCONNECTED")),
            // `ContractAssigned` (the terminal carries the contract inline
            // on every tick frame, never as a standalone `CONTRACT` frame),
            // `ServerError` (no `header.type=ERROR` in the terminal's
            // serializer — errors surface as a `REQ_RESPONSE` with
            // `response=ERROR`), and every other control variant have no
            // terminal WS frame, so they emit nothing.
            _ => None,
        },

        _ => None,
    }
}

/// Writes prices as the terminal does, with Java's `Double.toString`: plainly
/// from 1e-3 up to 1e7, a whole price with `.0`, and in Java's scientific
/// notation outside that range (`5.0E-4`, `1.2345678E7`).
#[derive(Clone)]
struct JavaDoubleFormatter;

impl Formatter for JavaDoubleFormatter {
    fn write_f64<W: ?Sized + Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        // Across this range sonic-rs writes the same shortest digits plainly.
        if value == 0.0 || (1e-3..1e7).contains(&value.abs()) {
            return CompactFormatter.write_f64(writer, value);
        }
        // `{:E}` writes Java's digits in Java's notation, but for a lone digit,
        // which Java gives a fraction (`1E7` is Java's `1.0E7`). Their digits
        // differ only where no price, at most ten digits, reaches: a tie
        // between two 16- or 17-digit forms, and a subnormal.
        let mut text = [0; 32];
        let mut rest = &mut text[..];
        write!(rest, "{value:E}")?;
        let len = 32 - rest.len();
        let text = &text[..len];
        if text.contains(&b'.') {
            return writer.write_all(text);
        }
        let (digit, exponent) = text.split_at(usize::from(value.is_sign_negative()) + 1);
        writer.write_all(digit)?;
        writer.write_all(b".0")?;
        writer.write_all(exponent)
    }
}

/// The terminal's message for a tick: the header, the
/// contract, then the tick under its own key.
struct TickMessage<'a, B> {
    kind: &'static str,
    key: &'static str,
    contract: &'a Contract,
    strike_format: StrikeFormat,
    body: B,
}

impl<B: Serialize> Serialize for TickMessage<'_, B> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("header", &Header::connected(self.kind))?;
        map.serialize_entry(
            "contract",
            &ContractJson::new(self.contract, self.strike_format),
        )?;
        map.serialize_entry(self.key, &self.body)?;
        map.end()
    }
}

/// Serialize a tick, or return `None` for one whose
/// contract is unknown: a tick ahead of its contract's assignment, or behind
/// the `STOP` or `START` that cleared it. The terminal sends nothing for it.
fn tick_json(message: &TickMessage<'_, impl Serialize>) -> Option<String> {
    if message.contract.sec_type == SecType::Unknown {
        return None;
    }
    try_serialize(message)
}

/// A contract as the terminal writes it: the security
/// type and root, then an option's expiration, strike and right.
///
/// The strike follows the [`StrikeFormat`]: the terminal's fixed-point integer
/// in 1/10 of a cent, which the streaming wire carries (a `$140.00` strike is
/// `140000`), or the dollar value (`140.0`), the server's convenience form.
#[derive(Serialize)]
struct ContractJson<'a> {
    security_type: &'static str,
    root: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    expiration: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    strike: Option<Strike>,
    #[serde(skip_serializing_if = "Option::is_none")]
    right: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Strike {
    Thousandths(i32),
    Dollars(f64),
}

impl<'a> ContractJson<'a> {
    fn new(c: &'a Contract, strike_format: StrikeFormat) -> Self {
        Self {
            security_type: c.sec_type.as_str(),
            root: &c.symbol,
            expiration: c.expiration,
            strike: match strike_format {
                StrikeFormat::Terminal => c.strike_thousandths.map(Strike::Thousandths),
                StrikeFormat::Dollars => c.strike_dollars().map(Strike::Dollars),
            },
            right: c.is_call.map(|is_call| if is_call { "C" } else { "P" }),
        }
    }
}

// A tick's columns, in the terminal's order. The
// event's `received_at_ns` is the SDK's own and stays off the wire.

#[derive(Serialize)]
struct QuoteBody {
    ms_of_day: i32,
    bid_size: i32,
    bid_exchange: i32,
    bid: f64,
    bid_condition: i32,
    ask_size: i32,
    ask_exchange: i32,
    ask: f64,
    ask_condition: i32,
    date: i32,
}

#[derive(Serialize)]
struct TradeBody {
    ms_of_day: i32,
    sequence: i32,
    size: i32,
    condition: i32,
    price: f64,
    exchange: i32,
    date: i32,
}

#[derive(Serialize)]
struct OhlcBody {
    ms_of_day: i32,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: i64,
    count: i64,
    date: i32,
}

/// An index has no bid or ask: its market value is the price alone.
#[derive(Serialize)]
struct MarketValueBody {
    date: i32,
    ms_of_day: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    market_bid: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    market_ask: Option<f64>,
    market_price: f64,
}

// ---------------------------------------------------------------------------
//  Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use thetadatadx::RemoveReason;
    use thetadatadx::fpss::DisconnectCause;

    use super::*;

    fn quote(contract: Contract) -> StreamEvent {
        StreamEvent::Data(StreamData::Quote {
            contract: Arc::new(contract),
            ms_of_day: 34_200_000,
            bid_size: 10,
            bid_exchange: 1,
            bid: 4.25,
            bid_condition: 2,
            ask_size: 20,
            ask_exchange: 3,
            ask: 5.0,
            ask_condition: 4,
            date: 20_260_415,
            received_at_ns: 5,
        })
    }

    /// Every message as the terminal's `EventSerializer` writes it: its keys,
    /// their order, `CONNECTED` in every header but a `STATUS`, and prices in
    /// Java's notation. An event the terminal has no message for sends none.
    #[test]
    fn messages_are_written_as_the_terminal_writes_them() {
        let option = |is_call| Contract::option_raw("SPY", 20_260_417, is_call, 550_000);
        let cases = [
            (
                quote(option(true)),
                Some(
                    r#"{"header":{"type":"QUOTE","status":"CONNECTED"},"contract":{"security_type":"OPTION","root":"SPY","expiration":20260417,"strike":550000,"right":"C"},"quote":{"ms_of_day":34200000,"bid_size":10,"bid_exchange":1,"bid":4.25,"bid_condition":2,"ask_size":20,"ask_exchange":3,"ask":5.0,"ask_condition":4,"date":20260415}}"#,
                ),
            ),
            (
                StreamEvent::Data(StreamData::Trade {
                    contract: Arc::new(Contract::stock("AAPL")),
                    ms_of_day: 1,
                    sequence: 2,
                    condition: 7,
                    size: 8,
                    exchange: 9,
                    price: 10.5,
                    date: 20_260_617,
                    received_at_ns: 15,
                }),
                Some(
                    r#"{"header":{"type":"TRADE","status":"CONNECTED"},"contract":{"security_type":"STOCK","root":"AAPL"},"trade":{"ms_of_day":1,"sequence":2,"size":8,"condition":7,"price":10.5,"exchange":9,"date":20260617}}"#,
                ),
            ),
            (
                // Prices at and around the ends of the range Java writes plainly.
                StreamEvent::Data(StreamData::Ohlcvc {
                    contract: Arc::new(Contract::stock("AAPL")),
                    ms_of_day: 3,
                    open: 9_999_999.99,
                    high: 12_345_678.5,
                    low: 0.001,
                    close: 1e7,
                    volume: 1000,
                    count: 12,
                    price_type: 8,
                    date: 20_260_617,
                    received_at_ns: 4,
                }),
                Some(
                    r#"{"header":{"type":"OHLC","status":"CONNECTED"},"contract":{"security_type":"STOCK","root":"AAPL"},"ohlc":{"ms_of_day":3,"open":9999999.99,"high":1.23456785E7,"low":0.001,"close":1.0E7,"volume":1000,"count":12,"date":20260617}}"#,
                ),
            ),
            (
                StreamEvent::Data(StreamData::MarketValue {
                    contract: Arc::new(option(false)),
                    ms_of_day: 1,
                    market_bid: 0.0,
                    market_ask: 0.0005,
                    market_price: 0.00025,
                    date: 20_260_617,
                    received_at_ns: 4,
                }),
                Some(
                    r#"{"header":{"type":"MARKET_VALUE","status":"CONNECTED"},"contract":{"security_type":"OPTION","root":"SPY","expiration":20260417,"strike":550000,"right":"P"},"market_value":{"date":20260617,"ms_of_day":1,"market_bid":0.0,"market_ask":5.0E-4,"market_price":2.5E-4}}"#,
                ),
            ),
            (
                StreamEvent::Data(StreamData::IndexMarketValue {
                    contract: Arc::new(Contract::index("SPX")),
                    ms_of_day: 1,
                    market_price: 3.0,
                    date: 20_260_617,
                    received_at_ns: 4,
                }),
                Some(
                    r#"{"header":{"type":"MARKET_VALUE","status":"CONNECTED"},"contract":{"security_type":"INDEX","root":"SPX"},"market_value":{"date":20260617,"ms_of_day":1,"market_price":3.0}}"#,
                ),
            ),
            (
                StreamEvent::Control(StreamControl::ReqResponse {
                    req_id: 7,
                    result: StreamResponseType::MaxStreamsReached,
                }),
                Some(
                    r#"{"header":{"type":"REQ_RESPONSE","status":"CONNECTED","response":"MAX_STREAMS_REACHED","req_id":7}}"#,
                ),
            ),
            (
                StreamEvent::Control(StreamControl::MarketOpen),
                Some(r#"{"header":{"type":"STATE","status":"CONNECTED","state":"START"}}"#),
            ),
            (
                StreamEvent::Control(StreamControl::MarketClose),
                Some(r#"{"header":{"type":"STATE","status":"CONNECTED","state":"STOP"}}"#),
            ),
            (
                StreamEvent::Control(StreamControl::Disconnected {
                    reason: RemoveReason::ServerRestarting,
                    cause: DisconnectCause::ServerSent,
                }),
                Some(r#"{"header":{"type":"STATUS","status":"DISCONNECTED"}}"#),
            ),
            (
                StreamEvent::Control(StreamControl::ServerError {
                    message: "boom".to_string(),
                }),
                None,
            ),
            (
                StreamEvent::Control(StreamControl::ContractAssigned {
                    id: 7,
                    contract: Arc::new(Contract::stock("AAPL")),
                }),
                None,
            ),
            (
                StreamEvent::Data(StreamData::OpenInterest {
                    contract: Arc::new(option(true)),
                    ms_of_day: 1,
                    open_interest: 123,
                    date: 20_260_417,
                    received_at_ns: 0,
                }),
                None,
            ),
            // A tick whose contract was never assigned, or was cleared by a STOP.
            (quote(Contract::pending(42)), None),
        ];
        for (event, message) in cases {
            assert_eq!(
                fpss_event_to_ws_json(&event, StrikeFormat::Terminal).as_deref(),
                message,
                "{event:?}"
            );
        }
    }

    /// The answers the server writes itself: a refusal says why, after the
    /// terminal's own keys.
    #[test]
    fn a_refused_request_is_answered_with_its_cause() {
        for (response, error, message) in [
            (
                StreamResponseType::Subscribed,
                None,
                r#"{"header":{"type":"REQ_RESPONSE","status":"CONNECTED","response":"SUBSCRIBED","req_id":3}}"#,
            ),
            (
                StreamResponseType::Error,
                Some("symbol too long".to_string()),
                r#"{"header":{"type":"REQ_RESPONSE","status":"CONNECTED","response":"ERROR","req_id":3,"error":"symbol too long"}}"#,
            ),
        ] {
            assert_eq!(
                try_serialize(&build_req_response(response, 3, error)).as_deref(),
                Some(message)
            );
        }
    }

    /// Under `StrikeFormat::Dollars` an option's `550000` wire strike is
    /// written as the dollar value `550.0`, the server's convenience form, in
    /// the strike's place in the contract.
    #[test]
    fn option_contract_envelope_emits_dollars_strike_when_selected() {
        let contract = Contract::option_raw("SPY", 20_260_417, true, 550_000);
        let json = fpss_event_to_ws_json(&quote(contract), StrikeFormat::Dollars)
            .expect("Quote serialization must succeed");
        assert!(
            json.contains(
                r#","contract":{"security_type":"OPTION","root":"SPY","expiration":20260417,"strike":550.0,"right":"C"},"#
            ),
            "{json}"
        );
    }
}
