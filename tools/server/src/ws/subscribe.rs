//! Subscribe / unsubscribe request handling from WebSocket clients.

use axum::extract::ws::WebSocket;
use sonic_rs::prelude::*;

use thetadatadx::SecType;
use thetadatadx::fpss::protocol::{Contract, Subscription};
use thetadatadx::time::is_valid_yyyymmdd;

use crate::state::{AppState, StrikeFormat};

use super::session::send_response;

/// Max accepted payload size for a single client `Message::Text` frame.
///
/// A legitimate subscribe / stop envelope is <200 bytes; 4 KiB leaves
/// comfortable headroom for long ticker lists or extra fields while
/// rejecting a multi-megabyte JSON bomb before `sonic_rs::from_str`
/// touches the bytes.
pub(super) const WS_MAX_TEXT_BYTES: usize = 4 * 1024;

/// Stream-request acknowledgement value carried in the `REQ_RESPONSE`
/// header's `response` field.
///
/// The strings match ThetaData's stream-request verification vocabulary
/// so a client written against the Terminal WebSocket contract reads the
/// acknowledgement directly:
///
/// - `SUBSCRIBED` — the request was accepted. ThetaData documents one
///   success token; it covers add, remove, and stop acknowledgements,
///   since the protocol defines no distinct value for a removal.
/// - `ERROR` — the request was rejected (bad envelope, streaming not
///   started, or an upstream failure).
///
/// ThetaData also documents `MAX_STREAMS_REACHED` and `INVALID_PERMS`,
/// but the upstream FPSS error type does not carry enough to tell those
/// apart from a generic failure, so both currently fall through to
/// `Error` with a descriptive message. The more specific values belong
/// here once the error type surfaces the category.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReqResponse {
    Subscribed,
    Error,
}

impl ReqResponse {
    /// The exact wire string ThetaData clients match on.
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            ReqResponse::Subscribed => "SUBSCRIBED",
            ReqResponse::Error => "ERROR",
        }
    }
}

/// Build the `REQ_RESPONSE` acknowledgement envelope. Pure: it allocates
/// only the JSON value, so the exact wire shape — including the
/// `response` token and an optional `error` diagnostic — is testable
/// without a live socket. `error` is omitted entirely on a success ack.
///
/// `status` is the live terminal->FPSS connectivity (`CONNECTED` /
/// `DISCONNECTED`), which the terminal stamps into every message header.
pub(super) fn build_req_response(
    response: ReqResponse,
    req_id: i64,
    error: Option<&str>,
    status: &str,
) -> sonic_rs::Value {
    match error {
        Some(msg) => sonic_rs::json!({
            "header": {
                "type": "REQ_RESPONSE",
                "status": status,
                "response": response.as_str(),
                "req_id": req_id,
                "error": msg,
            }
        }),
        None => sonic_rs::json!({
            "header": {
                "type": "REQ_RESPONSE",
                "status": status,
                "response": response.as_str(),
                "req_id": req_id,
            }
        }),
    }
}

/// Read a client message, as JSON or as a Python dict literal. The terminal's
/// reader takes both, and ThetaData's Python samples send `str(dict)`, with
/// single quotes and `True`.
fn read_message(text: &str) -> Option<sonic_rs::Value> {
    sonic_rs::from_str(text)
        .or_else(|_| sonic_rs::from_str(&python_dict_to_json(text)))
        .ok()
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

/// Parse and handle a client subscription command.
pub(super) async fn handle_client_message(state: &AppState, text: &str, socket: &mut WebSocket) {
    // Reject oversize Text frames BEFORE handing bytes to the JSON parser.
    // Without this, a 2 GB subscribe envelope would stream into
    // `sonic_rs::from_str` and could OOM the process long before
    // validation kicked in. 4 KiB is strictly above any legitimate
    // subscribe envelope emitted by the Python SDK / terminal clients
    // (observed ~120-200 bytes).
    if text.len() > WS_MAX_TEXT_BYTES {
        tracing::warn!(
            bytes = text.len(),
            limit = WS_MAX_TEXT_BYTES,
            "WS client Text frame exceeds cap; rejecting"
        );
        let err_msg = format!(
            "text frame exceeds maximum of {WS_MAX_TEXT_BYTES} bytes (got {})",
            text.len()
        );
        let resp = build_req_response(
            ReqResponse::Error,
            0,
            Some(err_msg.as_str()),
            state.fpss_status(),
        );
        send_response(socket, &resp, "oversize_text_reply").await;
        return;
    }

    let obj = match read_message(text) {
        Some(v) => v,
        None => {
            tracing::warn!("invalid WebSocket JSON: {}", text);
            let resp = build_req_response(ReqResponse::Error, 0, None, state.fpss_status());
            send_response(socket, &resp, "invalid_json_reply").await;
            return;
        }
    };

    let null_val = sonic_rs::Value::default();
    let msg_type_val = obj.get("msg_type").unwrap_or(&null_val);
    let msg_type = msg_type_val.as_str().unwrap_or("").to_uppercase();

    let id_val = obj.get("id").unwrap_or(&null_val);
    let req_id = id_val.as_i64().unwrap_or(0);

    if msg_type == "STOP" {
        tracing::info!("WebSocket client requested STOP");
        let resp = build_stop_response(state, req_id);
        send_response(socket, &resp, "stop_reply").await;
        return;
    }

    let add_val = obj.get("add").unwrap_or(&null_val);
    let is_add = add_val.as_bool().unwrap_or(true);

    let sec_type_val = obj.get("sec_type").unwrap_or(&null_val);
    let sec_type = sec_type_val.as_str().unwrap_or("").to_uppercase();

    let req_type_val = obj.get("req_type").unwrap_or(&null_val);
    let req_type = req_type_val.as_str().unwrap_or("").to_uppercase();

    // Bulk (full security-type-wide trade stream). The terminal triggers
    // it when `msg_type` CONTAINS "BULK" with `req_type=TRADE`
    // (`WSEvents.onWebSocketText`: `msg_type.toUpperCase().contains("BULK")`
    // gated on `req == ReqType.TRADE`), routing to
    // `requestFullTradeWS(sec, id, !isAdd)`. A bulk command addresses a
    // whole security type, not a single contract, so it is handled before
    // the per-contract `contract` envelope is read. Our SDK's documented
    // `req_type=FULL_TRADES` token maps to the same full-trade stream and
    // is accepted below, also without a `contract`; this branch adds the
    // terminal's substring shape so a terminal WS client repoints
    // unchanged.
    if msg_type.contains("BULK") && req_type == "TRADE" {
        let resp = apply_bulk_trade(state, &sec_type, is_add, req_id);
        send_response(socket, &resp, "bulk_trade_reply").await;
        return;
    }

    let contract_obj = obj.get("contract").unwrap_or(&null_val);
    let subscriptions = match command_subscriptions(
        &req_type,
        &sec_type,
        contract_obj,
        state.strike_format(),
    ) {
        Ok(subs) => subs,
        Err(err_msg) => {
            tracing::warn!(req_type = %req_type, error = %err_msg, "WS subscribe: command rejected");
            let resp = build_req_response(
                ReqResponse::Error,
                req_id,
                Some(err_msg.as_str()),
                state.fpss_status(),
            );
            send_response(socket, &resp, "bad_request_reply").await;
            return;
        }
    };

    tracing::info!(
        msg_type = %msg_type,
        req_id = req_id,
        add = is_add,
        subscriptions = ?subscriptions,
        "WebSocket subscription command"
    );

    let stream = state.client().stream();
    if stream.is_streaming() {
        let result = if is_add {
            stream.subscribe_many(subscriptions)
        } else {
            stream.unsubscribe_many(subscriptions)
        };

        let resp = match result {
            // Both add and remove acknowledge with the single documented
            // success token; the protocol defines no removal-specific value.
            Ok(()) => {
                build_req_response(ReqResponse::Subscribed, req_id, None, state.fpss_status())
            }
            Err(e) => {
                tracing::warn!(error = %e, "FPSS subscription failed");
                let err_msg = e.to_string();
                // The FPSS error category does not distinguish a max-streams
                // or permission rejection from a generic failure, so every
                // upstream error maps to the generic token. The enum carries
                // the more specific values for the day the error type does.
                build_req_response(
                    ReqResponse::Error,
                    req_id,
                    Some(err_msg.as_str()),
                    state.fpss_status(),
                )
            }
        };
        send_response(socket, &resp, "subscription_reply").await;
    } else {
        // Streaming is not running, so the command cannot be honored.
        // Acknowledging it as a success would be a false positive: the
        // client believes it is subscribed while no feed is installed.
        tracing::warn!("FPSS streaming not started, subscription command rejected");
        let resp = build_req_response(
            ReqResponse::Error,
            req_id,
            Some("streaming is not started; no subscription was installed"),
            state.fpss_status(),
        );
        send_response(socket, &resp, "streaming_off_reply").await;
    }
}

/// Apply a `STOP` command: remove every active stream on the live
/// session and acknowledge only when the removal actually applied.
///
/// `STOP` is a removal, not a status query, so it must change session
/// state to be a success. Acknowledging `SUBSCRIBED` without removing
/// anything is a false positive in two cases: when streaming was never
/// started (there is no session to stop), and when an upstream
/// unsubscribe fails midway. Both surface as `ERROR` with a diagnostic
/// so the client can tell "your streams are gone" from "nothing
/// happened". The single documented success token acknowledges the
/// applied removal, since the protocol defines no removal-specific value.
fn build_stop_response(state: &AppState, req_id: i64) -> sonic_rs::Value {
    use thetadatadx::fpss::protocol::{FullSubscriptionKind, Subscription, SubscriptionKind};

    let stream = state.client().stream();
    if !stream.is_streaming() {
        tracing::warn!("FPSS streaming not started; STOP removed nothing");
        return build_req_response(
            ReqResponse::Error,
            req_id,
            Some("streaming is not started; no stream was stopped"),
            state.fpss_status(),
        );
    }

    // Snapshot the live subscription set, then remove each one. A read
    // failure here means the session went away between the check above
    // and the snapshot — report it rather than claim a clean stop.
    let per_contract = match stream.active_subscriptions() {
        Ok(subs) => subs,
        Err(e) => {
            tracing::warn!(error = %e, "STOP: could not read active subscriptions");
            let msg = e.to_string();
            return build_req_response(
                ReqResponse::Error,
                req_id,
                Some(msg.as_str()),
                state.fpss_status(),
            );
        }
    };
    let full = match stream.active_full_subscriptions() {
        Ok(subs) => subs,
        Err(e) => {
            tracing::warn!(error = %e, "STOP: could not read active full subscriptions");
            let msg = e.to_string();
            return build_req_response(
                ReqResponse::Error,
                req_id,
                Some(msg.as_str()),
                state.fpss_status(),
            );
        }
    };

    let removals = per_contract
        .into_iter()
        .map(|(kind, contract)| Subscription::Contract { contract, kind })
        .chain(full.into_iter().filter_map(|(kind, sec_type)| {
            // Only Trade / OpenInterest have a full-stream form; a full
            // snapshot never carries a per-contract-only kind, so any
            // other kind has no full-stream removal to issue and is
            // dropped rather than mapped to a bogus subscription.
            let kind = match kind {
                SubscriptionKind::Trade => FullSubscriptionKind::Trades,
                SubscriptionKind::OpenInterest => FullSubscriptionKind::OpenInterest,
                _ => return None,
            };
            Some(Subscription::Full { sec_type, kind })
        }))
        .collect::<Vec<_>>();

    match stream.unsubscribe_many(removals) {
        Ok(()) => build_req_response(ReqResponse::Subscribed, req_id, None, state.fpss_status()),
        Err(e) => {
            tracing::warn!(error = %e, "STOP: unsubscribe failed");
            let msg = e.to_string();
            build_req_response(
                ReqResponse::Error,
                req_id,
                Some(msg.as_str()),
                state.fpss_status(),
            )
        }
    }
}

/// Apply a bulk (full security-type-wide) trade subscribe / unsubscribe and
/// build the `REQ_RESPONSE` acknowledgement.
///
/// Mirrors the terminal's `requestFullTradeWS(sec, id, !isAdd)`: a single
/// full-trade stream scoped to the resolved security type, added when
/// `add` is true and removed otherwise. Like every other subscribe, it can
/// only be honored on a live stream; a command arriving before streaming
/// has started installs nothing and is rejected with `ERROR` rather than a
/// false-positive `SUBSCRIBED`.
fn apply_bulk_trade(
    state: &AppState,
    sec_type: &str,
    is_add: bool,
    req_id: i64,
) -> sonic_rs::Value {
    use thetadatadx::fpss::protocol::{FullSubscriptionKind, Subscription};

    let subscriptions = vec![Subscription::Full {
        sec_type: sec_type_from_str(sec_type),
        kind: FullSubscriptionKind::Trades,
    }];

    let stream = state.client().stream();
    if !stream.is_streaming() {
        tracing::warn!("FPSS streaming not started; bulk trade command rejected");
        return build_req_response(
            ReqResponse::Error,
            req_id,
            Some("streaming is not started; no subscription was installed"),
            state.fpss_status(),
        );
    }

    let result = if is_add {
        stream.subscribe_many(subscriptions)
    } else {
        stream.unsubscribe_many(subscriptions)
    };
    match result {
        Ok(()) => build_req_response(ReqResponse::Subscribed, req_id, None, state.fpss_status()),
        Err(e) => {
            tracing::warn!(error = %e, "bulk trade subscription failed");
            let err_msg = e.to_string();
            build_req_response(
                ReqResponse::Error,
                req_id,
                Some(err_msg.as_str()),
                state.fpss_status(),
            )
        }
    }
}

// ---------------------------------------------------------------------------
//  Pure command -> subscription planning (testable without a socket)
// ---------------------------------------------------------------------------

/// Translate a subscribe command's `req_type`, `sec_type` and `contract`
/// envelope into the FPSS subscriptions it names.
///
/// `FULL_TRADES` / `FULL_OPEN_INTEREST` address a whole security type, so
/// their envelope carries no `contract` and none is read. Every other
/// `req_type` names one contract: an option's expiration, strike and right
/// are parsed into one contract per side. The symbol is checked where the
/// SDK subscribes it, which refuses one its wire cannot carry.
fn command_subscriptions(
    req_type: &str,
    sec_type: &str,
    contract_obj: &sonic_rs::Value,
    strike_format: StrikeFormat,
) -> Result<Vec<Subscription>, String> {
    if matches!(req_type, "FULL_TRADES" | "FULL_OPEN_INTEREST") {
        return subscription_plan(req_type, sec_type, &[]);
    }

    // Accept the v3 `"symbol"` key first, fall back to legacy `"root"`
    // so existing consumers keep working without an envelope rewrite.
    let symbol = contract_obj
        .get("symbol")
        .or_else(|| contract_obj.get("root"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let contracts = if sec_type == "OPTION" {
        // `expiration` and `strike` may be numbers or text that holds one:
        // the terminal reads both, and ThetaData's samples send text.
        // Externally-sourced values are parsed fallibly, never narrowed
        // with `as`: a wrapped value would address a garbage contract
        // instead of surfacing the bad request.
        let exp_i64 = contract_obj
            .get("expiration")
            .and_then(|v| v.as_i64().or_else(|| v.as_str()?.trim().parse().ok()))
            .ok_or_else(|| "expiration must be an integer".to_string())?;
        let exp = i32::try_from(exp_i64)
            .map_err(|_| format!("expiration {exp_i64} exceeds i32 range"))?;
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
        let raw_strike = contract_obj
            .get("strike")
            .and_then(|v| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()));
        let strike = match strike_format {
            StrikeFormat::Terminal => parse_strike_thousandths(raw_strike),
            StrikeFormat::Dollars => parse_strike_dollars(raw_strike),
        }?;
        let sides = parse_right_sides(
            contract_obj
                .get("right")
                .and_then(|v| v.as_str())
                .map(str::trim),
        )?;
        // `Both` / `*` fans out into one contract per side, since the FPSS
        // wire addresses single-side contracts only.
        sides
            .iter()
            .map(|&is_call| Contract::option_raw(symbol, exp, is_call, strike))
            .collect()
    } else {
        vec![non_option_contract(sec_type, symbol)]
    };

    subscription_plan(req_type, sec_type, &contracts)
}

/// `req_type` values accepted on the subscribe path. Echoed in the ERROR
/// diagnostic for unknown values so clients can discover the vocabulary
/// without consulting the docs.
const ACCEPTED_REQ_TYPES: &[&str] = &[
    "QUOTE",
    "TRADE",
    "OHLC",
    "OPEN_INTEREST",
    "MARKET_VALUE",
    "FULL_TRADES",
    "FULL_OPEN_INTEREST",
];

/// Parse the option `strike` field — the terminal's streaming-wire
/// integer in 1/10 of a cent (a `$550.00` strike is `550000`) — into the
/// FPSS wire's fixed-point thousandths integer.
///
/// The value arrives already in wire units, so it is used verbatim with
/// no scaling. Rejects missing / non-numeric values, non-finite or
/// non-positive values, a fractional (non-integer) value, and any value
/// above `i32::MAX`.
fn parse_strike_thousandths(raw: Option<f64>) -> Result<i32, String> {
    let strike = raw.ok_or_else(|| {
        "'strike' must be an integer in 1/10 of a cent (e.g. 550000 for $550), got: <missing or non-numeric>"
            .to_string()
    })?;
    if !strike.is_finite() || strike <= 0.0 {
        return Err(format!(
            "'strike' must be a positive integer in 1/10 of a cent (got {strike})"
        ));
    }
    if strike.fract() != 0.0 {
        return Err(format!(
            "'strike' must be a whole integer in 1/10 of a cent, not fractional (got {strike})"
        ));
    }
    if strike > f64::from(i32::MAX) {
        return Err(format!("'strike' {strike} exceeds the representable range"));
    }
    // Reason: bounds checked above; positivity and integrality checked above.
    #[allow(clippy::cast_possible_truncation)]
    Ok(strike as i32)
}

/// Parse the option `strike` field as a dollar value (a `$550.00` strike is
/// `550`, `$550.50` is `550.5`) and scale it to the FPSS wire's 1/10-cent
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
/// Routes through the same `thetadatadx::right::parse_right` parser the REST
/// validators use, so the two surfaces accept one vocabulary:
/// `call` / `put` / `both` / `C` / `P` / `*`, case-insensitive. `Both`
/// (and `*`) yields both sides — the FPSS wire addresses single-side
/// contracts only, so the wildcard fans out into one dispatch per side.
fn parse_right_sides(raw: Option<&str>) -> Result<Vec<bool>, String> {
    let raw = raw.ok_or_else(|| {
        "'right' must be one of: 'call', 'put', 'both', 'C', 'P', '*' (case-insensitive), got: <missing>".to_string()
    })?;
    let parsed = thetadatadx::right::parse_right(raw).map_err(|_| {
        format!(
            "'right' must be one of: 'call', 'put', 'both', 'C', 'P', '*' (case-insensitive), got: '{raw}'"
        )
    })?;
    Ok(match parsed.as_is_call() {
        Some(is_call) => vec![is_call],
        // `Both` has no single FPSS side; subscribe the call AND the put.
        None => vec![true, false],
    })
}

/// Resolve a client `sec_type` token to the wire [`SecType`]. Unknown
/// values default to `Stock`, matching the wire default for a root with no
/// security type. Options are addressed by the same `"OPTION"` token used on
/// the per-contract path.
fn sec_type_from_str(sec_type: &str) -> SecType {
    match sec_type {
        "OPTION" => SecType::Option,
        "INDEX" => SecType::Index,
        _ => SecType::Stock,
    }
}

/// Build the per-contract contract for a non-option subscribe.
///
/// The FPSS contract wire encoding carries a load-bearing sec_type: an
/// index addresses a different instrument map than a stock of the same
/// symbol. Branch on the client `sec_type` so an `INDEX` per-contract
/// subscribe is encoded as an index-typed contract instead of being
/// silently sent as a stock (wrong instrument, no ticks). Options are
/// handled upstream; any other value defaults to stock, matching the
/// wire default for a root with no security type.
fn non_option_contract(sec_type: &str, symbol: &str) -> Contract {
    match sec_type {
        "INDEX" => Contract::index(symbol),
        _ => Contract::stock(symbol),
    }
}

/// Translate a validated subscribe command into the FPSS subscriptions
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
        assert!(read_message("{'msg_type': 'STREAM'").is_none());
    }

    /// The option contract as ThetaData's samples send it, every value text.
    #[test]
    fn an_option_contract_sent_as_text_subscribes() {
        let message = read_message(
            "{'contract': {'root': 'SPXW', 'expiration': '20240315', \
             'strike': '4800000', 'right': 'C'}}",
        )
        .expect("the dict reads");
        let plan = |strike_format| {
            command_subscriptions(
                "TRADE",
                "OPTION",
                message.get("contract").expect("a contract"),
                strike_format,
            )
        };
        assert_eq!(
            plan(StrikeFormat::Terminal),
            Ok(vec![
                Contract::option_raw("SPXW", 20_240_315, true, 4_800_000).trade()
            ])
        );
    }

    // -----------------------------------------------------------------------
    //  strike 1/10-cent integer -> wire thousandths (verbatim)
    // -----------------------------------------------------------------------

    #[test]
    fn strike_accepts_wire_integer_values_verbatim() {
        // The wire value is already in 1/10-cent units: a `$550` strike is
        // `550000`, a `$140` strike is `140000`, each used verbatim.
        assert_eq!(parse_strike_thousandths(Some(550_000.0)).unwrap(), 550_000);
        assert_eq!(parse_strike_thousandths(Some(140_000.0)).unwrap(), 140_000);
        // The smallest valid strike is a single 1/10-cent unit.
        assert_eq!(parse_strike_thousandths(Some(1.0)).unwrap(), 1);
    }

    #[test]
    fn strike_rejects_fractional_value() {
        // A fractional value is no longer scaled — it is now an error, not
        // `550500`. The wire carries whole 1/10-cent integers only.
        let err = parse_strike_thousandths(Some(550.5)).unwrap_err();
        assert!(
            err.contains("fractional") || err.contains("whole integer"),
            "diagnostic must explain the integer requirement: {err}"
        );
        assert!(parse_strike_thousandths(Some(0.001)).is_err());
    }

    #[test]
    fn strike_rejects_non_positive_and_non_numeric() {
        assert!(parse_strike_thousandths(Some(0.0)).is_err());
        assert!(parse_strike_thousandths(Some(-1.0)).is_err());
        assert!(parse_strike_thousandths(Some(f64::NAN)).is_err());
        assert!(parse_strike_thousandths(None).is_err());
    }

    #[test]
    fn strike_rejects_above_i32_max() {
        assert!(parse_strike_thousandths(Some(f64::from(i32::MAX) + 1.0)).is_err());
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

    // -----------------------------------------------------------------------
    //  right vocabulary — shared with the REST validator
    // -----------------------------------------------------------------------

    #[test]
    fn right_accepts_rest_vocabulary_single_sides() {
        for (raw, expected) in [
            ("C", vec![true]),
            ("c", vec![true]),
            ("CALL", vec![true]),
            ("Call", vec![true]),
            ("P", vec![false]),
            ("put", vec![false]),
            ("PUT", vec![false]),
        ] {
            assert_eq!(parse_right_sides(Some(raw)).unwrap(), expected, "{raw}");
        }
    }

    /// `Both` / `*` fan out into both sides — one subscribe dispatch per
    /// side, since the FPSS wire addresses single-side contracts only.
    #[test]
    fn right_both_and_wildcard_fan_out_to_two_sides() {
        for raw in ["Both", "both", "BOTH", "*"] {
            assert_eq!(
                parse_right_sides(Some(raw)).unwrap(),
                vec![true, false],
                "{raw}"
            );
        }
    }

    #[test]
    fn right_rejects_garbage_with_rest_error_shape() {
        for raw in [Some("xyz"), Some(""), Some("CP"), None] {
            let err = parse_right_sides(raw).unwrap_err();
            assert!(
                err.contains("'call', 'put', 'both', 'C', 'P', '*'"),
                "diagnostic must list the REST vocabulary: {err}"
            );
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
    /// contract, not a stock. The FPSS contract wire encoding carries the
    /// sec_type, so a stock-typed contract for an index symbol addresses
    /// the wrong instrument and yields no ticks.
    #[test]
    fn non_option_index_builds_index_contract() {
        let c = non_option_contract("INDEX", "VIX");
        assert_eq!(c.sec_type, SecType::Index, "INDEX must map to index");
        assert_eq!(&*c.symbol, "VIX");
    }

    /// A non-option subscribe with any other `sec_type` (or none) defaults
    /// to stock, matching the wire default for a root with no security type.
    #[test]
    fn non_option_defaults_to_stock_contract() {
        for st in ["STOCK", ""] {
            let c = non_option_contract(st, "AAPL");
            assert_eq!(c.sec_type, SecType::Stock, "{st:?} must map to stock");
            assert_eq!(&*c.symbol, "AAPL");
        }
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

    /// Read the `header.response` token out of a built acknowledgement.
    fn response_token(value: &sonic_rs::Value) -> String {
        value
            .get("header")
            .and_then(|h| h.get("response"))
            .and_then(|r| r.as_str())
            .unwrap_or("")
            .to_string()
    }

    /// The acknowledgement tokens are the exact strings ThetaData's
    /// stream-request verification contract defines. A drift here breaks
    /// every client matching on the wire value.
    #[test]
    fn req_response_tokens_match_thetadata_vocabulary() {
        assert_eq!(ReqResponse::Subscribed.as_str(), "SUBSCRIBED");
        assert_eq!(ReqResponse::Error.as_str(), "ERROR");
    }

    /// A successful subscribe acknowledges with `SUBSCRIBED` (the prior
    /// `OK` was not part of the verification vocabulary), and the success
    /// envelope carries no `error` field.
    #[test]
    fn success_subscribe_returns_subscribed() {
        let resp = build_req_response(ReqResponse::Subscribed, 7, None, "CONNECTED");
        assert_eq!(response_token(&resp), "SUBSCRIBED");
        assert_eq!(
            resp.get("header")
                .and_then(|h| h.get("req_id"))
                .unwrap()
                .as_i64(),
            Some(7)
        );
        assert!(
            resp.get("header").and_then(|h| h.get("error")).is_none(),
            "a success ack must not carry an error field"
        );
    }

    /// A validation failure acknowledges with `ERROR` and a diagnostic
    /// `error` field naming the cause.
    #[test]
    fn validation_failure_returns_error_with_message() {
        let resp = build_req_response(ReqResponse::Error, 3, Some("symbol too long"), "CONNECTED");
        assert_eq!(response_token(&resp), "ERROR");
        assert_eq!(
            resp.get("header")
                .and_then(|h| h.get("error"))
                .and_then(|e| e.as_str()),
            Some("symbol too long")
        );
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
