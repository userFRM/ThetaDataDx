//! Subscribe / unsubscribe request handling from WebSocket clients.

use axum::extract::ws::WebSocket;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use sonic_rs::JsonType;
use sonic_rs::prelude::*;

use thetadatadx::fpss::protocol::{Contract, Subscription};
use thetadatadx::time::is_valid_yyyymmdd;
use thetadatadx::{SecType, StreamResponseType};
use tokio::sync::oneshot;

use crate::state::{AppState, StrikeFormat};

use super::format::build_req_response;
use super::session::send_response;

/// Max accepted payload size for a single client `Message::Text` frame.
///
/// A legitimate subscribe / stop envelope is <200 bytes; 4 KiB leaves
/// comfortable headroom for long ticker lists or extra fields while
/// rejecting a multi-megabyte JSON bomb before `sonic_rs::from_str`
/// touches the bytes.
pub(super) const WS_MAX_TEXT_BYTES: usize = 4 * 1024;

/// The answers to come to one WebSocket session's requests, each
/// the message to send, if any.
pub(super) type Answers = FuturesUnordered<BoxFuture<'static, Option<String>>>;

/// Answer a client's request once the streaming server has answered it, from
/// `answers`, or at once when it is refused here.
pub(super) async fn handle_client_message(
    state: &AppState,
    text: &str,
    socket: &mut WebSocket,
    answers: &mut Answers,
) {
    let (req_id, add, subscriptions) = match read_request(text, state.strike_format()) {
        Ok(Request::Stop) => {
            tracing::info!("WebSocket client requested STOP");
            stop(state);
            return;
        }
        Ok(Request::Stream {
            req_id,
            add,
            subscriptions,
        }) => (req_id, add, subscriptions),
        Err((req_id, reason)) => {
            tracing::warn!(req_id, %reason, request = %text, "WebSocket request refused");
            let resp = build_req_response(StreamResponseType::Error, req_id, Some(reason));
            send_response(socket, &resp, "refusal_reply").await;
            return;
        }
    };

    tracing::info!(
        req_id,
        add,
        subscriptions = ?subscriptions,
        "WebSocket subscription command"
    );

    let stream = state.client().stream();
    if stream.is_streaming() {
        let sent = subscriptions
            .into_iter()
            .map(|sub| {
                if add {
                    stream.subscribe_answered(sub)
                } else {
                    stream.unsubscribe_answered(sub)
                }
            })
            .collect::<Result<Vec<_>, _>>();
        match sent {
            Ok(answered) => answers.push(answer(req_id, answered).boxed()),
            Err(e) => {
                tracing::warn!(error = %e, "streaming subscription failed");
                let cause = Some(e.to_string());
                let resp = build_req_response(StreamResponseType::Error, req_id, cause);
                send_response(socket, &resp, "subscription_reply").await;
            }
        }
    } else {
        // Streaming is not running, so the command cannot be honored.
        // Acknowledging it as a success would be a false positive: the
        // client believes it is subscribed while no feed is installed.
        tracing::warn!("streaming not started, subscription command rejected");
        let resp = build_req_response(
            StreamResponseType::Error,
            req_id,
            Some("streaming is not started".to_string()),
        );
        send_response(socket, &resp, "streaming_off_reply").await;
    }
}

/// The answer to request `req_id` once the streaming server
/// has answered each of its subscriptions: `SUBSCRIBED` when it took them
/// all, or its first refusal. Without a refusal, a request with a
/// subscription the server left unanswered is not answered either, as the
/// terminal answers only what the server answers.
async fn answer(
    req_id: i64,
    answered: Vec<oneshot::Receiver<StreamResponseType>>,
) -> Option<String> {
    let mut response = Some(StreamResponseType::Subscribed);
    for answer in answered {
        match answer.await {
            Ok(StreamResponseType::Subscribed) => {}
            Ok(refusal) => {
                response = Some(refusal);
                break;
            }
            Err(_) => response = None,
        }
    }
    sonic_rs::to_string(&build_req_response(response?, req_id, None))
        .map_err(|e| tracing::error!(req_id, error = %e, "answer serialize failed; dropping"))
        .ok()
}

/// Apply a `STOP` command: stop every stream with the message the terminal
/// sends for it. As in the terminal, it is not answered.
fn stop(state: &AppState) {
    if let Err(e) = state.client().stream().unsubscribe_all() {
        tracing::warn!(error = %e, "STOP failed");
    }
}

// ---------------------------------------------------------------------------
//  Pure command -> subscription planning (testable without a socket)
// ---------------------------------------------------------------------------

/// A client request, as [`read_request`] reads it.
#[derive(Debug, PartialEq)]
enum Request {
    /// `STOP`: stop every stream.
    Stop,
    /// Subscribe to the streams, or unsubscribe from them when `add` is
    /// false.
    Stream {
        req_id: i64,
        add: bool,
        subscriptions: Vec<Subscription>,
    },
}

/// Read a client message, as JSON or as a Python dict literal. The terminal's
/// reader takes both, and ThetaData's Python samples send `str(dict)`, with
/// single quotes and `True`.
fn read_message(text: &str) -> Result<sonic_rs::Value, sonic_rs::Error> {
    let read = |text: &str| {
        // Raw numbers keep each number as it was written, for `string` and
        // `int`.
        let mut json = sonic_rs::Deserializer::from_str(text).use_rawnumber();
        json.deserialize()
            .and_then(|message| json.end().map(|()| message))
    };
    read(text).or_else(|e| read(&python_dict_to_json(text)).map_err(|_| e))
}

/// `text`, a Python dict literal, with its strings and constants in JSON form.
fn python_dict_to_json(text: &str) -> String {
    let mut json = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                json.push('"');
                while let Some(s) = chars.next().filter(|s| *s != c) {
                    match s {
                        // Python escapes a single quote, which JSON does not.
                        '\\' => match chars.next() {
                            Some('\'') => json.push('\''),
                            escaped => json.extend(std::iter::once('\\').chain(escaped)),
                        },
                        '"' => json.push_str("\\\""),
                        _ => json.push(s),
                    }
                }
                json.push('"');
            }
            'N' => {
                json.push_str("null");
                chars.nth("one".len() - 1);
            }
            _ => json.push(c.to_ascii_lowercase()),
        }
    }
    json
}

/// Read a client's request, or return the `req_id` to answer it `ERROR`
/// with and the reason, for the log.
///
/// Every field the terminal reads is required, and each is read as the
/// terminal reads it (see [`string`], [`int`] and [`boolean`]). A request the
/// terminal cannot read is answered with its `id`, or with -1 before the
/// terminal has read it: the terminal reads `sec_type` first, then `msg_type`,
/// so that `STOP` needs no other field.
fn read_request(text: &str, strike_format: StrikeFormat) -> Result<Request, (i64, String)> {
    let request = read_message(text).map_err(|e| (-1, e.to_string()))?;
    let token = |field: &str| {
        request
            .get(field)
            .and_then(string)
            .map(|token| token.to_ascii_uppercase())
    };
    let sec_type = match request.get("sec_type") {
        Some(sec_type) => string(sec_type)
            .ok_or_else(|| (-1, "unreadable sec_type".to_string()))?
            .to_ascii_uppercase(),
        None => String::new(),
    };
    let msg_type = token("msg_type");
    let id = request.get("id").and_then(int);
    if msg_type.as_deref() == Some("STOP") {
        return Ok(Request::Stop);
    }
    let req_id = i64::from(id.ok_or_else(|| (-1, "no integer id".to_string()))?);
    let msg_type = msg_type.ok_or_else(|| (-1, "no msg_type".to_string()))?;
    let add = request
        .get("add")
        .and_then(boolean)
        .ok_or_else(|| (req_id, "no boolean add".to_string()))?;
    let req_type = token("req_type").unwrap_or_default();

    // The terminal's whole-market trade request is the `FULL_TRADES` stream.
    let req_type = if msg_type.contains("BULK") && req_type == "TRADE" {
        "FULL_TRADES"
    } else {
        &req_type
    };
    let no_contract = sonic_rs::Value::default();
    let contract = request.get("contract").unwrap_or(&no_contract);
    let subscriptions = command_subscriptions(req_type, &sec_type, contract, strike_format);
    Ok(Request::Stream {
        req_id,
        add,
        subscriptions: subscriptions.map_err(|reason| (req_id, reason))?,
    })
}

/// `value` read as the terminal reads a field as a string: a string as it
/// is, a number as it was written, a boolean as `true` or `false`, and an
/// array of one element as that element. The terminal refuses anything else:
/// `null`, an object or any other array.
fn string(value: &sonic_rs::Value) -> Option<String> {
    match value.get_type() {
        JsonType::String => value.as_str().map(str::to_owned),
        JsonType::Number => Some(value.as_raw_number()?.as_str().to_owned()),
        JsonType::Boolean => value.as_bool().map(|flag| flag.to_string()),
        JsonType::Array => string(only_element(value)?),
        JsonType::Null | JsonType::Object => None,
    }
}

/// `value` read as the terminal reads a field as an integer: a number's
/// integer part, wrapped into 32 bits as Java narrows it, a string that is a
/// decimal `int`, and an array of one element as that element.
fn int(value: &sonic_rs::Value) -> Option<i32> {
    match value.get_type() {
        JsonType::Number => java_int(value.as_raw_number()?.as_str()),
        JsonType::String => value.as_str()?.parse().ok(),
        JsonType::Array => int(only_element(value)?),
        JsonType::Null | JsonType::Boolean | JsonType::Object => None,
    }
}

/// `value` read as the terminal reads a field as a boolean: a boolean as it
/// is, a string `true` when it reads `true` in any case, any other string or
/// any number `false`, and an array of one element as that element.
fn boolean(value: &sonic_rs::Value) -> Option<bool> {
    match value.get_type() {
        JsonType::Boolean => value.as_bool(),
        JsonType::String => Some(value.as_str()?.eq_ignore_ascii_case("true")),
        JsonType::Number => Some(false),
        JsonType::Array => boolean(only_element(value)?),
        JsonType::Null | JsonType::Object => None,
    }
}

/// The element of an array of one.
fn only_element(value: &sonic_rs::Value) -> Option<&sonic_rs::Value> {
    match value.as_array()?.as_slice() {
        [element] => Some(element),
        _ => None,
    }
}

/// The JSON `number` as Java's `BigDecimal` narrows it to an `int`: its
/// integer part, wrapped into 32 bits. `None` when the exponent, or the scale
/// (the digits past the point less the exponent), is beyond an `int`, as Java
/// refuses it.
fn java_int(number: &str) -> Option<i32> {
    let (negative, number) = match number.strip_prefix('-') {
        Some(magnitude) => (true, magnitude),
        None => (false, number),
    };
    let (digits, exponent) = match number.split_once(['e', 'E']) {
        Some((digits, exponent)) => (digits, exponent.parse::<i32>().ok()?),
        None => (number, 0),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let scale = i32::try_from(i64::try_from(fraction.len()).ok()? - i64::from(exponent)).ok()?;
    // A positive scale drops that many digits, a negative one appends zeros.
    let kept = (whole.len() + fraction.len()).saturating_sub(usize::try_from(scale).unwrap_or(0));
    let zeros = u32::try_from(scale.saturating_neg()).unwrap_or(0);
    let magnitude = whole
        .bytes()
        .chain(fraction.bytes())
        .take(kept)
        .fold(0_u32, |value, digit| {
            value.wrapping_mul(10).wrapping_add(u32::from(digit - b'0'))
        })
        .wrapping_mul(10_u32.wrapping_pow(zeros));
    let value = if negative {
        magnitude.wrapping_neg()
    } else {
        magnitude
    };
    Some(value.cast_signed())
}

/// Translate a subscribe command's `req_type`, `sec_type` and `contract`
/// envelope into the streaming subscriptions it names.
///
/// `FULL_TRADES` / `FULL_OPEN_INTEREST` address a whole security type, so
/// their envelope carries no `contract` and none is read. Every other
/// `req_type` names one contract: an option's expiration, strike and right
/// are parsed into one contract per side. The symbol is checked where the
/// SDK subscribes it, which refuses one its wire cannot carry. A missing or
/// unknown `sec_type` is refused, as the terminal refuses it.
fn command_subscriptions(
    req_type: &str,
    sec_type: &str,
    contract_obj: &sonic_rs::Value,
    strike_format: StrikeFormat,
) -> Result<Vec<Subscription>, String> {
    if !matches!(sec_type, "STOCK" | "OPTION" | "INDEX") {
        return Err(format!(
            "unknown sec_type: '{sec_type}' (accepted: STOCK, OPTION, INDEX)"
        ));
    }
    if matches!(req_type, "FULL_TRADES" | "FULL_OPEN_INTEREST") {
        return subscription_plan(req_type, sec_type, &[]);
    }

    // Accept the v3 `"symbol"` key first, fall back to legacy `"root"`
    // so existing consumers keep working without an envelope rewrite.
    let symbol = contract_obj
        .get("symbol")
        .or_else(|| contract_obj.get("root"))
        .and_then(string)
        .unwrap_or_default();
    let contracts = if sec_type == "OPTION" {
        let exp = contract_obj
            .get("expiration")
            .and_then(int)
            .ok_or_else(|| "expiration must be an integer".to_string())?;
        // The canonical Gregorian validator gates the expiration before it
        // reaches `Contract::option_raw`, so this path accepts exactly the
        // dates the REST validators and `Contract::option` accept.
        if !is_valid_yyyymmdd(exp) {
            return Err(format!(
                "'exp' is not a valid YYYYMMDD calendar date (got {exp}; \
                 reject reason: month/day decomposition is not a real \
                 Gregorian day, e.g. Feb 30 or Apr 31)"
            ));
        }
        // `strike` encoding follows the server's `--strike-format`: the
        // terminal's 1/10-cent integer (`550000` for `$550.00`, used
        // verbatim; the default, matching the outbound WS frame) or a
        // dollar value (`550`, scaled to wire thousandths). Either way it
        // reaches `Contract::option_raw` in wire units.
        let strike = contract_obj.get("strike");
        let strike = match strike_format {
            StrikeFormat::Terminal => strike
                .and_then(int)
                .filter(|strike| *strike > 0)
                .ok_or_else(|| {
                    "'strike' must be a positive integer in 1/10 of a cent (e.g. 550000 for $550)"
                        .to_string()
                }),
            StrikeFormat::Dollars => {
                parse_strike_dollars(strike.and_then(string).and_then(|v| v.trim().parse().ok()))
            }
        }?;
        let sides = parse_right_sides(contract_obj.get("right").and_then(string).as_deref())?;
        // `Both` / `*` fans out into one contract per side, since the streaming
        // wire addresses single-side contracts only.
        sides
            .iter()
            .map(|&is_call| Contract::option_raw(&symbol, exp, is_call, strike))
            .collect()
    } else {
        vec![non_option_contract(sec_type, &symbol)]
    };

    subscription_plan(req_type, sec_type, &contracts)
}

/// `req_type` values accepted on the subscribe path, logged with a request
/// that names another.
const ACCEPTED_REQ_TYPES: &[&str] = &[
    "QUOTE",
    "TRADE",
    "OHLC",
    "OPEN_INTEREST",
    "MARKET_VALUE",
    "FULL_TRADES",
    "FULL_OPEN_INTEREST",
];

/// Parse the option `strike` field as a dollar value (a `$550.00` strike is
/// `550`, `$550.50` is `550.5`) and scale it to the streaming wire's 1/10-cent
/// integer (`550000` / `550500`). Selected by `--strike-format dollars` —
/// the SDK's convenience form.
///
/// Rejects missing / non-numeric values, non-finite or non-positive values,
/// a value below the smallest representable unit ($0.001, which would round
/// to a $0.00 strike), and any value that overflows `i32` after scaling.
fn parse_strike_dollars(raw: Option<f64>) -> Result<i32, String> {
    let dollars = raw.ok_or_else(|| {
        "'strike' must be a number in dollars (e.g. 550 or 550.5), got: <missing or non-numeric>"
            .to_string()
    })?;
    if !dollars.is_finite() || dollars <= 0.0 {
        return Err(format!(
            "'strike' must be a positive number in dollars (got {dollars})"
        ));
    }
    let scaled = (dollars * 1000.0).round();
    // A positive strike below half the smallest representable unit rounds to
    // zero thousandths. A zero strike is not a real instrument, so reject it
    // rather than silently collapse the contract to a $0.00 strike.
    if scaled < 1.0 {
        return Err(format!(
            "'strike' {dollars} is below the smallest representable strike ($0.001)"
        ));
    }
    if scaled > f64::from(i32::MAX) {
        return Err(format!(
            "'strike' {dollars} exceeds the representable range after fixed-point scaling"
        ));
    }
    // Reason: bounds checked above; positivity checked above.
    #[allow(clippy::cast_possible_truncation)]
    Ok(scaled as i32)
}

/// Parse the option `right` field into the contract sides to subscribe.
///
/// It reads the REST vocabulary: `call`, `put`, `both`, `C`, `P` or `*`, in
/// any case. The terminal takes everything but a leading upper-case `C` for
/// the put, so there `call` subscribes the put; that is not followed. `both`
/// and `*` are both sides; the streaming wire addresses single-side contracts
/// only, so they fan out into one dispatch per side.
fn parse_right_sides(raw: Option<&str>) -> Result<Vec<bool>, String> {
    let right = raw.unwrap_or_default();
    let parsed = thetadatadx::right::parse_right(right).map_err(|_| {
        format!("'right' must be call, put, both, C, P or * (case-insensitive), got '{right}'")
    })?;
    Ok(parsed
        .as_is_call()
        .map_or(vec![true, false], |call| vec![call]))
}

/// Resolve a client `sec_type` token, `STOCK`, `OPTION` or `INDEX`, to the
/// wire [`SecType`].
fn sec_type_from_str(sec_type: &str) -> SecType {
    match sec_type {
        "OPTION" => SecType::Option,
        "INDEX" => SecType::Index,
        _ => SecType::Stock,
    }
}

/// Build the per-contract contract for a non-option subscribe.
///
/// The streaming contract wire encoding carries a load-bearing sec_type: an
/// index addresses a different instrument map than a stock of the same
/// symbol. Branch on the client `sec_type` so an `INDEX` per-contract
/// subscribe is encoded as an index-typed contract instead of being
/// silently sent as a stock (wrong instrument, no ticks). Options are
/// handled upstream, and `STOCK` is a stock.
fn non_option_contract(sec_type: &str, symbol: &str) -> Contract {
    match sec_type {
        "INDEX" => Contract::index(symbol),
        _ => Contract::stock(symbol),
    }
}

/// Translate a validated subscribe command into the streaming subscriptions
/// to install (or remove).
///
/// - `QUOTE` / `TRADE` / `OPEN_INTEREST` / `MARKET_VALUE` map to one
///   per-contract subscription per contract side. `MARKET_VALUE` is the
///   calculated per-contract market-value feed and has no full-stream
///   form on the wire.
/// - `OHLC` maps to the per-contract Trade stream: the upstream sends its
///   OHLCVC bars on the trade subscription, so the bar feed flows once it
///   is installed. It is the same subscription `TRADE` installs, so
///   removing either removes both.
/// - `FULL_TRADES` / `FULL_OPEN_INTEREST` map to the security-type-wide
///   full stream.
/// - Anything else is an error listing the accepted vocabulary.
fn subscription_plan(
    req_type: &str,
    sec_type: &str,
    contracts: &[thetadatadx::fpss::protocol::Contract],
) -> Result<Vec<thetadatadx::fpss::protocol::Subscription>, String> {
    use thetadatadx::fpss::protocol::{FullSubscriptionKind, Subscription, SubscriptionKind};

    let per_contract = |kind: SubscriptionKind| {
        contracts
            .iter()
            .map(|contract| Subscription::Contract {
                contract: contract.clone(),
                kind,
            })
            .collect::<Vec<_>>()
    };

    let full = |kind: FullSubscriptionKind| {
        vec![Subscription::Full {
            sec_type: sec_type_from_str(sec_type),
            kind,
        }]
    };

    match req_type {
        "QUOTE" => Ok(per_contract(SubscriptionKind::Quote)),
        "TRADE" => Ok(per_contract(SubscriptionKind::Trade)),
        // The upstream sends OHLCVC bars on the trade subscription;
        // installing the Trade feed is what makes the OHLC events flow.
        "OHLC" => Ok(per_contract(SubscriptionKind::Trade)),
        "OPEN_INTEREST" => Ok(per_contract(SubscriptionKind::OpenInterest)),
        // Market value is a calculated per-contract feed with no
        // full-stream form on the wire (like `QUOTE`); there is no
        // `FULL_MARKET_VALUE` token, so a full market-value subscribe
        // falls through to the `unknown req_type` error below.
        "MARKET_VALUE" => Ok(per_contract(SubscriptionKind::MarketValue)),
        "FULL_TRADES" => Ok(full(FullSubscriptionKind::Trades)),
        // Open interest is an option-only concept; stocks and indices carry
        // none, so a security-type-wide open-interest stream over them would
        // never publish. Reject the pairing rather than acknowledge a feed
        // that can never deliver.
        "FULL_OPEN_INTEREST" if sec_type != "OPTION" => Err(format!(
            "'FULL_OPEN_INTEREST' is only available for sec_type 'OPTION', got: '{sec_type}'"
        )),
        "FULL_OPEN_INTEREST" => Ok(full(FullSubscriptionKind::OpenInterest)),
        other => Err(format!(
            "unknown req_type: '{other}' (accepted: {})",
            ACCEPTED_REQ_TYPES.join(", ")
        )),
    }
}

// ---------------------------------------------------------------------------
//  Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// ThetaData's Python samples send `str(dict)`.
    #[test]
    fn a_python_dict_reads_like_the_same_json() {
        for (python, json) in [
            (
                "{'msg_type': 'STREAM', 'sec_type': 'OPTION', 'req_type': 'TRADE', 'add': True, \
                 'id': 0, 'contract': {'root': 'SPXW', 'expiration': '20240315', \
                 'strike': '4800000', 'right': 'C'}}",
                r#"{"msg_type": "STREAM", "sec_type": "OPTION", "req_type": "TRADE", "add": true,
                    "id": 0, "contract": {"root": "SPXW", "expiration": "20240315",
                    "strike": "4800000", "right": "C"}}"#,
            ),
            // Python writes a string that holds a single quote in double
            // quotes, and one that holds both kinds with an escape.
            (
                r#"{'add': False, 'n': None, 'a': "O'X", 'b': 'say "T"', 'c': 'O\'X "T"', 'd': 'x\\'}"#,
                r#"{"add": false, "n": null, "a": "O'X", "b": "say \"T\"", "c": "O'X \"T\"", "d": "x\\"}"#,
            ),
        ] {
            let read = read_message(python).expect("the dict reads");
            assert_eq!(read, read_message(json).expect("the JSON reads"));
        }
        assert!(read_message("{'msg_type': 'STREAM'").is_err());
    }

    // -----------------------------------------------------------------------
    //  strike dollars -> wire thousandths (scaled, --strike-format dollars)
    // -----------------------------------------------------------------------

    #[test]
    fn strike_dollars_scales_to_wire_thousandths() {
        // $0.001 is the smallest representable strike: it maps to the
        // smallest nonzero thousandths value.
        assert_eq!(parse_strike_dollars(Some(0.001)).unwrap(), 1);
        // Ordinary strikes round-trip through the thousandths scaling.
        assert_eq!(parse_strike_dollars(Some(550.0)).unwrap(), 550_000);
        assert_eq!(parse_strike_dollars(Some(550.5)).unwrap(), 550_500);
        assert_eq!(parse_strike_dollars(Some(0.5)).unwrap(), 500);
    }

    #[test]
    fn strike_dollars_rejects_sub_smallest_unit_positive_value() {
        // 0.0004 dollars scales to 0.4 thousandths, which rounds to 0.
        // A 0-strike contract is not a real instrument, so the value
        // must be rejected rather than silently collapsed to zero.
        let err = parse_strike_dollars(Some(0.0004)).unwrap_err();
        assert!(
            err.contains("smallest representable strike"),
            "diagnostic must explain the sub-unit floor: {err}"
        );
        // The boundary: anything in (0, 0.0005) rounds to 0 and is
        // rejected; $0.0005 rounds up to the smallest valid unit.
        assert!(parse_strike_dollars(Some(0.0001)).is_err());
        assert!(parse_strike_dollars(Some(0.0005)).is_ok());
    }

    #[test]
    fn strike_dollars_rejects_non_positive_and_non_numeric() {
        assert!(parse_strike_dollars(Some(0.0)).is_err());
        assert!(parse_strike_dollars(Some(-1.0)).is_err());
        assert!(parse_strike_dollars(Some(f64::NAN)).is_err());
        assert!(parse_strike_dollars(None).is_err());
    }

    #[test]
    fn right_reads_the_rest_vocabulary() {
        for (raw, sides) in [
            (Some("C"), Some(vec![true])),
            (Some("call"), Some(vec![true])),
            (Some("c"), Some(vec![true])),
            (Some("P"), Some(vec![false])),
            (Some("PUT"), Some(vec![false])),
            (Some("Both"), Some(vec![true, false])),
            (Some("*"), Some(vec![true, false])),
            (Some("xyz"), None),
            (Some(""), None),
            (None, None),
        ] {
            assert_eq!(parse_right_sides(raw).ok(), sides, "{raw:?}");
        }
    }

    // -----------------------------------------------------------------------
    //  req_type -> subscription planning
    // -----------------------------------------------------------------------

    use thetadatadx::fpss::protocol::{
        Contract, FullSubscriptionKind, Subscription, SubscriptionKind,
    };

    fn stock_contracts() -> Vec<Contract> {
        vec![Contract::stock("AAPL")]
    }

    #[test]
    fn plan_maps_quote_trade_open_interest_per_contract() {
        for (req, kind) in [
            ("QUOTE", SubscriptionKind::Quote),
            ("TRADE", SubscriptionKind::Trade),
            ("OPEN_INTEREST", SubscriptionKind::OpenInterest),
        ] {
            let plan = subscription_plan(req, "STOCK", &stock_contracts()).unwrap();
            assert_eq!(plan.len(), 1, "{req}");
            assert!(
                matches!(&plan[0], Subscription::Contract { kind: k, .. } if *k == kind),
                "{req} maps to {kind:?}"
            );
        }
    }

    /// `req_type=MARKET_VALUE` is accepted and installs the per-contract
    /// market-value subscription. It is a first-class per-contract stream,
    /// not an `unknown req_type` ERROR.
    #[test]
    fn plan_maps_market_value_per_contract() {
        let plan = subscription_plan("MARKET_VALUE", "OPTION", &stock_contracts()).unwrap();
        assert_eq!(plan.len(), 1);
        assert!(matches!(
            &plan[0],
            Subscription::Contract {
                kind: SubscriptionKind::MarketValue,
                ..
            }
        ));
        assert!(
            ACCEPTED_REQ_TYPES.contains(&"MARKET_VALUE"),
            "MARKET_VALUE must be advertised in the accepted vocabulary"
        );
    }

    /// Market value has no full-stream form on the wire, so there is no
    /// `FULL_MARKET_VALUE` token: a full market-value subscribe is
    /// rejected with the accepted-vocabulary diagnostic, mirroring the
    /// other per-contract-only kinds.
    #[test]
    fn plan_rejects_full_market_value() {
        let err = subscription_plan("FULL_MARKET_VALUE", "OPTION", &[]).unwrap_err();
        assert!(
            err.contains("'FULL_MARKET_VALUE'"),
            "echoes the value: {err}"
        );
    }

    /// The upstream sends OHLCVC bars on the trade subscription:
    /// `req_type=OHLC` installs the per-contract Trade subscription so the
    /// bar feed flows.
    #[test]
    fn plan_maps_ohlc_to_trade_subscription() {
        let plan = subscription_plan("OHLC", "STOCK", &stock_contracts()).unwrap();
        assert_eq!(plan.len(), 1);
        assert!(matches!(
            &plan[0],
            Subscription::Contract {
                kind: SubscriptionKind::Trade,
                ..
            }
        ));
    }

    /// The documented full-stream envelope carries no `contract`: it plans
    /// the security-type-wide stream instead of failing the per-contract
    /// option checks, which a full stream never reads.
    #[test]
    fn full_streams_need_no_contract() {
        let no_contract = sonic_rs::Value::default();
        for (req_type, sec_type, expected) in [
            (
                "FULL_TRADES",
                "STOCK",
                (SecType::Stock, FullSubscriptionKind::Trades),
            ),
            (
                "FULL_TRADES",
                "OPTION",
                (SecType::Option, FullSubscriptionKind::Trades),
            ),
            (
                "FULL_OPEN_INTEREST",
                "OPTION",
                (SecType::Option, FullSubscriptionKind::OpenInterest),
            ),
        ] {
            let plan =
                command_subscriptions(req_type, sec_type, &no_contract, StrikeFormat::Terminal);
            assert_eq!(
                plan,
                Ok(vec![Subscription::Full {
                    sec_type: expected.0,
                    kind: expected.1,
                }]),
                "{req_type} {sec_type}"
            );
        }
    }

    /// Open interest is option-only; a security-type-wide open-interest
    /// stream over stocks or indices is rejected rather than acknowledged.
    #[test]
    fn plan_rejects_full_open_interest_for_non_option() {
        for sec_type in ["STOCK", "INDEX"] {
            let err = subscription_plan("FULL_OPEN_INTEREST", sec_type, &[]).unwrap_err();
            assert!(
                err.contains("OPTION"),
                "names the only valid sec_type: {err}"
            );
            assert!(
                err.contains(sec_type),
                "echoes the rejected sec_type: {err}"
            );
        }
    }

    /// `right=Both` produces two contracts; the plan installs one
    /// subscription per side.
    #[test]
    fn plan_fans_out_both_sides_for_options() {
        let sides = parse_right_sides(Some("Both")).unwrap();
        let contracts: Vec<Contract> = sides
            .iter()
            .map(|&is_call| Contract::option_raw("SPY", 20260620, is_call, 550_000))
            .collect();
        let plan = subscription_plan("QUOTE", "OPTION", &contracts).unwrap();
        assert_eq!(plan.len(), 2, "one subscription per option side");
        let kinds_ok = plan.iter().all(|sub| {
            matches!(
                sub,
                Subscription::Contract {
                    kind: SubscriptionKind::Quote,
                    ..
                }
            )
        });
        assert!(kinds_ok, "both sides subscribe the same tick kind");
    }

    /// A per-contract `sec_type=INDEX` subscribe builds an index-typed
    /// contract, not a stock. The streaming contract wire encoding carries the
    /// sec_type, so a stock-typed contract for an index symbol addresses
    /// the wrong instrument and yields no ticks.
    #[test]
    fn non_option_index_builds_index_contract() {
        let c = non_option_contract("INDEX", "VIX");
        assert_eq!(c.sec_type, SecType::Index, "INDEX must map to index");
        assert_eq!(&*c.symbol, "VIX");
    }

    /// A `STOCK` subscribe builds a stock contract.
    #[test]
    fn non_option_stock_builds_stock_contract() {
        let c = non_option_contract("STOCK", "AAPL");
        assert_eq!(c.sec_type, SecType::Stock, "STOCK must map to stock");
        assert_eq!(&*c.symbol, "AAPL");
    }

    /// Unknown `req_type` values return ERROR with the accepted set —
    /// the silent-OK-without-subscribing behavior is gone.
    #[test]
    fn plan_rejects_unknown_req_type_with_accepted_list() {
        let err = subscription_plan("OHLCVC", "STOCK", &stock_contracts()).unwrap_err();
        assert!(err.contains("'OHLCVC'"), "echoes the value: {err}");
        for accepted in ACCEPTED_REQ_TYPES {
            assert!(err.contains(accepted), "lists {accepted}: {err}");
        }
    }

    // -----------------------------------------------------------------------
    //  C1 — WS text frame cap
    // -----------------------------------------------------------------------

    // -----------------------------------------------------------------------
    //  REQ_RESPONSE stream-verification values
    // -----------------------------------------------------------------------

    /// A request is read field by field as the terminal reads it: every
    /// field it reads is required, and a request it refuses is answered with
    /// its `id`, or with -1 when it has none or the terminal has not read it
    /// yet. `STOP` needs nothing else. A field is read as the terminal's JSON library reads it: an array of one
    /// element as that element, a string as a number or a boolean, any number
    /// as `false`, and a number as Java narrows it to an `int`.
    #[test]
    fn requests_are_read_as_the_terminal_reads_them() {
        let stream = |req_id, add, subscriptions| {
            Ok(Request::Stream {
                req_id,
                add,
                subscriptions,
            })
        };
        let quote = |contract| {
            vec![Subscription::Contract {
                contract,
                kind: SubscriptionKind::Quote,
            }]
        };
        let cases = [
            (r#"{"msg_type":"STREAM""#, Err(-1)),
            (r#"["STREAM"]"#, Err(-1)),
            (
                r#"{"sec_type":"STOCK","req_type":"QUOTE","add":true,"id":4,"contract":{"root":"AAPL"}}"#,
                Err(-1),
            ),
            (
                r#"{"msg_type":"STREAM","sec_type":"STOCK","req_type":"QUOTE","add":true,"contract":{"root":"AAPL"}}"#,
                Err(-1),
            ),
            (
                r#"{"msg_type":"STREAM","sec_type":"STOCK","req_type":"QUOTE","id":4,"contract":{"root":"AAPL"}}"#,
                Err(4),
            ),
            (
                r#"{"msg_type":"STREAM","req_type":"QUOTE","add":true,"id":4,"contract":{"root":"AAPL"}}"#,
                Err(4),
            ),
            (
                r#"{"msg_type":"STREAM","sec_type":"BOND","req_type":"QUOTE","add":true,"id":4,"contract":{"root":"AAPL"}}"#,
                Err(4),
            ),
            (
                r#"{"msg_type":"STREAM","sec_type":"STOCK","req_type":"QUOTE","add":true,"id":4,"contract":{"root":"AAPL"}}"#,
                stream(4, true, quote(Contract::stock("AAPL"))),
            ),
            (
                r#"{"msg_type":"STREAM_BULK","sec_type":"OPTION","req_type":"TRADE","add":false,"id":5}"#,
                stream(
                    5,
                    false,
                    vec![Subscription::Full {
                        sec_type: SecType::Option,
                        kind: FullSubscriptionKind::Trades,
                    }],
                ),
            ),
            (
                r#"{"msg_type":["STREAM"],"sec_type":["stock"],"req_type":["quote"],"add":"TRUE","id":"4","contract":{"root":["AAPL"]}}"#,
                stream(4, true, quote(Contract::stock("AAPL"))),
            ),
            (
                r#"{"msg_type":"STREAM","sec_type":"STOCK","req_type":"QUOTE","add":1,"id":[4],"contract":{"root":"AAPL"}}"#,
                stream(4, false, quote(Contract::stock("AAPL"))),
            ),
            (
                r#"{"msg_type":"STREAM","sec_type":"OPTION","req_type":"QUOTE","add":true,"id":4,"contract":{"root":"SPY","expiration":"20261218","strike":4295537296.9,"right":["C"]}}"#,
                stream(
                    4,
                    true,
                    quote(Contract::option_raw("SPY", 20_261_218, true, 570_000)),
                ),
            ),
            (r#"{"msg_type":"STREAM","id":7.9}"#, Err(7)),
            (r#"{"msg_type":"STREAM","id":-7.9}"#, Err(-7)),
            (r#"{"msg_type":"STREAM","id":4294967303}"#, Err(7)),
            (r#"{"msg_type":"STREAM","id":-4294967303}"#, Err(-7)),
            (
                r#"{"msg_type":"STREAM","id":2147483648}"#,
                Err(-2_147_483_648),
            ),
            (r#"{"msg_type":"STREAM","id":0.7E+1}"#, Err(7)),
            (r#"{"msg_type":"STREAM","id":70e-1}"#, Err(7)),
            (r#"{"msg_type":"STREAM","id":1e10}"#, Err(1_410_065_408)),
            (r#"{"msg_type":"STREAM","id":1e2147483648}"#, Err(-1)),
            (r#"{"msg_type":"STREAM","id":1.5e-2147483647}"#, Err(-1)),
            (r#"{"msg_type":"STREAM","id":"7.0"}"#, Err(-1)),
            (r#"{"msg_type":"STOP"}"#, Ok(Request::Stop)),
            (r#"{"msg_type":"stop","id":2}"#, Ok(Request::Stop)),
            (r#"{"msg_type":["stop"]}"#, Ok(Request::Stop)),
            (r#"{"msg_type":"STOP","sec_type":null}"#, Err(-1)),
        ];
        for (json, expected) in cases {
            assert_eq!(
                read_request(json, StrikeFormat::Terminal).map_err(|(req_id, _)| req_id),
                expected,
                "{json}"
            );
        }
    }

    /// A request is answered with the streaming server's answers
    /// to its subscriptions: `SUBSCRIBED` when it took them all, the first
    /// refusal otherwise, and nothing when, with no refusal, one went
    /// unanswered.
    #[tokio::test]
    async fn a_request_is_answered_as_the_server_answered_it() {
        use StreamResponseType::{Error, InvalidPerms, MaxStreamsReached, Subscribed};
        let message = |response: &str| {
            Some(format!(
                r#"{{"header":{{"type":"REQ_RESPONSE","status":"CONNECTED","response":"{response}","req_id":9}}}}"#
            ))
        };
        let cases = [
            (vec![Some(Subscribed)], message("SUBSCRIBED")),
            (
                vec![Some(MaxStreamsReached)],
                message("MAX_STREAMS_REACHED"),
            ),
            (vec![None], None),
            (
                vec![Some(Subscribed), Some(InvalidPerms)],
                message("INVALID_PERMS"),
            ),
            (vec![Some(Error), Some(InvalidPerms)], message("ERROR")),
            (vec![None, Some(Error)], message("ERROR")),
            (vec![Some(Subscribed), None], None),
        ];
        for (answers, expected) in cases {
            let answered = answers
                .iter()
                .map(|server_answer| {
                    let (sender, receiver) = oneshot::channel();
                    // An answer the server never gave closes the channel.
                    if let Some(server_answer) = server_answer {
                        sender.send(*server_answer).unwrap();
                    }
                    receiver
                })
                .collect();
            assert_eq!(answer(9, answered).await, expected, "{answers:?}");
        }
    }

    #[test]
    fn ws_text_cap_is_tight() {
        // Sanity: the cap must be exactly 4 KiB. Hard number instead of
        // a self-referential assertion so a future typo in the constant
        // trips this test. A larger value would re-open the 2 GB text
        // frame OOM vector this cap was introduced to close.
        assert_eq!(WS_MAX_TEXT_BYTES, 4 * 1024);
    }
}
