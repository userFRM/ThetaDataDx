//! FPSS frame decoder: wire frame -> typed [`StreamEvent`]s.
//!
//! [`decode_frame`] is the dispatch core of the I/O loop. It runs FIT
//! decompression through [`super::delta::DeltaState`] and emits the typed
//! event a frame decodes to. The vendor sends one OHLCVC frame (code 24) per
//! contract and session; the decoder adds every later trade to that bar and
//! emits it ahead of the trade, as the terminal does.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use crate::tdbe::types::enums::StreamMsgType;
use crate::tdbe::types::price::Price;
use metrics::Counter;
use rand::RngExt;
use rustc_hash::FxHashMap;

use super::bar::Bar;
use super::delta::{
    Baseline, DeltaState, OHLCVC_FIELDS, OI_FIELDS, QUOTE_FIELDS, TRADE_FIELDS, TickFields,
    in_stop_suppression_window,
};
use super::events::{DisconnectCause, FpssEventInternal, StreamControl, StreamData};
use super::framing;
use super::protocol::{
    Contract, parse_contract_message, parse_disconnect_reason, parse_req_response,
};
use super::reconnect_delay;

// ─── Hoisted per-tick counter handles ───────────────────────────────
//
// `metrics::counter!(name, "kind" => value)` resolves the (name, labels)
// tuple to a `Counter` handle on every call — that lookup is a hashmap
// probe inside the global recorder and runs ~30 ns per tick in the
// observed bench. Hoisting the resolution to a `LazyLock<Counter>`
// turns the per-tick increment into a single atomic add (~5 ns) since
// `Counter::increment` is `&self`.
//
// One handle per (metric, kind) pair the decoder emits. Decode-failure
// counters are kept separately so the dashboards can split healthy
// events from FIT parse rejections.

static FPSS_QUOTE_EVENTS: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.events", "kind" => "quote"));
static FPSS_TRADE_EVENTS: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.events", "kind" => "trade"));
static FPSS_OI_EVENTS: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.events", "kind" => "open_interest"));
static FPSS_OHLCVC_EVENTS: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.events", "kind" => "ohlcvc"));
static FPSS_MARKET_VALUE_EVENTS: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.events", "kind" => "market_value"));

static FPSS_QUOTE_DECODE_FAILURES: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.decode_failures", "kind" => "quote"));
static FPSS_TRADE_DECODE_FAILURES: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.decode_failures", "kind" => "trade"));
static FPSS_OI_DECODE_FAILURES: LazyLock<Counter> = LazyLock::new(
    || metrics::counter!("thetadatadx.fpss.decode_failures", "kind" => "open_interest"),
);
static FPSS_OHLCVC_DECODE_FAILURES: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.decode_failures", "kind" => "ohlcvc"));
static FPSS_MARKET_VALUE_DECODE_FAILURES: LazyLock<Counter> = LazyLock::new(
    || metrics::counter!("thetadatadx.fpss.decode_failures", "kind" => "market_value"),
);

static FPSS_INVALID_PRICE_TYPE_QUOTE: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.invalid_price_type", "kind" => "quote"));
static FPSS_INVALID_PRICE_TYPE_TRADE: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.invalid_price_type", "kind" => "trade"));
static FPSS_INVALID_PRICE_TYPE_OHLCVC: LazyLock<Counter> =
    LazyLock::new(|| metrics::counter!("thetadatadx.fpss.invalid_price_type", "kind" => "ohlcvc"));
static FPSS_INVALID_PRICE_TYPE_MARKET_VALUE: LazyLock<Counter> = LazyLock::new(
    || metrics::counter!("thetadatadx.fpss.invalid_price_type", "kind" => "market_value"),
);

/// Reassemble an FPSS wire `Price` cell. Returns `None` when
/// `price_type` is outside `0..=crate::tdbe::types::price::MAX_PRICE_TYPE`.
#[inline]
fn strict_fpss_price(value: i32, price_type: i32) -> Option<f64> {
    Price::with_value_and_type(value, price_type)
        .ok()
        .map(|p| p.to_f64())
}

/// Dollars per wire price unit for each price type: index `0` is zero, and
/// `n` in `1..=19` is `10^(n - 10)`. Written out as literals so the offset
/// below converts with exactly these doubles.
const GATEWAY_PRICE_UNITS: [f64; 20] = [
    0.0, 1.0E-9, 1.0E-8, 1.0E-7, 1.0E-6, 1.0E-5, 1.0E-4, 0.001, 0.01, 0.1, 1.0, 10.0, 100.0,
    1000.0, 10000.0, 100000.0, 1000000.0, 1.0E7, 1.0E8, 1.0E9,
];

/// The indicative index market value, in wire price units.
///
/// The vendor sells index market value as an indicative figure and states
/// that it carries a random offset in a closed range; the exact index level
/// is the separate price subscription. Its gateway serves the level moved by
/// 1 to 5 cents up or down, never exact. The stream frame carries the exact
/// level, so this applies that offset here: a uniformly random 1 to 5 cents
/// either way, never zero, in the tick's own price units and never below
/// one unit. `None` for a price type outside the table.
fn gateway_index_market_value(price: i32, price_type: i32) -> Option<i32> {
    let unit = *GATEWAY_PRICE_UNITS.get(usize::try_from(price_type).ok()?)?;
    let mut cents: i32 = rand::rng().random_range(-5..5);
    if cents >= 0 {
        cents += 1;
    }
    // `as` truncates toward zero and saturates; a saturated offset is stepped
    // back by one so it stays off the integer bounds.
    let mut offset = (f64::from(cents) * 0.01 / unit) as i32;
    if offset == i32::MAX {
        offset -= 1;
    } else if offset == i32::MIN {
        offset += 1;
    }
    Some(price.wrapping_add(offset).max(1))
}

/// Calculated market bid/ask, in raw wire-integer price units (the same
/// scale as the source quote's `bid` / `ask` cells — convert to dollars
/// only at the typed boundary via [`strict_fpss_price`]).
///
/// # Algorithm
///
/// Market value is a calculated theoretical price derived from the quote
/// bid/ask, not a raw field, computed to agree with the terminal's
/// per-contract market value for the same quote.
///
/// ```text
/// widen = ask_size > bid_size, unless the bid is above the ask by 1 or 2
///
/// market_ask:
///     if (widen)                   ask + 1
///     else if (ask <= 2)           ask
///     else                         ask - 1
///
/// market_bid:
///     if (bid == ask)              market_ask
///     else if (widen)              (bid <= 1) ? bid : bid - 1
///     else if (bid == 0)           0
///     else if (bid < ask)          min(max(market_ask - 1, 0), bid + 1)
///     else                         bid + 1
/// ```
///
/// `bid` / `ask` here are the raw integer quote cells (`buf[3]` / `buf[7]`),
/// `bid_size` / `ask_size` are `buf[1]` / `buf[5]`. The `+1` / `-1` nudges
/// are in wire-integer price units; the result is reassembled to dollars
/// at the typed boundary like every other price field, so it matches the
/// terminal's market value to the cent.
//
// The ±1 nudges saturate at the `i32` bounds. On a well-formed quote the
// operands are real wire prices nowhere near `i32::MAX` / `i32::MIN`, so
// saturation never engages. It exists only to keep the decoder total over
// the full `i32` domain: a malformed or adversarial frame can decode to a
// degenerate `i32::MAX` / `i32::MIN` bid/ask, and the decoder must not panic
// on arbitrary wire bytes. Clamping a degenerate price by one unit is the
// correct floor/ceiling for a price nudge — the alternative (plain `+ 1`)
// panics in debug and wraps a degenerate max price to a degenerate min price
// in release, which is strictly worse.
#[inline]
fn calculate_market_value(bid: i32, ask: i32, bid_size: i32, ask_size: i32) -> (i32, i32) {
    let widen = ask_size > bid_size && !matches!(bid.wrapping_sub(ask), 1 | 2);

    let market_ask = if widen {
        ask.saturating_add(1)
    } else if ask <= 2 {
        ask
    } else {
        ask.saturating_sub(1)
    };

    let market_bid = if bid == ask {
        market_ask
    } else if widen {
        if bid <= 1 { bid } else { bid.saturating_sub(1) }
    } else if bid == 0 {
        0
    } else if bid < ask {
        market_ask
            .saturating_sub(1)
            .max(0)
            .min(bid.saturating_add(1))
    } else {
        bid.saturating_add(1)
    };

    (market_bid, market_ask)
}

/// Integer midpoint of the market bid/ask, computed as the terminal does
/// for a quote price: `bid/2 + ask/2 + (bid%2 + ask%2)/2` (overflow-safe
/// floor of the mean). In wire-integer units; converted to dollars at the
/// boundary.
#[inline]
fn market_value_midpoint(market_bid: i32, market_ask: i32) -> i32 {
    market_bid / 2 + market_ask / 2 + (market_bid % 2 + market_ask % 2) / 2
}

/// Increment the per-kind invalid-price-type counter and emit a
/// rate-limited warning (one in every 1024 occurrences).
fn warn_invalid_price_type(kind: &'static str, contract_id: i32, price_type: i32) {
    static INVALID_COUNT: AtomicU64 = AtomicU64::new(0);
    let prev = INVALID_COUNT.fetch_add(1, Ordering::Relaxed);
    if prev.is_multiple_of(1024) {
        tracing::warn!(
            target: "thetadatadx::fpss::decode",
            kind,
            contract_id,
            price_type,
            invalid_count = prev + 1,
            "dropping FPSS frame: wire price_type outside 0..=MAX_PRICE_TYPE"
        );
    }
}

/// Decode a frame into zero or one `StreamEvent`, and hand `bar_ahead` the
/// contract's current OHLC bar when the frame is a trade that changed it.
///
/// Returns `Some(event)` for a frame that decodes to a typed event, `None`
/// for a frame that emits nothing (a DATE marker, a tick for a contract that is
/// not known, a skipped binary Error frame or a contract's second OHLC bar). The bar goes ahead of the trade, so
/// `bar_ahead` is called before the trade is returned. Emitting straight into
/// the ring keeps the hot path free of any per-frame `Vec<StreamEvent>`
/// allocation.
///
/// This is the frame dispatch logic of the reader thread. Tick data frames
/// (Quote, Trade, `OpenInterest`, Ohlcvc) are FIT-decoded and delta-decompressed
/// before being emitted as typed events.
///
/// `received_at_ns` is the reader's wall-clock read for this frame, stamped
/// on every data event it emits.
// Reason: FPSS wire protocol uses fixed integer widths; frame decode is inherently large.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]
#[doc(hidden)]
pub fn decode_frame(
    code: StreamMsgType,
    payload: &[u8],
    received_at_ns: u64,
    authenticated: &AtomicBool,
    local_contracts: &mut FxHashMap<i32, Arc<Contract>>,
    shutdown: &AtomicBool,
    delta_state: &mut DeltaState,
    bar_ahead: impl FnOnce(FpssEventInternal),
) -> Option<FpssEventInternal> {
    // One lookup per tick. A tick whose contract is not known is dropped before
    // it can change a stored row, as in the terminal: the vendor sends such
    // ticks late, after a session's contracts were cleared, and the id may next
    // name another contract. Outside the window after a STOP that warns, once
    // every 1024 across the process's streaming clients.
    let last_stop = delta_state.last_stop;
    let known = |contract_id: i32, kind: &str| {
        let contract = local_contracts.get(&contract_id).map(Arc::clone);
        if contract.is_none() && !in_stop_suppression_window(last_stop) {
            static MISS_COUNT: AtomicU64 = AtomicU64::new(0);
            let prev = MISS_COUNT.fetch_add(1, Ordering::Relaxed);
            if prev.is_multiple_of(1024) {
                tracing::warn!(
                    contract_id,
                    kind,
                    miss_count = prev + 1,
                    "no contract for ID, tick dropped (1 of every 1024 across all streaming clients in this process)"
                );
            }
        }
        contract
    };

    // Stack-allocated tick buffer reused across every FIT-decoded arm. The
    // decoder writes the absolute field values directly here; the match arm
    // reads `buf[i]` to construct the public `StreamData` variant. Sized at
    // the widest tick shape (`MAX_DATA_FIELDS`) so every arm shares one
    // buffer with zero heap traffic on the decode hot path.
    let mut buf: TickFields = [0; super::delta::MAX_DATA_FIELDS];

    match code {
        StreamMsgType::Metadata => {
            // Can arrive again after reconnection.
            // The payload is the server's opaque "Bundle" string -- see
            // StreamControl::LoginSuccess docs for why we don't parse it.
            let permissions = String::from_utf8_lossy(payload).to_string();
            // The Bundle string carries the account's subscription scope
            // (e.g. `STOCK.PRO, OPTION.PRO, INDEX.PRO`) — operationally
            // useful but account-identifying, so log it at `trace!` where
            // a production deployment will not capture it by default.
            tracing::trace!(permissions = %permissions, "received METADATA");
            authenticated.store(true, Ordering::Release);
            Some(FpssEventInternal::Control(StreamControl::LoginSuccess {
                permissions,
            }))
        }

        StreamMsgType::Contract => match parse_contract_message(payload) {
            Ok((id, contract)) => {
                tracing::debug!(id, contract = %contract, "contract assigned");
                // Wrap the parsed contract in Arc once on insert. Every
                // subsequent data event refcount-clones this Arc, so the
                // only `Contract::clone` (and therefore the only
                // `String::clone` of `contract.symbol`) happens here —
                // at most once per contract_id per session.
                let arc_contract: Arc<Contract> = Arc::new(contract);
                // Insert into thread-local cache (zero-lock hot-path lookups).
                // Downstream consumers that need an id->contract map build
                // it from the `ContractAssigned` event stream — the SDK no
                // longer holds wire-internal `contract_id` state.
                let held = local_contracts.insert(id, Arc::clone(&arc_contract));
                if held.is_some_and(|held| held != arc_contract) {
                    // The bar is the contract's, not the id's.
                    delta_state.bars.remove(&id);
                }
                Some(FpssEventInternal::Control(
                    StreamControl::ContractAssigned {
                        id,
                        contract: arc_contract,
                    },
                ))
            }
            Err(e) => {
                tracing::warn!(error = %e, "failed to parse CONTRACT message");
                Some(FpssEventInternal::Control(StreamControl::Error {
                    message: format!("failed to parse CONTRACT message: {e}"),
                }))
            }
        },

        StreamMsgType::Quote => {
            let msg_code = code as u8;
            match delta_state.decode_tick(msg_code, payload, &mut buf, |id, _| {
                Some((known(id, "quote")?, Baseline::Quote, QUOTE_FIELDS))
            }) {
                Some((contract_id, contract, _)) => {
                    let pt = buf[9];
                    let (Some(bid_f64), Some(ask_f64)) =
                        (strict_fpss_price(buf[3], pt), strict_fpss_price(buf[7], pt))
                    else {
                        FPSS_QUOTE_DECODE_FAILURES.increment(1);
                        FPSS_INVALID_PRICE_TYPE_QUOTE.increment(1);
                        warn_invalid_price_type("quote", contract_id, pt);
                        return Some(FpssEventInternal::Unparseable);
                    };
                    FPSS_QUOTE_EVENTS.increment(1);
                    Some(FpssEventInternal::Data(StreamData::Quote {
                        contract,
                        ms_of_day: buf[0],
                        bid_size: buf[1],
                        bid_exchange: buf[2],
                        bid: bid_f64,
                        bid_condition: buf[4],
                        ask_size: buf[5],
                        ask_exchange: buf[6],
                        ask: ask_f64,
                        ask_condition: buf[8],
                        date: buf[10],
                        received_at_ns,
                    }))
                }
                None if delta_state.last_skipped => None,
                None => {
                    // Truncated / corrupt FIT payload. Account for it on
                    // the public counter so operators see decode pressure
                    // without raw-byte fallout reaching the user callback.
                    FPSS_QUOTE_DECODE_FAILURES.increment(1);
                    Some(FpssEventInternal::Unparseable)
                }
            }
        }

        StreamMsgType::Trade => {
            let msg_code = code as u8;
            match delta_state.decode_tick(msg_code, payload, &mut buf, |id, _| {
                Some((known(id, "trade")?, Baseline::Trade, TRADE_FIELDS))
            }) {
                Some((contract_id, contract, _)) => {
                    // `decode_tick` rejects any row whose width is not exactly
                    // TRADE_FIELDS (the only stream-trade layout; the 16-field
                    // "extended" trade is an MDDS gRPC shape on a different
                    // protocol and never reaches this decoder), so a `Some`
                    // here is guaranteed to be the 8-field layout.
                    // 8-field: [ms_of_day, sequence, size, condition, price, exchange, price_type, date]
                    let pt = buf[6];
                    let Ok(price) = Price::with_value_and_type(buf[4], pt) else {
                        FPSS_TRADE_DECODE_FAILURES.increment(1);
                        FPSS_INVALID_PRICE_TYPE_TRADE.increment(1);
                        warn_invalid_price_type("trade", contract_id, pt);
                        return Some(FpssEventInternal::Unparseable);
                    };
                    FPSS_TRADE_EVENTS.increment(1);
                    if let Some(bar) = delta_state.bars.get_mut(&contract_id)
                        && bar.add(buf[0], price, buf[2])
                    {
                        FPSS_OHLCVC_EVENTS.increment(1);
                        bar_ahead(bar.event(Arc::clone(&contract), received_at_ns));
                    }

                    Some(FpssEventInternal::Data(StreamData::Trade {
                        contract,
                        ms_of_day: buf[0],
                        sequence: buf[1],
                        condition: buf[3],
                        size: buf[2],
                        exchange: buf[5],
                        price: price.to_f64(),
                        date: buf[7],
                        received_at_ns,
                    }))
                }
                None if delta_state.last_skipped => None,
                None => {
                    FPSS_TRADE_DECODE_FAILURES.increment(1);
                    Some(FpssEventInternal::Unparseable)
                }
            }
        }

        StreamMsgType::OpenInterest => {
            let msg_code = code as u8;
            match delta_state.decode_tick(msg_code, payload, &mut buf, |id, _| {
                Some((
                    known(id, "open_interest")?,
                    Baseline::OpenInterest,
                    OI_FIELDS,
                ))
            }) {
                Some((_, contract, _)) => {
                    FPSS_OI_EVENTS.increment(1);
                    Some(FpssEventInternal::Data(StreamData::OpenInterest {
                        contract,
                        ms_of_day: buf[0],
                        open_interest: buf[1],
                        date: buf[2],
                        received_at_ns,
                    }))
                }
                None if delta_state.last_skipped => None,
                None => {
                    FPSS_OI_DECODE_FAILURES.increment(1);
                    Some(FpssEventInternal::Unparseable)
                }
            }
        }

        StreamMsgType::Ohlcvc => {
            let msg_code = code as u8;
            match delta_state.decode_tick(msg_code, payload, &mut buf, |id, _| {
                Some((known(id, "ohlcvc")?, Baseline::Ohlcvc, OHLCVC_FIELDS))
            }) {
                Some((contract_id, contract, _)) => {
                    if delta_state.bars.contains_key(&contract_id) {
                        // The terminal keeps its own, which holds every trade since.
                        tracing::warn!(%contract, "a contract that has an OHLC bar got another; ignored");
                        return None;
                    }
                    let Ok(bar) = Bar::from_row(&buf) else {
                        FPSS_OHLCVC_DECODE_FAILURES.increment(1);
                        FPSS_INVALID_PRICE_TYPE_OHLCVC.increment(1);
                        warn_invalid_price_type("ohlcvc", contract_id, buf[7]);
                        return Some(FpssEventInternal::Unparseable);
                    };
                    FPSS_OHLCVC_EVENTS.increment(1);
                    let event = bar.event(contract, received_at_ns);
                    delta_state.bars.insert(contract_id, bar);
                    Some(event)
                }
                None if delta_state.last_skipped => None,
                None => {
                    FPSS_OHLCVC_DECODE_FAILURES.increment(1);
                    Some(FpssEventInternal::Unparseable)
                }
            }
        }

        StreamMsgType::MarketValue => {
            let msg_code = code as u8;
            // A MARKET_VALUE frame carries one of two layouts, and which one
            // depends on the contract it names, so the shape is resolved from
            // the decoded contract id rather than assumed:
            //
            // * For a stock or an option it is the 11-field quote layout, and
            //   it accumulates onto that contract's QUOTE baseline rather than
            //   one of its own. The server encodes both streams against a
            //   single per-contract row, as the terminal does, so a separate
            //   baseline would decode each against a row the server has moved
            //   past.
            // * For an index it is the 8-field trade layout on the TRADE
            //   baseline, again matching the terminal's routing. An index has
            //   no NBBO, so the vendor publishes a price alone.
            //
            // The terminal takes a stock's or an option's row only at the
            // quote's width or one field short of it. Anything else is another
            // layout, and adding it to the stored quote would spoil every
            // later one.
            match delta_state.decode_tick(msg_code, payload, &mut buf, |id, fields| {
                let contract = known(id, "market_value")?;
                if contract.sec_type == crate::tdbe::types::enums::SecType::Index {
                    return Some((contract, Baseline::Trade, TRADE_FIELDS));
                }
                if fields.abs_diff(QUOTE_FIELDS) > 1 {
                    tracing::debug!(%contract, fields, "market value row is not a quote; ignored");
                    return None;
                }
                Some((contract, Baseline::Quote, QUOTE_FIELDS))
            }) {
                Some((contract_id, contract, Baseline::Trade)) => {
                    // Index: the vendor sends `ms_of_day`, the price and the
                    // date. There is no bid, no ask, and so no midpoint
                    // between them. The market value served is the gateway's
                    // indicative figure, see `gateway_index_market_value`.
                    let pt = buf[6];
                    let Some(market_price) = gateway_index_market_value(buf[4], pt)
                        .and_then(|value| strict_fpss_price(value, pt))
                    else {
                        FPSS_MARKET_VALUE_DECODE_FAILURES.increment(1);
                        FPSS_INVALID_PRICE_TYPE_MARKET_VALUE.increment(1);
                        warn_invalid_price_type("index_market_value", contract_id, pt);
                        return Some(FpssEventInternal::Unparseable);
                    };
                    FPSS_MARKET_VALUE_EVENTS.increment(1);
                    Some(FpssEventInternal::Data(StreamData::IndexMarketValue {
                        contract,
                        ms_of_day: buf[0],
                        market_price,
                        date: buf[7],
                        received_at_ns,
                    }))
                }
                Some((contract_id, contract, _)) => {
                    let pt = buf[9];
                    // Compute market value on the raw integer bid/ask/sizes,
                    // keeping wire scale, then reassemble to dollars at the
                    // boundary like every other price field.
                    let (market_bid_i, market_ask_i) =
                        calculate_market_value(buf[3], buf[7], buf[1], buf[5]);
                    let market_price_i = market_value_midpoint(market_bid_i, market_ask_i);
                    let (Some(market_bid), Some(market_ask), Some(market_price)) = (
                        strict_fpss_price(market_bid_i, pt),
                        strict_fpss_price(market_ask_i, pt),
                        strict_fpss_price(market_price_i, pt),
                    ) else {
                        FPSS_MARKET_VALUE_DECODE_FAILURES.increment(1);
                        FPSS_INVALID_PRICE_TYPE_MARKET_VALUE.increment(1);
                        warn_invalid_price_type("market_value", contract_id, pt);
                        return Some(FpssEventInternal::Unparseable);
                    };
                    FPSS_MARKET_VALUE_EVENTS.increment(1);
                    Some(FpssEventInternal::Data(StreamData::MarketValue {
                        contract,
                        ms_of_day: buf[0],
                        market_bid,
                        market_ask,
                        market_price,
                        date: buf[10],
                        received_at_ns,
                    }))
                }
                None if delta_state.last_skipped => None,
                None => {
                    FPSS_MARKET_VALUE_DECODE_FAILURES.increment(1);
                    Some(FpssEventInternal::Unparseable)
                }
            }
        }

        StreamMsgType::ReqResponse => match parse_req_response(payload) {
            Ok((req_id, result)) => {
                tracing::debug!(req_id, result = ?result, "subscription response");
                Some(FpssEventInternal::Control(StreamControl::ReqResponse {
                    req_id,
                    result,
                }))
            }
            Err(e) => {
                tracing::warn!(error = %e, "failed to parse REQ_RESPONSE");
                Some(FpssEventInternal::Control(StreamControl::Error {
                    message: format!("failed to parse REQ_RESPONSE: {e}"),
                }))
            }
        },

        StreamMsgType::Start => {
            tracing::info!("market open signal received");
            delta_state.clear();
            local_contracts.clear(); // mirrors idToContract.clear() on the wire
            Some(FpssEventInternal::Control(StreamControl::MarketOpen))
        }

        StreamMsgType::Stop => {
            tracing::info!("market close signal received");
            delta_state.last_stop = Some(Instant::now());
            delta_state.clear();
            local_contracts.clear(); // mirrors idToContract.clear() on the wire
            Some(FpssEventInternal::Control(StreamControl::MarketClose))
        }

        StreamMsgType::Error => {
            // The dev server's replay loop boundary leaks FIT tick data into
            // Error frames. Detect binary content and skip silently -- these
            // are not real errors, just replay artifacts (logged + ignored).
            let is_binary = framing::is_binary_payload(payload);
            if is_binary {
                tracing::debug!(
                    len = payload.len(),
                    "skipping binary Error frame (replay boundary artifact)"
                );
                None
            } else {
                let message = String::from_utf8_lossy(payload).to_string();
                tracing::warn!(message = %message, "server error");
                Some(FpssEventInternal::Control(StreamControl::ServerError {
                    message,
                }))
            }
        }

        StreamMsgType::Disconnected => {
            let reason = parse_disconnect_reason(payload);
            tracing::warn!(reason = ?reason, "server disconnected us");
            // `RemoveReason::as_str` returns a `&'static str` per
            // variant, so the label allocation drops to zero. Disconnects
            // are rare, so this isn't a hot-path win — it's a
            // consistency fix per the "no per-event allocations"
            // discipline elsewhere in this module.
            metrics::counter!("thetadatadx.fpss.disconnects", "reason" => reason.as_str())
                .increment(1);
            authenticated.store(false, Ordering::Release);

            // Permanent errors -- no reconnect will fix these.
            if reconnect_delay(reason).is_none() {
                tracing::error!(reason = ?reason, "permanent disconnect -- stopping");
                shutdown.store(true, Ordering::Release);
            }

            Some(FpssEventInternal::Control(StreamControl::Disconnected {
                reason,
                cause: DisconnectCause::ServerSent,
            }))
        }

        // Known server→client control frames. Each of these previously
        // fell through to `UnknownFrame`, leaving consumers to filter
        // noise they did not ask for. Each now maps to its own typed
        // `StreamControl` variant so downstream code can match directly.
        StreamMsgType::Connected => {
            // Code 4: connection ack. Logs "connected" and returns — no
            // side effects other than acknowledging the transition.
            tracing::debug!("FPSS server CONNECTED frame received");
            Some(FpssEventInternal::Control(StreamControl::Connected))
        }

        StreamMsgType::Ping => {
            // Code 10: server heartbeat. Observed payload is a single
            // zero byte `[0]`; the client does NOT respond — the client
            // itself sends its own independent pings. Preserve the
            // raw payload for diagnostics so anomalous heartbeats can be
            // inspected after-the-fact.
            Some(FpssEventInternal::Control(StreamControl::Ping {
                payload: payload.to_vec(),
            }))
        }

        StreamMsgType::Reconnected => {
            // Code 13: server-side reconnect ack. Distinct from
            // `StreamControl::Reconnected` which the client emits when its
            // own auto-reconnect state machine completes. Both can be
            // observed in the same session — e.g. a client-side
            // reconnect produces `Reconnected`, while a transparent
            // server-side reconnect produces `ReconnectedServer`.
            //
            // The contracts and their stored rows stay, as in the terminal:
            // only START and STOP begin them anew.
            tracing::debug!("FPSS server RECONNECTED frame received");
            Some(FpssEventInternal::Control(StreamControl::ReconnectedServer))
        }

        StreamMsgType::Restart => {
            // Code 31: server stream restart. The terminal does nothing with
            // it, so the contracts and their stored rows stay.
            tracing::info!("FPSS server RESTART frame received");
            Some(FpssEventInternal::Control(StreamControl::Restart))
        }

        // Emit unrecognized frame codes as UnknownFrame events with raw
        // payload bytes preserved. This lets users capture broken frames
        // for upstream bug reports instead of silently dropping them.
        other => {
            tracing::warn!(code = ?other, payload_len = payload.len(), "unrecognized FPSS frame code");
            Some(FpssEventInternal::Control(StreamControl::UnknownFrame {
                code: other as u8,
                payload: payload.to_vec(),
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fpss::StreamEvent;
    use crate::tdbe::types::enums::RemoveReason;

    // -----------------------------------------------------------------------
    // FIT encoding helpers for trade mapping tests
    // -----------------------------------------------------------------------

    const FIELD_SEP: u8 = 0xB;
    const END_NIB: u8 = 0xD;
    const NEG_NIB: u8 = 0xE;

    /// Collect the decimal digits of an absolute i32 value as nibbles.
    /// Pushes a NEGATIVE nibble first if the value is negative.
    fn int_to_nibbles(val: i32) -> Vec<u8> {
        let mut nibbles = Vec::new();
        if val < 0 {
            nibbles.push(NEG_NIB);
        }
        let abs = (val as i64).unsigned_abs();
        if abs == 0 {
            nibbles.push(0);
            return nibbles;
        }
        let s = abs.to_string();
        for ch in s.chars() {
            nibbles.push(ch.to_digit(10).unwrap() as u8);
        }
        nibbles
    }

    /// Encode a slice of i32 values into a FIT byte buffer.
    /// Fields are separated by FIELD_SEP, terminated by END.
    fn encode_fit_row(fields: &[i32]) -> Vec<u8> {
        let mut nibbles: Vec<u8> = Vec::new();
        for (i, &val) in fields.iter().enumerate() {
            if i > 0 {
                nibbles.push(FIELD_SEP);
            }
            nibbles.extend(int_to_nibbles(val));
        }
        nibbles.push(END_NIB);

        // Pack nibbles into bytes (two per byte). Pad with 0 nibble if odd.
        let mut bytes = Vec::new();
        let mut i = 0;
        while i < nibbles.len() {
            let high = nibbles[i];
            let low = if i + 1 < nibbles.len() {
                nibbles[i + 1]
            } else {
                0
            };
            bytes.push((high << 4) | (low & 0x0F));
            i += 2;
        }
        bytes
    }

    /// For a frame with no bar ahead of its event.
    fn no_bar(bar: FpssEventInternal) {
        panic!("unexpected bar: {bar:?}");
    }

    // -----------------------------------------------------------------------
    // 8-field trade mapping (drives the full `decode_frame` pipeline)
    // -----------------------------------------------------------------------

    /// Drive `decode_frame` with a synthetic FIT-encoded `Trade` frame
    /// and assert on the resulting `StreamEvent::Data(StreamData::Trade{..})`.
    /// Asserting on the production decode-entry point pins the
    /// integration contract (FIT decode + tick-buffer -> field
    /// extraction + Arc<Contract> resolution + Price reassembly) rather
    /// than re-implementing the mapping inside the test body.
    #[test]
    fn decode_frame_8field_trade_emits_trade_data_with_correct_fields() {
        // 8-field trade layout (dev server format):
        //   FIT fields: [contract_id, ms_of_day, sequence, size, condition,
        //                price, exchange, price_type, date]
        //   = 1 contract_id + 8 data fields = 9 FIT fields total
        let fit_payload = encode_fit_row(&[
            100,      // contract_id
            34200000, // ms_of_day
            12345,    // sequence
            50,       // size
            6,        // condition
            5500000,  // price
            57,       // exchange
            6,        // price_type
            20250428, // date
        ]);

        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        let aapl: Arc<Contract> = Arc::new(Contract::stock("AAPL"));
        local_contracts.insert(100, Arc::clone(&aapl));

        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            StreamMsgType::Trade,
            &fit_payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );
        let evt = primary.expect("decode_frame must emit a primary Trade event");
        let public = expect_public(&evt);
        match public {
            StreamEvent::Data(StreamData::Trade {
                contract,
                ms_of_day,
                sequence,
                size,
                condition,
                price,
                exchange,
                date,
                ..
            }) => {
                // Contract resolves via the seeded local_contracts cache
                // (Arc refcount-clone).
                assert_eq!(&*contract.symbol, "AAPL");
                assert_eq!(*ms_of_day, 34200000);
                assert_eq!(*sequence, 12345);
                assert_eq!(*size, 50);
                assert_eq!(*condition, 6);
                assert!(
                    (*price - Price::new(5500000, 6).to_f64()).abs() < f64::EPSILON,
                    "price must reassemble via Price::new(value, price_type)"
                );
                assert_eq!(*exchange, 57);
                assert_eq!(*date, 20250428);
            }
            other => panic!("expected StreamEvent::Data(Trade), got {other:?}"),
        }
    }

    // -----------------------------------------------------------------------
    // Off-spec trade width rejection
    // -----------------------------------------------------------------------

    /// A trade row whose data-field count is not 8 has no known cell
    /// layout: forcing the 8-field index set onto it would read
    /// never-populated slots as price / price_type / date and emit a
    /// silently-wrong tick, and because the width is cached per contract it
    /// would mis-decode every later row too. The decoder must reject the row
    /// as `Unparseable` instead of continuing, mirroring how the
    /// invalid-price_type path handles a bad trade.
    #[test]
    fn decode_frame_offspec_trade_width_is_unparseable_not_silently_wrong() {
        // 10 data fields (+ contract_id = 11 FIT fields): a width the
        // decoder has no layout for.
        let fit_payload = encode_fit_row(&[
            300, // contract_id
            34200000, 12345, 50, 6, 5500000, 57, 6, 20250428, 1, 2,
        ]);

        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        local_contracts.insert(300, Arc::new(Contract::stock("AAPL")));

        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            StreamMsgType::Trade,
            &fit_payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );

        assert!(
            matches!(primary, Some(FpssEventInternal::Unparseable)),
            "an off-spec trade width must decode as Unparseable, got {primary:?}"
        );
    }

    /// A complete-but-narrow quote row (fewer than QUOTE_FIELDS data fields)
    /// must reject as `Unparseable`, not emit a tick whose trailing fields
    /// (date, price_type index) are silently read from never-populated slots.
    /// The Quote arm reads fixed indices, so without a width guard a short row
    /// would surface a zero-filled `date`/wrong price_type as real data.
    #[test]
    fn decode_frame_narrow_quote_width_is_unparseable_not_silently_wrong() {
        // 9 data fields (+ contract_id = 10 FIT fields); QUOTE_FIELDS is 11.
        let fit_payload = encode_fit_row(&[400, 34200000, 10, 5, 15025, 0, 20, 6, 15030, 0]);

        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        local_contracts.insert(400, Arc::new(Contract::stock("AAPL")));

        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            StreamMsgType::Quote,
            &fit_payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );

        assert!(
            matches!(primary, Some(FpssEventInternal::Unparseable)),
            "a narrow quote width must decode as Unparseable, got {primary:?}"
        );
    }

    /// A complete-but-narrow OHLCVC row (fewer than OHLCVC_FIELDS data fields)
    /// must reject as `Unparseable` rather than emit a bar whose high/low/close
    /// or trailing volume/count/date come from unpopulated slots.
    #[test]
    fn decode_frame_narrow_ohlcvc_width_is_unparseable_not_silently_wrong() {
        // 7 data fields (+ contract_id = 8 FIT fields); OHLCVC_FIELDS is 9.
        let fit_payload = encode_fit_row(&[500, 34200000, 15000, 15100, 14900, 15050, 1000, 6]);

        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        local_contracts.insert(500, Arc::new(Contract::stock("AAPL")));

        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            StreamMsgType::Ohlcvc,
            &fit_payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );

        assert!(
            matches!(primary, Some(FpssEventInternal::Unparseable)),
            "a narrow ohlcvc width must decode as Unparseable, got {primary:?}"
        );
    }

    // -----------------------------------------------------------------------
    // New control frame codes: 4 (Connected), 10 (Ping), 13 (ReconnectedServer),
    // 31 (Restart). Each of these previously fell through to UnknownFrame.
    // -----------------------------------------------------------------------

    fn decode_ctrl(code: StreamMsgType, payload: &[u8]) -> FpssEventInternal {
        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            code,
            payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );
        primary.expect("decode_frame must emit a primary event for known control codes")
    }

    /// Reborrow a primary `FpssEventInternal` from `decode_frame` as a
    /// public `&StreamEvent` for assertions, panicking on the
    /// internal-only variants the tests do not expect.
    fn expect_public(evt: &FpssEventInternal) -> &StreamEvent {
        evt.as_public()
            .expect("decode_frame primary event must reborrow as &StreamEvent")
    }

    #[test]
    fn decode_code_4_connected_emits_typed_variant() {
        let evt = decode_ctrl(StreamMsgType::Connected, &[]);
        match expect_public(&evt) {
            StreamEvent::Control(StreamControl::Connected) => {}
            other => panic!("expected Control(Connected), got {other:?}"),
        }
    }

    #[test]
    fn decode_code_10_ping_emits_typed_variant_with_payload() {
        // Observed on production FPSS streams: 1-byte payload `[0]`.
        let evt = decode_ctrl(StreamMsgType::Ping, &[0u8]);
        match expect_public(&evt) {
            StreamEvent::Control(StreamControl::Ping { payload }) => {
                assert_eq!(payload.as_slice(), &[0u8]);
            }
            other => panic!("expected Control(Ping), got {other:?}"),
        }
    }

    /// A DISCONNECTED frame is the one disconnect the server describes
    /// itself, so the event it decodes to carries the server's code and
    /// says the server sent it. Every other way a session ends is
    /// classified by the I/O loop, and a `TimedOut` from here has to stay
    /// distinguishable from this client's own read deadline.
    #[test]
    fn decode_code_12_disconnected_reports_the_server_as_the_cause() {
        for (code, reason) in [
            (4i16, RemoveReason::TimedOut),
            (12, RemoveReason::TooManyRequests),
            (15, RemoveReason::ServerRestarting),
        ] {
            let evt = decode_ctrl(StreamMsgType::Disconnected, &code.to_be_bytes());
            match expect_public(&evt) {
                StreamEvent::Control(StreamControl::Disconnected { reason: got, cause }) => {
                    assert_eq!(*got, reason, "wire code {code} must decode to {reason:?}");
                    assert_eq!(
                        *cause,
                        DisconnectCause::ServerSent,
                        "a decoded DISCONNECTED frame is the server speaking"
                    );
                }
                other => panic!("expected Control(Disconnected), got {other:?}"),
            }
        }
    }

    #[test]
    fn decode_code_31_restart_emits_typed_variant() {
        assert!(matches!(
            decode_ctrl(StreamMsgType::Restart, &[]),
            FpssEventInternal::Control(StreamControl::Restart)
        ));
    }

    #[test]
    fn decode_code_13_reconnected_server_emits_typed_variant() {
        let evt = decode_ctrl(StreamMsgType::Reconnected, &[]);
        match expect_public(&evt) {
            StreamEvent::Control(StreamControl::ReconnectedServer) => {}
            other => panic!("expected Control(ReconnectedServer), got {other:?}"),
        }
    }

    // -----------------------------------------------------------------------
    // ContractAssigned must now hand out Arc<Contract> -- the same Arc that
    // every subsequent data event carries, proving the hot-path refcount
    // claim: one heap allocation per contract_id, not per event.
    // -----------------------------------------------------------------------

    #[test]
    fn contract_assigned_uses_arc_contract_and_shares_heap_allocation() {
        use crate::fpss::protocol::Contract as ProtoContract;

        // Build a synthetic CONTRACT payload: 4-byte id + contract bytes.
        let expected_contract = ProtoContract::stock("AAPL");
        let mut payload = Vec::new();
        payload.extend_from_slice(&777i32.to_be_bytes());
        payload.extend_from_slice(&expected_contract.to_bytes());

        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();

        let primary = decode_frame(
            StreamMsgType::Contract,
            &payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );

        let primary_internal = primary.expect("ContractAssigned must emit a primary event");
        let assigned_arc: Arc<Contract> = match expect_public(&primary_internal) {
            StreamEvent::Control(StreamControl::ContractAssigned { id, contract }) => {
                assert_eq!(*id, 777);
                assert_eq!(&*contract.symbol, "AAPL");
                // The Arc inside the event and the Arc in the thread-local
                // cache must point at the SAME Contract heap cell — a
                // different pointer would mean we regressed to per-event
                // Contract::clone.
                let emitted_ptr = Arc::as_ptr(contract);
                let cache_ptr = Arc::as_ptr(
                    local_contracts
                        .get(&777)
                        .expect("local cache must have the contract"),
                );
                assert_eq!(
                    emitted_ptr, cache_ptr,
                    "event's Arc<Contract> must alias the I/O thread cache"
                );
                Arc::clone(contract)
            }
            other => panic!("expected Control(ContractAssigned), got {other:?}"),
        };

        // Every StreamData event decoded after the assignment must carry
        // an Arc<Contract> pointing at that same heap allocation. Verify
        // via the resolve_contract helper path (quote frame).
        //
        // Craft a minimal FIT quote payload for contract_id 777.
        const FIELD_SEP: u8 = 0xB;
        const END_NIB: u8 = 0xD;
        fn nibbles(val: i32) -> Vec<u8> {
            let abs = (val as i64).unsigned_abs();
            let s = abs.to_string();
            s.chars().map(|c| c.to_digit(10).unwrap() as u8).collect()
        }
        let mut nibs: Vec<u8> = Vec::new();
        for (i, v) in [777i32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0].iter().enumerate() {
            if i > 0 {
                nibs.push(FIELD_SEP);
            }
            nibs.extend(nibbles(*v));
        }
        nibs.push(END_NIB);
        let mut bytes = Vec::new();
        let mut j = 0;
        while j < nibs.len() {
            let h = nibs[j];
            let l = if j + 1 < nibs.len() { nibs[j + 1] } else { 0 };
            bytes.push((h << 4) | (l & 0x0F));
            j += 2;
        }

        let primary = decode_frame(
            StreamMsgType::Quote,
            &bytes,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );
        let primary_internal = primary.expect("Quote must emit a primary event");
        match expect_public(&primary_internal) {
            StreamEvent::Data(StreamData::Quote { contract, .. }) => {
                assert_eq!(&*contract.symbol, "AAPL");
                // Arc::ptr_eq proves both events share the SAME heap
                // allocation — `assert_eq!(contract.symbol, "AAPL")` alone
                // only checks that both events carry the same *value*,
                // which a regression to per-event Contract::clone would
                // still pass. Pointer equality pins down the exact
                // optimisation the feature promises.
                assert!(
                    Arc::ptr_eq(&assigned_arc, contract),
                    "quote's Arc<Contract> must alias the ContractAssigned Arc"
                );
            }
            other => panic!("expected Data(Quote), got {other:?}"),
        }
    }

    // -----------------------------------------------------------------------
    // Non-zero Ping payload: every byte must survive the control dispatch.
    // -----------------------------------------------------------------------

    #[test]
    fn decode_code_10_ping_preserves_multi_byte_payload() {
        // The protocol keeps the Ping payload opaque for diagnostics;
        // the `[0]` single-byte case was already tested. A multi-byte
        // payload (e.g. `[0, 1, 2]`) MUST be preserved byte-for-byte
        // so post-hoc trace inspection catches anomalous heartbeats.
        let evt = decode_ctrl(StreamMsgType::Ping, &[0u8, 1u8, 2u8]);
        match expect_public(&evt) {
            StreamEvent::Control(StreamControl::Ping { payload }) => {
                assert_eq!(payload.as_slice(), &[0u8, 1u8, 2u8]);
            }
            other => panic!("expected Control(Ping), got {other:?}"),
        }
    }

    #[test]
    fn decode_frame_quote_invalid_price_type_drops_to_unparseable() {
        // 11-field quote layout (FIT prefix: contract_id):
        //   [contract_id, ms_of_day, bid_size, bid_exchange, bid,
        //    bid_condition, ask_size, ask_exchange, ask, ask_condition,
        //    price_type, date]
        let fit_payload = encode_fit_row(&[
            300, 34_200_000, 10, 4, 15_025, 0, 12, 4, 15_030, 0, 20, 20_250_428,
        ]);
        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        local_contracts.insert(300, Arc::new(Contract::stock("AAPL")));
        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            StreamMsgType::Quote,
            &fit_payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );
        match primary {
            Some(FpssEventInternal::Unparseable) => {}
            other => {
                panic!("expected Unparseable for out-of-range Quote price_type, got {other:?}")
            }
        }
    }

    #[test]
    fn decode_frame_8field_trade_invalid_price_type_drops_to_unparseable() {
        // 8-field trade layout:
        //   [contract_id, ms_of_day, sequence, size, condition,
        //    price, exchange, price_type, date]
        let fit_payload = encode_fit_row(&[
            400, 34_200_000, 12_345, 50, 6, 5_500_000, 57, 21, 20_250_428,
        ]);
        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        local_contracts.insert(400, Arc::new(Contract::stock("AAPL")));
        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            StreamMsgType::Trade,
            &fit_payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );
        match primary {
            Some(FpssEventInternal::Unparseable) => {}
            other => {
                panic!("expected Unparseable for out-of-range Trade price_type, got {other:?}")
            }
        }
    }

    #[test]
    fn decode_frame_ohlcvc_invalid_price_type_drops_to_unparseable() {
        // 9-field OHLCVC layout (server-seeded bar):
        //   [contract_id, ms_of_day, open, high, low, close, volume,
        //    count, price_type, date]
        let fit_payload = encode_fit_row(&[
            600, 34_200_000, 15_025, 15_100, 14_950, 15_080, 1_000, 10, -1, 20_250_428,
        ]);
        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        local_contracts.insert(600, Arc::new(Contract::stock("AAPL")));
        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            StreamMsgType::Ohlcvc,
            &fit_payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );
        match primary {
            Some(FpssEventInternal::Unparseable) => {}
            other => {
                panic!("expected Unparseable for negative Ohlcvc price_type, got {other:?}")
            }
        }
    }

    // -----------------------------------------------------------------------
    // OHLC bars
    // -----------------------------------------------------------------------

    /// One connection, fed encoded frames.
    struct Session {
        contracts: FxHashMap<i32, Arc<Contract>>,
        delta: DeltaState,
        /// Each contract's last trade: the wire carries the difference to it.
        trades: FxHashMap<i32, [i32; TRADE_FIELDS]>,
    }

    /// `(symbol, ms_of_day, open, high, low, close, volume, count)`
    type BarFields = (String, i32, f64, f64, f64, f64, i64, i64);

    impl Session {
        fn new() -> Self {
            Self {
                contracts: FxHashMap::default(),
                delta: DeltaState::new(),
                trades: FxHashMap::default(),
            }
        }

        /// The bar a frame puts ahead of its event, and the event.
        fn feed(&mut self, code: StreamMsgType, payload: &[u8]) -> [Option<FpssEventInternal>; 2] {
            let (authenticated, shutdown) = (AtomicBool::new(true), AtomicBool::new(false));
            let mut bar = None;
            let event = decode_frame(
                code,
                payload,
                42,
                &authenticated,
                &mut self.contracts,
                &shutdown,
                &mut self.delta,
                |ahead| bar = Some(ahead),
            );
            [bar, event]
        }

        fn assign(&mut self, id: i32, symbol: &str) {
            let mut payload = id.to_be_bytes().to_vec();
            payload.extend(Contract::stock(symbol).to_bytes());
            self.feed(StreamMsgType::Contract, &payload);
        }

        /// The vendor's bar: OHLC, volume, count and price type.
        fn bar(&mut self, id: i32, row: [i32; 7]) -> [Option<BarFields>; 2] {
            let [o, h, l, c, volume, count, price_type] = row;
            let row = [id, 1_000, o, h, l, c, volume, count, price_type, 20_260_701];
            self.feed(StreamMsgType::Ohlcvc, &encode_fit_row(&row))
                .map(|event| event.map(|event| fields(&event)))
        }

        /// The bar a trade puts ahead of itself.
        fn trade(&mut self, id: i32, ms: i32, size: i32, price: (i32, i32)) -> Option<BarFields> {
            let row = [ms, 1, size, 0, price.0, 57, price.1, 20_260_701];
            let last = self.trades.insert(id, row).unwrap_or_default();
            let mut wire = vec![id];
            wire.extend(row.iter().zip(last).map(|(now, last)| now - last));
            let [bar, trade] = self.feed(StreamMsgType::Trade, &encode_fit_row(&wire));
            assert!(
                matches!(&trade, Some(FpssEventInternal::Data(StreamData::Trade { size: s, .. })) if *s == size),
                "the trade follows its bar, got {trade:?}"
            );
            bar.map(|bar| fields(&bar))
        }
    }

    fn fields(event: &FpssEventInternal) -> BarFields {
        match event {
            FpssEventInternal::Data(StreamData::Ohlcvc {
                contract,
                ms_of_day,
                open,
                high,
                low,
                close,
                volume,
                count,
                date: 20_260_701,
                received_at_ns: 42,
            }) => (
                contract.symbol.to_string(),
                *ms_of_day,
                *open,
                *high,
                *low,
                *close,
                *volume,
                *count,
            ),
            other => panic!("expected a bar, got {other:?}"),
        }
    }

    #[test]
    fn a_bar_follows_the_trades_of_its_contract() {
        let mut session = Session::new();
        for (id, symbol) in [(7, "NVDA"), (8, "MU"), (9, "AMD")] {
            session.assign(id, symbol);
        }
        let bar = |symbol: &str, ms, high, low, close, volume, count| {
            Some((
                symbol.to_string(),
                ms,
                206.0,
                high,
                low,
                close,
                volume,
                count,
            ))
        };
        // Volume and count are unsigned on the wire: these are
        // 2_225_611_194 and 2_286_840_317.
        let row = [
            20_600,
            20_650,
            20_500,
            20_600,
            -2_069_356_102,
            -2_008_126_979,
            8,
        ];
        let first = |symbol| {
            bar(
                symbol,
                1_000,
                206.5,
                205.0,
                206.0,
                2_225_611_194,
                2_286_840_317,
            )
        };
        assert_eq!(session.bar(7, row), [None, first("NVDA")]);
        assert_eq!(session.bar(8, row), [None, first("MU")]);
        // The vendor's bar counts the first trade already.
        assert_eq!(session.trade(7, 1_000, 5, (20_600, 8)), None);
        assert_eq!(session.trade(8, 1_000, 5, (20_600, 8)), None);
        // 206.525 in a bar of cents is 206.52.
        assert_eq!(
            session.trade(7, 2_000, 7, (206_525, 7)),
            bar(
                "NVDA",
                2_000,
                206.52,
                205.0,
                206.52,
                2_225_611_201,
                2_286_840_318
            )
        );
        // No bar has come for this contract.
        assert_eq!(session.trade(9, 2_000, 1, (20_600, 8)), None);
        assert_eq!(session.trade(9, 2_500, 1, (20_600, 8)), None);
        // Another bar for a contract is neither delivered nor kept.
        assert_eq!(session.bar(7, [1; 7]), [None, None]);
        assert_eq!(
            session.trade(7, 3_000, 3, (2_041, 9)),
            bar(
                "NVDA",
                3_000,
                206.52,
                204.1,
                204.1,
                2_225_611_204,
                2_286_840_319
            )
        );
        assert_eq!(
            session.trade(8, 3_000, 1, (20_600, 8)),
            bar(
                "MU",
                3_000,
                206.5,
                205.0,
                206.0,
                2_225_611_195,
                2_286_840_318
            )
        );

        // The id sent again with its contract goes on with the bar; with
        // another contract, the bar does not become that contract's.
        session.assign(7, "NVDA");
        assert!(session.trade(7, 4_000, 1, (20_600, 8)).is_some());
        session.assign(7, "MSFT");
        assert_eq!(session.trade(7, 5_000, 1, (20_600, 8)), None);
        assert_eq!(session.bar(7, row), [None, first("MSFT")]);

        // A bar for no known contract is neither delivered nor kept.
        assert_eq!(session.bar(99, row), [None, None]);
        session.assign(99, "TSLA");
        assert_eq!(session.trade(99, 1_000, 1, (20_600, 8)), None);
        assert_eq!(session.trade(99, 2_000, 1, (20_600, 8)), None);
    }

    /// The bid and ask of the quote a row changes, with its time.
    fn quote(session: &mut Session, code: StreamMsgType, row: &[i32]) -> Option<(i32, f64, f64)> {
        match session.feed(code, &encode_fit_row(row))[1].as_ref()? {
            FpssEventInternal::Data(StreamData::Quote {
                ms_of_day,
                bid,
                ask,
                ..
            }) => Some((*ms_of_day, *bid, *ask)),
            other => panic!("expected a quote, got {other:?}"),
        }
    }

    const FULL_QUOTE: [i32; 12] = [
        7, 34_200_000, 10, 1, 10_000, 50, 10, 1, 10_010, 50, 8, 20_260_701,
    ];

    #[test]
    fn a_tick_for_a_contract_that_is_not_known_changes_nothing() {
        let mut session = Session::new();
        session.assign(7, "AAPL");
        quote(&mut session, StreamMsgType::Quote, &FULL_QUOTE).expect("a quote");
        session.feed(StreamMsgType::Stop, &[]);
        // A late change from the session that has ended.
        let late = [7, 5, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0];
        assert_eq!(quote(&mut session, StreamMsgType::Quote, &late), None);
        session.assign(7, "MSFT");
        assert_eq!(
            quote(&mut session, StreamMsgType::Quote, &FULL_QUOTE),
            Some((34_200_000, 100.0, 100.1))
        );
    }

    #[test]
    fn a_market_value_row_that_is_not_a_quote_changes_nothing() {
        let mut session = Session::new();
        session.assign(7, "AAPL");
        quote(&mut session, StreamMsgType::Quote, &FULL_QUOTE).expect("a quote");
        // In the trade layout, and with a bid change in a row too short.
        for row in [&[7, 100, 5, 0, 0, 10, 0, 0, 0][..], &[7, 0, 0, 0, 5]] {
            assert_eq!(
                quote(&mut session, StreamMsgType::MarketValue, row),
                None,
                "{row:?}"
            );
        }
        assert_eq!(
            quote(&mut session, StreamMsgType::Quote, &[7, 1_000, 0, 0, 1]),
            Some((34_201_000, 100.01, 100.1))
        );
    }

    #[test]
    fn a_server_reconnect_or_restart_keeps_the_contracts_and_their_rows() {
        for code in [StreamMsgType::Reconnected, StreamMsgType::Restart] {
            let mut session = Session::new();
            session.assign(7, "AAPL");
            quote(&mut session, StreamMsgType::Quote, &FULL_QUOTE).expect("a quote");
            session.bar(7, [20_600, 20_650, 20_500, 20_600, 10, 1, 8]);
            session.trade(7, 1_000, 5, (20_600, 8));

            session.feed(code, &[]);
            assert_eq!(
                quote(&mut session, StreamMsgType::Quote, &[7, 1_000, 0, 0, 1]),
                Some((34_201_000, 100.01, 100.1)),
                "{code:?}"
            );
            assert!(
                session.trade(7, 2_000, 5, (20_600, 8)).is_some(),
                "{code:?}"
            );
        }
    }

    #[test]
    fn a_trade_price_is_cut_to_the_unit_of_the_bar_or_to_cents() {
        for (price, bar_type, close) in [
            ((206_425, 7), 8, 206.42),
            ((-1_239, 7), 8, -1.23),
            ((99, 6), 8, 0.0),
            ((1_150_000, 4), 8, 1.15),
            // Exact beyond the 32 bits the terminal computes it in.
            ((5_000, 10), 4, 5_000.0),
            ((i32::MAX, 1), 19, 2.14),
            // Type 0 is an absent price.
            ((i32::MAX, 0), 8, 0.0),
            ((5, 8), 0, 0.0),
        ] {
            let mut session = Session::new();
            session.assign(7, "NVDA");
            session.bar(7, [0, 0, 0, 0, 1, 1, bar_type]);
            session.trade(7, 1_000, 1, (0, 8));
            let bar = session.trade(7, 2_000, 1, price).expect("a bar");
            assert_eq!(bar.5, close, "{price:?} in {bar_type}");
        }
    }

    #[test]
    fn a_trade_keeps_its_decimals_in_a_bar_the_vendor_sent_in_fewer() {
        // SPXW: the bar is in tenths, its trades are in cents.
        let mut session = Session::new();
        session.assign(7, "SPXW");
        session.bar(7, [18, 30, 18, 30, 10, 2, 9]);
        assert_eq!(session.trade(7, 1_000, 1, (305, 8)), None);
        for (price, high, low) in [(195, 3.05, 1.8), (139, 3.05, 1.39), (311, 3.11, 1.39)] {
            let bar = session.trade(7, 2_000, 1, (price, 8)).expect("a bar");
            assert_eq!((bar.3, bar.4, bar.5), (high, low, f64::from(price) / 100.0));
        }
    }

    #[test]
    fn bars_start_over_with_the_session() {
        for reset in [StreamMsgType::Start, StreamMsgType::Stop] {
            let mut session = Session::new();
            session.assign(7, "NVDA");
            session.bar(7, [20_600, 20_650, 20_500, 20_600, 10, 1, 8]);
            session.trade(7, 1_000, 5, (20_600, 8));
            assert!(session.trade(7, 2_000, 5, (20_600, 8)).is_some());

            session.feed(reset, &[]);
            session.trades.clear();
            session.assign(7, "NVDA");
            assert_eq!(session.trade(7, 3_000, 5, (20_600, 8)), None, "{reset:?}");
            assert_eq!(session.trade(7, 4_000, 5, (20_600, 8)), None, "{reset:?}");
        }
    }

    /// Every branch of the market value calculation, with the terminal's own
    /// result for the same quote.
    #[test]
    fn calculate_market_value_agrees_with_the_terminal() {
        // (bid, ask, bid_size, ask_size) -> (market_bid, market_ask, midpoint)
        for (quote, expected) in [
            // Wider than a cent, ask size not larger: both sides move inwards.
            ((15_025, 15_030, 10, 10), (15_026, 15_029, 15_027)),
            // One cent wide: the bid stays below the ask.
            ((775, 776, 10, 5), (774, 775, 774)),
            // Larger ask size: both sides move outwards.
            ((15_025, 15_030, 5, 40), (15_024, 15_031, 15_027)),
            ((1, 30, 1, 9), (1, 31, 16)),
            // Locked.
            ((15_030, 15_030, 10, 10), (15_029, 15_029, 15_029)),
            ((15_030, 15_030, 5, 40), (15_031, 15_031, 15_031)),
            // Crossed by one or two ticks: inwards whatever the sizes.
            ((777, 776, 5, 10), (778, 775, 776)),
            ((778, 776, 5, 10), (779, 775, 777)),
            // Crossed by more: the sizes decide again.
            ((779, 776, 5, 10), (778, 777, 777)),
            // The floors at a price of a tick or two, and an empty bid.
            ((1, 2, 10, 10), (1, 2, 1)),
            ((0, 50, 10, 10), (0, 49, 24)),
        ] {
            let (bid, ask, bid_size, ask_size) = quote;
            let (market_bid, market_ask) = calculate_market_value(bid, ask, bid_size, ask_size);
            assert_eq!(
                (
                    market_bid,
                    market_ask,
                    market_value_midpoint(market_bid, market_ask)
                ),
                expected,
                "quote {quote:?}"
            );
        }
    }

    /// A malformed or adversarial frame can decode to a degenerate
    /// `i32::MAX` / `i32::MIN` bid/ask. The ±1 nudges must saturate at the
    /// `i32` bounds rather than overflow — the decoder must not panic on
    /// arbitrary wire bytes. This pins the saturation on every branch that
    /// nudges by ±1, at both extremes and across the size-imbalance and
    /// equality paths.
    #[test]
    fn calculate_market_value_saturates_at_i32_extremes() {
        // ask_size > bid_size, ask == i32::MAX → `ask + 1` would overflow.
        // market_ask saturates to i32::MAX; bid != ask so the ask-heavy
        // bid branch decrements bid (15_000 - 1).
        let (mb, ma) = calculate_market_value(15_000, i32::MAX, 0, 1);
        assert_eq!(ma, i32::MAX);
        assert_eq!(mb, 14_999);

        // Balanced sizes, ask == i32::MIN (≤ 2) → ask cell unchanged; bid == 0
        // short-circuits market_bid to 0.
        let (mb, ma) = calculate_market_value(0, i32::MIN, 10, 10);
        assert_eq!(ma, i32::MIN);
        assert_eq!(mb, 0);

        // Balanced sizes, ask large (> 2) → `ask - 1`; bid == i32::MAX is not
        // < ask, so the final branch nudges `bid + 1` — saturates.
        let (mb, ma) = calculate_market_value(i32::MAX, i32::MAX - 1, 10, 10);
        assert_eq!(ma, i32::MAX - 2);
        assert_eq!(mb, i32::MAX);

        // Balanced sizes, bid == i32::MIN < ask → the clamp branch:
        // `(market_ask - 1).max(0).min(bid + 1)`. The `.max(0)` floors only
        // `market_ask - 1` (99 - 1 = 98); the `.min(bid + 1)` then takes the
        // saturating `bid + 1` (i32::MIN + 1), which is the smaller operand.
        let (mb, ma) = calculate_market_value(i32::MIN, 100, 10, 10);
        assert_eq!(ma, 99);
        assert_eq!(mb, i32::MIN + 1);

        // ask_size > bid_size with both bid and ask at i32::MIN. bid == ask
        // short-circuits market_bid to market_ask, which saturates on
        // `ask + 1` (i32::MIN + 1, no overflow) — exercises the equality path
        // at the low extreme.
        let (mb, ma) = calculate_market_value(i32::MIN, i32::MIN, 0, 1);
        assert_eq!(ma, i32::MIN + 1);
        assert_eq!(mb, i32::MIN + 1);

        // The midpoint of any saturated pair must itself stay in range.
        let mid = market_value_midpoint(i32::MAX, i32::MAX);
        assert_eq!(mid, i32::MAX);
        let mid = market_value_midpoint(i32::MIN, i32::MIN);
        assert_eq!(mid, i32::MIN);
    }

    /// The streamed index market value is the gateway's indicative figure:
    /// the wire price moved by 1 to 5 cents up or down, never left exact.
    /// Across 200 decodes every offset must be one the gateway can produce,
    /// and all ten must appear, so serving the raw price, dropping the
    /// never-zero step or skewing the range each fail here.
    #[test]
    fn decode_frame_index_market_value_carries_the_gateway_offset() {
        // An index market value carries the 8-field trade layout, not the
        // 11-field quote layout, because an index has no NBBO. The terminal
        // routes it to the trade baseline for the same reason.
        //
        //   [contract_id, ms_of_day, seq, size, condition, price, exchange,
        //    price_type, date]
        let fit_payload = encode_fit_row(&[
            200,        // contract_id
            34_200_000, // ms_of_day
            12_345,     // sequence
            0,          // size
            0,          // condition
            560_012,    // price, in cents at price type 8
            0,          // exchange
            8,          // price_type
            20_250_428, // date
        ]);
        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..200 {
            let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
            local_contracts.insert(200, Arc::new(Contract::index("SPX")));
            let mut delta_state = DeltaState::new();
            let evt = decode_frame(
                StreamMsgType::MarketValue,
                &fit_payload,
                0,
                &authenticated,
                &mut local_contracts,
                &shutdown,
                &mut delta_state,
                no_bar,
            )
            .expect("an index market value must decode");
            match expect_public(&evt) {
                StreamEvent::Data(StreamData::IndexMarketValue {
                    contract,
                    ms_of_day,
                    market_price,
                    date,
                    ..
                }) => {
                    assert_eq!(&*contract.symbol, "SPX");
                    assert_eq!(*ms_of_day, 34_200_000);
                    assert_eq!(*date, 20_250_428);
                    let cents = ((*market_price - 5_600.12) * 100.0).round() as i32;
                    assert!(
                        (1..=5).contains(&cents.abs()),
                        "offset of {cents} cents is outside what the gateway produces"
                    );
                    seen.insert(cents);
                }
                other => panic!("expected an IndexMarketValue event, got {other:?}"),
            }
        }
        assert_eq!(
            seen.into_iter().collect::<Vec<_>>(),
            vec![-5, -4, -3, -2, -1, 1, 2, 3, 4, 5],
            "every gateway offset should appear across 200 decodes"
        );
    }

    /// Drive the full `decode_frame` pipeline with a synthetic FIT
    /// MARKET_VALUE frame (same 11-field quote layout) and assert the
    /// emitted `StreamData::MarketValue` carries the calculated bid/ask/price
    /// reassembled to dollars via the same `Price` path as every other tick.
    #[test]
    fn decode_frame_market_value_emits_calculated_fields() {
        // 11-field quote layout (FIT prefix: contract_id):
        //   [contract_id, ms_of_day, bid_size, bid_exchange, bid,
        //    bid_condition, ask_size, ask_exchange, ask, ask_condition,
        //    price_type, date]
        let fit_payload = encode_fit_row(&[
            100,        // contract_id
            34_200_000, // ms_of_day
            10,         // bid_size
            4,          // bid_exchange
            15_025,     // bid
            0,          // bid_condition
            10,         // ask_size
            4,          // ask_exchange
            15_030,     // ask
            0,          // ask_condition
            8,          // price_type
            20_250_428, // date
        ]);
        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        local_contracts.insert(100, Arc::new(Contract::stock("AAPL")));
        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            StreamMsgType::MarketValue,
            &fit_payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );
        let evt = primary.expect("decode_frame must emit a primary MarketValue event");
        match expect_public(&evt) {
            StreamEvent::Data(StreamData::MarketValue {
                contract,
                ms_of_day,
                market_bid,
                market_ask,
                market_price,
                date,
                ..
            }) => {
                assert_eq!(&*contract.symbol, "AAPL");
                assert_eq!(*ms_of_day, 34_200_000);
                assert_eq!(*date, 20_250_428);
                // Balanced book, ask>2: market_ask=15029, market_bid=15026,
                // mid=15027 — reassembled through Price(value, price_type=8).
                assert!((*market_ask - Price::new(15_029, 8).to_f64()).abs() < f64::EPSILON);
                assert!((*market_bid - Price::new(15_026, 8).to_f64()).abs() < f64::EPSILON);
                assert!((*market_price - Price::new(15_027, 8).to_f64()).abs() < f64::EPSILON);
                // Parity invariant: bid <= price <= ask.
                assert!(*market_bid <= *market_price && *market_price <= *market_ask);
            }
            other => panic!("expected Data(MarketValue), got {other:?}"),
        }
    }

    #[test]
    fn decode_frame_market_value_invalid_price_type_drops_to_unparseable() {
        let fit_payload = encode_fit_row(&[
            300, 34_200_000, 10, 4, 15_025, 0, 12, 4, 15_030, 0, 20, 20_250_428,
        ]);
        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        local_contracts.insert(300, Arc::new(Contract::stock("AAPL")));
        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            StreamMsgType::MarketValue,
            &fit_payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );
        match primary {
            Some(FpssEventInternal::Unparseable) => {}
            other => panic!("expected Unparseable for out-of-range price_type, got {other:?}"),
        }
    }

    #[test]
    fn decode_frame_quote_in_range_price_type_still_emits_data() {
        let fit_payload = encode_fit_row(&[
            700, 34_200_000, 10, 4, 15_025, 0, 12, 4, 15_030, 0, 8, 20_250_428,
        ]);
        let mut local_contracts: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        local_contracts.insert(700, Arc::new(Contract::stock("AAPL")));
        let authenticated = AtomicBool::new(true);
        let shutdown = AtomicBool::new(false);
        let mut delta_state = DeltaState::new();
        let primary = decode_frame(
            StreamMsgType::Quote,
            &fit_payload,
            0,
            &authenticated,
            &mut local_contracts,
            &shutdown,
            &mut delta_state,
            no_bar,
        );
        let evt = primary.expect("in-range Quote frame must emit a primary event");
        match expect_public(&evt) {
            StreamEvent::Data(StreamData::Quote { bid, ask, .. }) => {
                assert!((*bid - Price::new(15_025, 8).to_f64()).abs() < f64::EPSILON);
                assert!((*ask - Price::new(15_030, 8).to_f64()).abs() < f64::EPSILON);
            }
            other => panic!("expected Data(Quote) for in-range price_type, got {other:?}"),
        }
    }

    /// The delta-decode maps grow with the live universe and retain every
    /// distinct contract id within a session: there is no per-session cap
    /// (the terminal imposes none), so a large distinct-id universe is held
    /// in full. The maps reset only at START/STOP/RESTART/RECONNECTED
    /// session boundaries via `DeltaState::clear`.
    #[test]
    fn delta_state_normal_session_retains_all_contracts() {
        let mut delta_state = DeltaState::new();
        let mut out: TickFields = [0; crate::fpss::delta::MAX_DATA_FIELDS];

        let n = 500i32; // a generous live universe.
        for id in 0..n {
            let payload = encode_fit_row(&[id, 34_200_000, 0, 50, 6, 5_500_000, 57, 6, 20_250_428]);
            delta_state
                .decode_shape(
                    Baseline::Trade,
                    StreamMsgType::Trade as u8,
                    &payload,
                    TRADE_FIELDS,
                    &mut out,
                )
                .expect("absolute tick decodes");
        }

        assert_eq!(
            delta_state.state_sizes(),
            n as usize,
            "every distinct id retained in the baseline map"
        );
    }
}
