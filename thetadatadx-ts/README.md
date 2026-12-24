<p align="center">
  <img src="../assets/logo.svg" alt="ThetaDataDx" width="100%" />
</p>

# thetadatadx (TypeScript / Node.js)

The Node.js SDK for [ThetaData](https://thetadata.us) market data. Pull US stock, option, index, and rate data three ways (point-in-time **history**, real-time **streaming**, and whole-universe **flat files**), all from a single authenticated client. Connects straight to ThetaData; nothing to install and run locally, no local proxy.

[![npm](https://img.shields.io/npm/v/thetadatadx-ts?logo=npm)](https://www.npmjs.com/package/thetadatadx-ts)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](https://github.com/userFRM/ThetaDataDx/blob/main/LICENSE)
[![Node](https://img.shields.io/badge/node-20%2B-339933.svg?logo=node.js&logoColor=white)](https://nodejs.org)
[![Discord](https://img.shields.io/badge/Discord-community-5865F2.svg?logo=discord&logoColor=white)](https://discord.thetadata.us/)

> [!IMPORTANT]
> A valid [ThetaData](https://thetadata.us) subscription is required. The SDK
> authenticates against ThetaData's Nexus API using your account credentials.

## Features

- **Complete coverage**: stocks, options, indices, and rates across 81 typed endpoints.
- **Three access modes, one client:** point-in-time history, real-time streaming, and bulk flat-file downloads.
- **Optional bulk fetch**: with `config.setBulkFetch("auto")`, a large history pull runs as several concurrent requests within your account's concurrent-request allowance and is merged back into the rows one request returns. It is off by default, because which splits work depends on what the server accepts. See [Bulk Downloads](https://userfrm.github.io/ThetaDataDx/articles/bulk-downloads).
- **Fully typed:** every endpoint, tick, and streaming event ships with hand-checked `.d.ts` declarations.
- **Greeks on demand:** first- through third-order Greeks and implied volatility from both the Black-Scholes and binomial models, served straight from the option endpoints.
- **Arrow on the way out:** flat-file results emit Arrow IPC for a zero-copy handoff to `apache-arrow`.
- **No terminal to run:** prebuilt native binaries; nothing to compile, nothing to babysit locally.

## Install

```bash
npm install thetadatadx-ts
```

Prebuilt binaries are downloaded automatically for Linux x64 (glibc), macOS arm64 (Apple Silicon), and Windows x64 (MSVC). No Rust toolchain is required.

## Quick start

> [!TIP]
> Pass your API key directly to the client and you are one line from a live connection. Generate a key from your [ThetaData user portal](https://www.thetadata.net/), then call `Client.connectWith({ apiKey: "td1_..." })`. The key can also come from the environment (`{ apiKeyFromEnv: true }`, reading `THETADATA_API_KEY`) or a `.env` file (`{ apiKeyFromDotenv: ".env" }`). Email and password is also supported: `{ email, password }` inline, or a `creds.txt` file (email on line 1, password on line 2) via `connectFromFile`. Target staging with `marketDataType: "STAGE"`. For full control over hosts and timeouts, build a typed `Credentials` + `Config` and call `Client.connect(creds, config)`.

```typescript
import { Client } from 'thetadatadx-ts';

// Pass your API key directly. Add marketDataType: "STAGE" to target staging.
const client = await Client.connectWith({ apiKey: 'td1_...' });

// First-order Greeks for every strike on SPY's 2026-06-18 expiry, as of 2024-03-15
const greeks = await client.marketData.optionHistoryGreeksFirstOrder('SPY', '20260618', { date: '20240315' });
for (const t of greeks.slice(0, 5)) {
  console.log(`K=${t.strike} ${t.right} delta=${t.delta.toFixed(4)} theta=${t.theta.toFixed(4)}`);
}
```

Other ways to construct the client:

```typescript
import { Client } from 'thetadatadx-ts';

// API key from the THETADATA_API_KEY environment variable, or from a .env file
const fromEnv = await Client.connectWith({ apiKeyFromEnv: true });
const fromDotenv = await Client.connectWith({ apiKeyFromDotenv: '.env' });

// Email and password, inline
const withLogin = await Client.connectWith({ email: 'you@example.com', password: 'your_password' });

// Full control: load a typed credentials file (custom hosts, timeouts via Config)
const fullControl = await Client.connectFromFile('creds.txt');
```

Every market-data method resolves a `Promise` of typed tick objects off the runtime's execution thread, so a fetch never holds the event loop:

```typescript
const eod = await client.marketData.stockHistoryEOD('AAPL', '20240101', '20240301');
console.log(eod.length, eod[0].close);

const bars = await client.marketData.stockHistoryOHLC('AAPL', { date: '20240315', interval: '1m' });
const exps = await client.marketData.optionListExpirations('SPY');

// Optional parameters, including a per-call timeout, ride in the trailing options object
const snap = await client.marketData.stockSnapshotQuote(['AAPL', 'MSFT'], { timeoutMs: 5000 });
```

## Streaming

Real-time quotes and trades flow through the same client. Register a callback with `startStreaming`; events are discriminated on `event.kind` and the typed payload narrows automatically:

```typescript
import { Contract, Client } from 'thetadatadx-ts';

const client = await Client.connectWith({ apiKey: 'td1_...' });

await client.stream.startStreaming((event) => {
  if (event.kind === 'trade' && event.trade) {
    const { contract, price, size, exchange, msOfDay, sequence, condition } = event.trade;
    console.log(
      `${contract.symbol} ${contract.expiration} ${contract.strike} ${contract.right} trade price=${price} size=${size} ` +
      `exchange=${exchange} ms_of_day=${msOfDay} sequence=${sequence} condition=${condition}`,
    );
  } else if (event.kind === 'quote' && event.quote) {
    const { contract, bid, ask, bidSize, askSize, bidExchange, askExchange, msOfDay } = event.quote;
    console.log(
      `${contract.symbol} ${contract.expiration} ${contract.strike} ${contract.right} quote bid=${bid} ask=${ask} ` +
      `bid_size=${bidSize} ask_size=${askSize} bid_exchange=${bidExchange} ` +
      `ask_exchange=${askExchange} ms_of_day=${msOfDay}`,
    );
  }
});

const leg = { expiration: '20261218', strike: '550', right: 'C' };
client.stream.subscribeMany([
  Contract.option('SPY', leg).quote(),
  Contract.option('SPY', leg).trade(),
]);
```

Build subscriptions with the fluent `Contract` API and pass them, one at a time or in bulk, to `subscribe` / `subscribeMany`. Every subscription is the same typed value, so quotes, trades, and open interest across contracts mix freely in one array:

```typescript
import { Contract, SecType } from 'thetadatadx-ts';

const stock = Contract.stock('AAPL');
const option = Contract.option('SPY', { expiration: '20261218', strike: '550', right: 'C' });

client.stream.subscribe(stock.quote());
client.stream.subscribeMany([option.quote(), option.trade(), option.openInterest()]);
```

Or take a whole-market feed: every option trade across the universe, with no per-contract setup. The full-trade feed sends a quote before each trade and an OHLC bar before each contract's first, so add an `ohlcvc` branch to the callback to handle the bars:

```typescript
import { SecType } from 'thetadatadx-ts';

await client.stream.startStreaming((event) => {
  if (event.kind === 'ohlcvc' && event.ohlcvc) {
    const { contract, open, high, low, close, volume } = event.ohlcvc;
    console.log(
      `${contract.symbol} ${contract.expiration} ${contract.strike} ${contract.right} bar ` +
      `o=${open} h=${high} l=${low} c=${close} volume=${volume}`,
    );
  }
  // ...plus the quote/trade branches from above.
});

client.stream.subscribe(SecType.option().fullTrades());   // the callback runs per event, so keep it fast
```

When you are done, stop the stream and drain it. `awaitDrain` waits for the consumer thread to stop reading events and calling your callback, and resolves `true` when that happened inside the timeout and `false` when the timeout elapsed first, so check what it returned rather than only that it resolved.

It does not mean every callback has finished running. The consumer hands each event to the JavaScript event loop, so callbacks already queued can still run after the drain resolves. If your callback owns state that must outlive the last invocation, release it from the callback itself on a final event, or keep it alive until your own bookkeeping says the last one has returned:

```typescript
client.stream.stopStreaming();
const drained = await client.stream.awaitDrain(5000);
```

> [!TIP]
> On an involuntary disconnect the client recovers on its own: exponential
> backoff with jitter, host failover, then a paced re-subscribe of every active
> contract.

Prefer columns? `client.stream.batches(...)` is a sibling to the callback: the same subscriptions, delivered as apache-arrow `RecordBatch` values under a fixed schema, consumed with `for await`. It closes (unsubscribe + tear down) on `close()`, or on `Symbol.asyncDispose` via `await using` where your runtime supports explicit resource management:

```typescript
import { Contract } from 'thetadatadx-ts';

// `batches(...)` starts the streaming session, so open it first, then subscribe.
const batches = await client.stream.batches({ batchSize: 8192 });
try {
  client.stream.subscribe(Contract.stock('AAPL').trade());
  for await (const batch of batches) {
    console.log(batch.numRows);
  }
} finally {
  batches.close();
}
```

Decoding the batches needs `apache-arrow` installed alongside the SDK.

## Types

Every tick type and streaming event is exported. Import the ones you need:

```typescript
import type { OhlcTick, GreeksAllTick, Quote, Trade, StreamEvent } from 'thetadatadx-ts';
```

The streaming callback receives a discriminated `StreamEvent`, narrowed on `event.kind`. Market-data events (`trade`, `quote`, `ohlcvc`, `open_interest`) carry their payload under a matching field; one typed payload also exists per lifecycle event (`connected`, `loginSuccess`, `disconnected`, `reconnecting`, …):

```typescript
await client.stream.startStreaming((event: StreamEvent) => {
  switch (event.kind) {
    case 'trade':         /* event.trade is Trade */                break;
    case 'quote':         /* event.quote is Quote */                break;
    case 'ohlcvc':        /* event.ohlcvc is Ohlcvc */              break;
    case 'open_interest': /* event.openInterest is OpenInterest */  break;
  }
});
```

`kind` is a string-literal union (not a `const enum`), so the type information stays self-contained under `"isolatedModules": true` and works across Vite, esbuild, ts-jest, and Next.js.

> [!NOTE]
> Wherever a 64-bit integer crosses the boundary it surfaces as `bigint`, not
> `number`: `volume` and `count` on OHLC / EOD ticks, `droppedEventCount()`,
> and `receivedAtNs` on every event. Use `42n` literals for comparisons, or
> widen with `Number(x)` at the point of display.

## Flat files

Whole-universe files for one date. Each file the vendor serves is an endpoint like any other: option `eod`, `trade_quote`, `open_interest` and `quote`; stock `eod`, `trade_quote` and `quote`; index `eod`:

```typescript
import { Client } from 'thetadatadx-ts';

const client = await Client.connectFromFile('creds.txt');

const eod = await client.marketData.stockFlatFileEOD('20260428');

// The large files stream chunk by chunk; a download that keeps streaming has no time limit.
// `columns.symbols` holds the root of each row (`columns.symbol` when every
// row of the chunk shares one).
await client.marketData.optionFlatFileTradeQuoteStream('20260428', null, (rows, columns) => {
  console.log(rows.length, columns.symbols ?? columns.symbol);
});
```

Each file also writes straight to disk, exactly as the terminal writes it, through its `<method>ToPath` companion, which resolves to the path written. `format` is `'csv'` (the default), `'json'`, `'json_legacy'`, `'ndjson'` or `'html'`:

```typescript
const path = await client.marketData.optionFlatFileTradeQuoteToPath('20260428', 'trade_quotes.csv');
```

## Endpoint coverage

83 typed endpoints across stocks, options, indices, the market calendar, interest rates and corporate actions, plus real-time streaming.

| Category | Endpoints | Examples |
|---|---|---|
| Stock | 16 | EOD, OHLC, trades, quotes, snapshots, at-time, flat files |
| Option | 51 | Every stock surface plus every Greeks tier in both the Black-Scholes and binomial families, open interest, contract lists |
| Index | 10 | EOD, OHLC, price, snapshots, flat files |
| Calendar | 3 | Market open/close, holidays, early closes |
| Interest rate | 1 | EOD rate history |
| Corporate action | 2 | Dividends, splits |

Every endpoint is a camelCase method on `client.marketData`. The full method list with JSDoc lives in `index.d.ts` and the [API reference](https://userfrm.github.io/ThetaDataDx/reference/).

## Errors

Every call rejects with a typed error under a common `ThetaDataError` base (authentication, rate limit, not found, deadline exceeded, invalid parameter, and the rest), so the same cases are catchable here exactly as they are in every other binding.

## Building from source

Only needed when a platform has no prebuilt binary or you are developing locally:

```bash
cd thetadatadx-ts
npm install
npm run build          # requires Rust stable + protoc
```

## Documentation

- [Documentation site](https://userfrm.github.io/ThetaDataDx/): getting started, API reference, streaming, flat files
- [Repository, issues, contributing](https://github.com/userFRM/ThetaDataDx)
- Community discussion on the [ThetaData Discord](https://discord.thetadata.us/)

## License

Licensed under the Apache License, Version 2.0.
