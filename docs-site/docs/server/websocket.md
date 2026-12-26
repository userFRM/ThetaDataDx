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
    "contract": {"symbol": "AAPL"}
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

Option contracts carry the four-tuple. By default the `strike` is the terminal's 1/10-cent integer (a JSON integer, e.g. `570000` for a $570 strike); pass the server's `--strike-format dollars` flag to take a dollar value (`570`) instead:

```json
{"symbol": "SPY", "expiration": 20261218, "strike": 570000, "right": "C"}
```

`{"msg_type": "STOP", "id": 2}` removes every active stream at once. Each command is acknowledged with a stream-request verification value in the `response` field:

```json
{"header":{"type":"REQ_RESPONSE","status":"CONNECTED","response":"SUBSCRIBED","req_id":1}}
```

`SUBSCRIBED` confirms the request was accepted; it acknowledges subscribe (`add: true`), unsubscribe (`add: false`), and `STOP`, since there is no removal-specific value. Rejected commands answer with `"response": "ERROR"` and an `error` field naming the cause: a bad envelope, an offending field, or a subscribe sent before streaming has started (which installs nothing, so it is never acknowledged as a success). The values `MAX_STREAMS_REACHED` and `INVALID_PERMS` are also part of the verification vocabulary.

## Event messages

Events arrive as JSON with a `header.type` of `QUOTE`, `TRADE`, `OHLC`, or `MARKET_VALUE`, plus a `STATUS` heartbeat every second and a `STATE` message when the feed starts or stops its session. Every message's `header.status` is `CONNECTED`, as the terminal writes it, except a `STATUS` message's, which reports the connection's state. Prices are JSON numbers written as the terminal writes them, in scientific notation below 0.001 and from 10,000,000 up (`5.0E-4`, `1.0E7`). `OHLC` bars ride the trade stream: on a contract you hold a trade subscription for, the session's bar comes ahead of each trade, with that trade counted. ThetaData sends the bar once per contract and every later trade is added to it, as the terminal does; the native SDK callbacks deliver the same bars. A trade that prints while the contract is not subscribed, after a `STOP` for example, is not in the bar. A contract has a single upstream trade subscription carrying both, so `req_type: OHLC` is another name for the contract's `TRADE` subscription rather than a separate one: `add: true` installs it, and `add: false` removes it, which also stops that contract's `TRADE` frames. An `OPEN_INTEREST` subscription is accepted, but open interest has no WebSocket frame: the data is delivered through the native SDK callbacks and the REST surface, not over this endpoint.

## Try it

```bash
websocat ws://127.0.0.1:25520/v1/events
{"msg_type": "STREAM", "sec_type": "OPTION", "req_type": "TRADE", "id": 1, "add": true, "contract": {"symbol": "SPY", "expiration": 20261218, "strike": 570000, "right": "C"}}
```

## Limits

- **One client at a time.** A second connection takes over the stream; the first receives a Close frame (code 1000, reason `replaced by a new client connection`). Run one server instance per consumer for multi-client setups.
- When the streaming servers cannot be reached, at start or later, the server keeps trying until they are back.
- Text frames are capped at 4 KiB, far above any legitimate envelope.
- Each connection has a per-client send buffer (default 262144 events). A trade stream sends two messages for each trade, its `OHLC` bar and the `TRADE`, and a full-trade stream sends quotes as well. On a high-rate stream a slow consumer that fills the buffer starts dropping events; raise the buffer with the `THETADATADX_WS_CLIENT_CAPACITY` environment variable (trades memory for headroom). See [Environment variables](/server/#environment-variables).
- Programmatic consumers should prefer the [SDK streaming surface](/streaming/), which adds typed events, automatic reconnect, and drop monitoring.
