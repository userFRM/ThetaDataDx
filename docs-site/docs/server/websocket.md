---
title: "Server: WebSocket Streaming"
description: Subscribe to real-time events over the local WebSocket endpoint.
---

# WebSocket Streaming

The server bridges [streaming](/streaming/) onto a local WebSocket at `ws://127.0.0.1:25520/v1/events`. Connect, send one JSON envelope per command, and receive one JSON message per event.

## Subscribe envelope

```json
{
    "msg_type": "STREAM",
    "sec_type": "STOCK",
    "req_type": "QUOTE",
    "add": true,
    "id": 1,
    "contract": {"root": "AAPL"}
}
```

The message may also be a Python dict sent as `str(dict)`, as in ThetaData's own samples.

| Field | Values |
|---|---|
| `sec_type` | `STOCK`, `OPTION`, `INDEX` |
| `req_type` | `QUOTE`, `TRADE`, `OHLC`, `MARKET_VALUE`, `OPEN_INTEREST`, `FULL_TRADES`, `FULL_OPEN_INTEREST` |
| `add` | `true` subscribes, `false` unsubscribes |
| `id` | Your request id; echoed in the acknowledgement |
| `contract` | Omit for `FULL_*` streams |

Option contracts carry the four-tuple. By default the `strike` is the terminal's 1/10-cent integer (`570000` for a $570 strike); pass the server's `--strike-format dollars` flag to take a dollar value (`570`) instead:

```json
{"root": "SPY", "expiration": 20261218, "strike": 570000, "right": "C"}
```

`right` is `call`, `put`, `C` or `P`, in any case; `both` or `*` subscribes the call and the put. Send `C` or `P` if the program must also run against the terminal, which takes everything but a leading upper-case `C` for the put.

`{"msg_type": "STOP"}` stops every stream at once. As in the terminal, it is not answered; a `STATE` message with `STOP` follows once ThetaData has stopped them, unless the connection was down. Any other command is answered with a stream-request verification value in the `response` field:

```json
{"header":{"type":"REQ_RESPONSE","status":"CONNECTED","response":"SUBSCRIBED","req_id":1}}
```

As the terminal does, the server passes on the answer of ThetaData's streaming server, once it has one: `SUBSCRIBED` when the streaming server took the request, `MAX_STREAMS_REACHED` at the account's stream limit, `INVALID_PERMS` when the account is not entitled to it, and `ERROR` when it refused it otherwise. A request the streaming server leaves unanswered, as it does the unsubscribe of one contract, gets no answer. An answer comes before the events of the stream it opened. An option request whose `right` is `both` or `*` is answered once: `SUBSCRIBED` when the streaming server took the call and the put, otherwise with its first refusal.

A command the server cannot honor is answered `"response": "ERROR"` with an `error` field naming the cause, which the terminal does not send: a missing or unknown field, an offending value, or a subscribe sent before streaming has started. `msg_type`, `sec_type`, `req_type`, `add` and `id` are required, and `STOP` needs only `msg_type`. The `ERROR` carries the command's `id`, or `req_id` -1 when the message is neither JSON nor a Python dict or has no readable `id`, `sec_type` or `msg_type`. Numbers and booleans may be sent as text, as ThetaData's samples send them.

When the connection to the streaming server comes back after a drop, the server subscribes again to every stream it held, and the answers to those subscriptions arrive with `req_id` -1, as the terminal sends them. A subscribe made while the connection is down, or still unanswered when it dropped, is answered with its own `id` once its stream is restored. An unsubscribe made while it is down is not answered.

## Event messages

Events arrive as JSON with a `header.type` of `QUOTE`, `TRADE`, `OHLC`, or `MARKET_VALUE`, plus a `STATUS` heartbeat every second and a `STATE` message when the feed starts or stops its session. Every message's `header.status` is `CONNECTED`, as the terminal writes it, except a `STATUS` message's, which reports the connection's state. Prices are JSON numbers written as the terminal writes them, in scientific notation below 0.001 and from 10,000,000 up (`5.0E-4`, `1.0E7`). `OHLC` bars ride the trade stream: on a contract you hold a trade subscription for, the session's bar comes ahead of each trade, with that trade counted. ThetaData sends the bar once per contract and every later trade is added to it, as the terminal does; the native SDK callbacks deliver the same bars. A trade that prints after an unsubscribe is not in the bar of a later subscription. After a `STOP` ThetaData sends the bar anew, with every trade in it. A contract has a single upstream trade subscription carrying both, so `req_type: OHLC` is another name for the contract's `TRADE` subscription rather than a separate one: `add: true` installs it, and `add: false` removes it, which also stops that contract's `TRADE` frames. An `OPEN_INTEREST` subscription is accepted, but open interest has no WebSocket frame: the data is delivered through the native SDK callbacks and the REST surface, not over this endpoint.

## Try it

```bash
websocat ws://127.0.0.1:25520/v1/events
{"msg_type": "STREAM", "sec_type": "OPTION", "req_type": "TRADE", "id": 1, "add": true, "contract": {"root": "SPY", "expiration": 20261218, "strike": 570000, "right": "C"}}
```

## Limits

- **One client at a time.** A second connection takes over the stream; the first receives a Close frame (code 1000, reason `replaced by a new client connection`). Run one server instance per consumer for multi-client setups.
- When the streaming servers cannot be reached, at start or later, the server keeps trying until they are back.
- Text frames are capped at 4 KiB, far above any legitimate envelope.
- Each connection has a per-client send buffer (default 262144 events). A trade stream sends two messages for each trade, its `OHLC` bar and the `TRADE`, and a full-trade stream sends quotes as well. On a high-rate stream a slow consumer that fills the buffer starts dropping events; raise the buffer with the `THETADATADX_WS_CLIENT_CAPACITY` environment variable (trades memory for headroom). See [Environment variables](/server/#environment-variables).
- Programmatic consumers should prefer the [SDK streaming surface](/streaming/), which adds typed events, automatic reconnect, and drop monitoring.
