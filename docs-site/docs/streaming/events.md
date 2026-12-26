---
title: Handling Events
description: The typed event catalogue and how to narrow events in each language.
---

# Handling Events

Every streaming update reaches your callback as one typed event. There are six **data** events and a set of **control** events covering session lifecycle; your callback narrows on the event type and reads typed fields, with no JSON and no string parsing.

## Narrowing

<SdkTabs>

<template #rust>

```rust
use thetadatadx::streaming::{StreamControl, StreamData, StreamEvent};

client.stream().start_streaming(|event: &StreamEvent| {
    match event {
        StreamEvent::Data(StreamData::Quote { contract, bid, ask, .. }) => {
            println!("{} bid={bid} ask={ask}", contract.symbol);
        }
        StreamEvent::Data(StreamData::Trade { contract, price, size, .. }) => {
            println!("{} {price} x {size}", contract.symbol);
        }
        StreamEvent::Control(StreamControl::Disconnected { .. }) => {
            eprintln!("disconnected; automatic reconnect underway");
        }
        _ => {}
    }
})?;
```

</template>

<template #python>

```python
def on_event(event):
    # Every event is a typed class with a snake_case `kind` discriminator.
    if event.kind == "quote":
        print(event.contract.symbol, event.bid, event.ask)
    elif event.kind == "trade":
        print(event.contract.symbol, event.price, event.size)
    elif event.kind == "disconnected":
        print("disconnected; automatic reconnect underway")

client.stream.start_streaming(on_event)
```

`match event: case Quote(): ...` works too. The event classes (`Quote`, `Trade`, `OpenInterest`, `Ohlcvc`, …) are importable from `thetadatadx`.

</template>

<template #typescript>

```typescript
await client.stream.startStreaming((event) => {
  switch (event.kind) {
    case 'quote': {
      const q = event.quote!;
      console.log(q.contract.symbol, q.bid, q.ask);
      break;
    }
    case 'trade': {
      const t = event.trade!;
      console.log(t.contract.symbol, t.price, t.size);
      break;
    }
    case 'disconnected':
      console.warn('disconnected; automatic reconnect underway');
      break;
  }
});
```

`event.kind` is a literal union, so the `switch` narrows the matching payload field (`event.quote`, `event.trade`, …).

</template>

<template #cpp>

```cpp
client.stream().set_callback([](const thetadatadx::StreamEvent& event) {
    switch (event.kind) {
    case THETADATADX_STREAM_QUOTE: {
        auto& q = event.quote;
        std::cout << q.contract.symbol << " bid=" << q.bid << " ask=" << q.ask << "\n";
        break;
    }
    case THETADATADX_STREAM_TRADE: {
        auto& t = event.trade;
        std::cout << t.contract.symbol << " " << t.price << " x " << t.size << "\n";
        break;
    }
    case THETADATADX_STREAM_DISCONNECTED:
        std::cerr << "disconnected; automatic reconnect underway\n";
        break;
    default:
        break;
    }
});
```

</template>

<template #http>

```bash
websocat ws://127.0.0.1:25520/v1/events
```

Over the [server's WebSocket](/server/websocket), each event arrives as one JSON message with a `header.type` of `QUOTE`, `TRADE`, `OHLC`, `MARKET_VALUE`, `STATE`, or `STATUS`. Open interest is a valid SDK event but has no WebSocket frame. The native SDK callbacks deliver it; the server does not serialize it over the WebSocket.

</template>

</SdkTabs>

## Data events

| Kind | Fields | Delivered for |
|---|---|---|
| `quote` | Best bid and offer (BBO for stocks, NBBO for options): `bid` / `ask` price, size, exchange, condition; `ms_of_day`, `date`, `received_at_ns` | [Quote streams](/streaming/stocks/quote) |
| `trade` | `price`, `size`, `exchange`, `condition`, `sequence`, `ms_of_day`, `date`, `received_at_ns` | [Trade](/streaming/stocks/trade), [full-trade](/streaming/options/full-trade), and [index price](/streaming/indices/price) streams |
| `open_interest` | `open_interest`, `ms_of_day`, `date`, `received_at_ns` | [Open-interest streams](/streaming/options/open-interest) |
| `ohlcvc` | `open`, `high`, `low`, `close`, `volume`, `count`, `ms_of_day`, `date`, `received_at_ns` | [Trade](/streaming/stocks/trade), [index price](/streaming/indices/price) and [full-trade](/streaming/options/full-trade) streams, with no subscription of its own: the contract's current bar, ahead of each trade and with that trade counted. ThetaData sends the bar once per contract and the SDK adds every later trade to it, as the terminal does. A trade that prints while the contract is not subscribed is not in the bar. An index bar has no volume. As every trade brings a bar, these streams carry one more event for every trade |
| `market_value` | `market_price` (calculated value), `market_bid` / `market_ask`, `ms_of_day`, `date`, `received_at_ns` | Per-contract market-value streams for stocks and options |
| `index_market_value` | `market_price` (the vendor's indicative figure, off the index level by a random 1 to 5 cents), `ms_of_day`, `date`, `received_at_ns` | [Index market value](/streaming/indices/market-value). An index has no NBBO, so there is no `market_bid` or `market_ask` beside the price, and it arrives under its own discriminator rather than `market_value` |

Each stream-type page in the sidebar lists its event's complete field table.

### The contract on every data event

Data events carry a resolved, typed contract. Read identity straight off the event, with no lookup table:

| Field | Type | Notes |
|---|---|---|
| `symbol` | string | Underlying or ticker. |
| `sec_type` | string | `STOCK` / `OPTION` / `INDEX` / `RATE`. |
| `expiration` | int? | `YYYYMMDD`; options only. |
| `right` | string? | `C` / `P`; options only. |
| `strike` | int? | Over the server's WebSocket, the terminal's 1/10-cent integer (a $570 strike is `570000`), matching the terminal wire; options only. The native SDK bindings resolve it to dollars on `event.contract` (Rust `strike_dollars()`; the C ABI field is dollars). |

In C and C++, `contract.sec_type` is an `int32_t` code. Compare it with the constants the C header defines, `THETADATADX_SEC_TYPE_STOCK`, `THETADATADX_SEC_TYPE_OPTION`, `THETADATADX_SEC_TYPE_INDEX` and `THETADATADX_SEC_TYPE_RATE`, plus `THETADATADX_SEC_TYPE_UNKNOWN` for an event that arrived before its contract was resolved. In C++, `thetadatadx::sec_type_name(e.contract.sec_type)` returns the name.

## Control events

Lifecycle and session events share the callback. The ones worth handling:

| Kind | Meaning |
|---|---|
| `connected` / `login_success` | Session is up and authenticated. |
| `contract_assigned` | The server bound a contract to the session (informational). |
| `req_response` | Acknowledgement for a subscribe/unsubscribe, with its request id and its `result`. |
| `market_open` / `market_close` | Session boundary notices. |
| `disconnected` / `reconnecting` / `reconnected` | Automatic-reconnect progress; see [Reconnection & Monitoring](/streaming/reliability). |
| `reconnects_exhausted` | The retry budget is spent; the session is down for good until you intervene. |
| `server_error` / `parse_error` | Server-reported (`ServerError`) or protocol-level parse (`ParseError`) error with a message payload. |
| `ping`, `restart`, `reconnected_server`, `unknown_frame`, `unknown_control` | Heartbeats, server restarts, and forward-compatibility fallbacks. |

Unrecognized future event types arrive as `unknown_*` rather than being dropped, so a callback written today keeps working against newer servers.

A `req_response` carries `result` as an integer code. Python reads its name as `result_name` and TypeScript as `resultName`: `SUBSCRIBED`, `ERROR`, `MAX_STREAMS_REACHED` or `INVALID_PERMS`, the token the server's WebSocket publishes for the same response. In C and C++, compare `result` with `THETADATADX_SUBSCRIPTION_RESULT_SUBSCRIBED`, `THETADATADX_SUBSCRIPTION_RESULT_ERROR`, `THETADATADX_SUBSCRIPTION_RESULT_MAX_STREAMS_REACHED` and `THETADATADX_SUBSCRIPTION_RESULT_INVALID_PERMS`; in C++, `thetadatadx::result_name(e.req_response.result)` returns the name.

In C and C++, `event.kind` is a `THETADATADX_STREAM_*` code; in C++, `thetadatadx::kind_name(event.kind)` returns the `kind` tag Python and TypeScript read, such as `"req_response"`.
