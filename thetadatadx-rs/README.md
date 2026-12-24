<p align="center">
  <img src="../assets/logo.svg" alt="ThetaDataDx" width="100%" />
</p>

# thetadatadx

The Rust SDK for [ThetaData](https://thetadata.us) market data. Pull US stock, option, index, and rate data three ways (point-in-time **history**, real-time **streaming**, and whole-universe **flat files**), from one async client. Connects straight to ThetaData; nothing to install and run locally, no local proxy.

[![Crates.io](https://img.shields.io/crates/v/thetadatadx-rs.svg?logo=rust)](https://crates.io/crates/thetadatadx-rs)
[![docs.rs](https://img.shields.io/docsrs/thetadatadx-rs?logo=docsdotrs)](https://docs.rs/thetadatadx-rs)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](https://github.com/userFRM/ThetaDataDx/blob/main/LICENSE)

> [!IMPORTANT]
> A valid [ThetaData](https://thetadata.us) subscription is required. The SDK
> authenticates against ThetaData's Nexus API using your account credentials.

## Features

- **Complete coverage**: stocks, options, indices, and rates across 81 typed endpoints.
- **Three access modes, one client:** point-in-time history, real-time streaming, and bulk flat-file downloads.
- **Optional bulk fetch**: with `market_data.bulk_fetch = BulkFetchPolicy::Auto`, a large history pull runs as several concurrent requests within your account's concurrent-request allowance and is merged back into the rows one request returns. It is off by default, because which splits work depends on what the server accepts. See [Bulk Downloads](https://userfrm.github.io/ThetaDataDx/articles/bulk-downloads).
- **Greeks on demand:** first- through third-order Greeks and implied volatility from both the Black-Scholes and binomial models, served straight from the option endpoints.
- **Buffer or stream:** every history builder yields a `Ticks<Tick>` (it derefs to `[Tick]`) on `.await`, or chunk-by-chunk via `.stream(handler)`.
- **Typed errors:** one `Error` enum across every transport, plus a dedicated `StreamError` for the streaming path.
- **DataFrames on demand:** opt into the `polars` / `arrow` features for a zero-copy conversion off any result.

## Install

```toml
[dependencies]
thetadatadx-rs = "0.11.0"
```

Opt into DataFrame ergonomics with the `polars` or `arrow` feature:

```toml
thetadatadx-rs = { version = "0.11.0", features = ["polars"] }
```

## Quick start

> [!TIP]
> Pass your API key directly to the builder and you are one line from a live client. Generate a key from your [ThetaData user portal](https://www.thetadata.net/), then chain `Client::builder().api_key("td1_...").connect().await?`. The key can also come from the environment (`.api_key_from_env()`, reading `THETADATA_API_KEY`) or a `.env` file (`.api_key_from_dotenv(".env")`). Email and password is also supported: `.email_password(email, password)` inline, `.credentials_file("creds.txt")` (email on line 1, password on line 2), or the `THETADATA_EMAIL` / `THETADATA_PASSWORD` environment variables. Target staging with `.stage()` before `.connect()`. For full control over hosts and timeouts, build a typed `Credentials` + `DirectConfig` and call `Client::connect(&creds, config)` directly.

```rust
use thetadatadx::Client;

async fn run() -> Result<(), thetadatadx::Error> {
    // Pass your API key directly. Add .stage() before .connect() for staging.
    let client = Client::builder().api_key("td1_...").connect().await?;

    // EOD Greeks for a SPY option chain across Q1 2024.
    let chain = client
        .market_data()
        .option_history_greeks_eod("SPY", "20260618", "20240101", "20240331")
        .await?;

    for t in chain.iter().take(5) {
        println!(
            "{} K={:>7.2} {} delta={:+.4} gamma={:+.4} theta={:+.4} IV={:.4}",
            t.date, t.strike, t.right, t.delta, t.gamma, t.theta, t.implied_volatility,
        );
    }
    Ok(())
}
```

Call the async function from your application's runtime.

The builder accepts every credential source through one fluent chain:

```rust
use thetadatadx::Client;

// API key from the THETADATA_API_KEY environment variable, or from a .env file
let client = Client::builder().api_key_from_env().connect().await?;
let client = Client::builder().api_key_from_dotenv(".env").connect().await?;

// Email and password, inline
let client = Client::builder().email_password("you@example.com", "your_password").connect().await?;
```

For full control over hosts and timeouts, build a typed `Credentials` + `DirectConfig` and connect directly:

```rust
use thetadatadx::{Client, Credentials, DirectConfig};

let creds = Credentials::from_file("creds.txt")?;
let client = Client::connect(&creds, DirectConfig::production()).await?;
```

83 typed endpoints span stocks, options, indices, the market calendar, interest rates and corporate actions. Each builder accepts `.await` for a buffered `Ticks<Tick>`, or `.stream(handler)` for chunk-by-chunk delivery, the right choice for multi-day backfills, where it holds peak memory flat instead of materialising the whole response.

## Streaming

One authentication, one connection. Market-data queries work immediately; the streaming transport opens on the first `start_streaming(callback)` call. Subscribe specific contracts with the fluent `Contract` API, or take a whole-market feed:

```rust
use thetadatadx::streaming::{StreamData, StreamEvent};
use thetadatadx::prelude::*;

client.stream().start_streaming(|event: &StreamEvent| {
    match event {
        StreamEvent::Data(StreamData::Trade {
            contract,
            price,
            size,
            exchange,
            ms_of_day,
            sequence,
            condition,
            ..
        }) => {
            println!(
                "{contract} trade price={price} size={size} exchange={exchange} ms_of_day={ms_of_day} sequence={sequence} condition={condition}",
            );
        }
        StreamEvent::Data(StreamData::Quote {
            contract,
            bid,
            ask,
            bid_size,
            ask_size,
            bid_exchange,
            ask_exchange,
            ms_of_day,
            ..
        }) => {
            println!(
                "{contract} quote bid={bid} ask={ask} bid_size={bid_size} ask_size={ask_size} bid_exchange={bid_exchange} ask_exchange={ask_exchange} ms_of_day={ms_of_day}",
            );
        }
        // The full-trade stream sends the contract's current OHLC bar before
        // each trade, so the same callback also receives Ohlcvc bars.
        StreamEvent::Data(StreamData::Ohlcvc {
            contract,
            open,
            high,
            low,
            close,
            volume,
            ..
        }) => {
            println!(
                "{contract} bar open={open} high={high} low={low} close={close} volume={volume}",
            );
        }
        _ => {}
    }
})?;

client.stream().subscribe(Contract::stock("AAPL").quote())?;
client.stream().subscribe(
    Contract::option("SPY", OptionLeg { expiration: "20261218", strike: "550", right: "C" })?
        .trade(),
)?;

// Or a whole-market feed: every option trade across the universe.
client.stream().subscribe(SecType::Option.full_trades())?;
```

On an involuntary disconnect the client recovers on its own: exponential backoff with jitter, host failover, then a paced re-subscribe of every active contract.

### Streaming-only: `StreamingClient`

For workloads that never touch history, `StreamingClient` connects to the streaming servers alone, with no Nexus session and no market-data surface. Drive it as an iterator, or with the explicit drain primitives:

```rust
use thetadatadx::auth::Credentials;
use thetadatadx::config::DirectConfig;
use thetadatadx::streaming::Contract;
use thetadatadx::streaming::{StreamingClient, StreamEvent};

let creds = Credentials::from_file("creds.txt")?;
let hosts = DirectConfig::production().streaming.hosts;
let client = StreamingClient::builder(&creds, &hosts).build()?;

client.subscribe(Contract::stock("AAPL").quote())?;

for event in &client {
    match event? {
        StreamEvent::Data(data)       => { /* market-data tick */ }
        StreamEvent::Control(control) => { /* lifecycle event   */ }
        _ => {}
    }
}
```

Beyond the iterator, `StreamingClient` exposes `next_event()` (blocking pop), `try_next_event()` (non-blocking pop), `poll_batch(|e| …)` (non-blocking batch drain), and `for_each(|e| …)` (blocking loop until shutdown). Auto-reconnect with subscription replay is on by default; tune it through `StreamingClientBuilder` or `DirectConfig::reconnect`.

## Flat files

Whole-universe files for one date. Each file the vendor serves is an endpoint like any other: option `eod`, `trade_quote`, `open_interest` and `quote`; stock `eod`, `trade_quote` and `quote`; index `eod`:

```rust
let eod = client.market_data().stock_flat_file_eod("20260428").await?;

// The large files stream chunk by chunk; a download that keeps streaming has no time limit.
// A chunk derefs to its rows, and `chunk.columns()` names each row's root.
client
    .market_data()
    .option_flat_file_trade_quote("20260428")
    .stream(|chunk| println!("{} rows", chunk.len()))
    .await?;
```

Each file also writes straight to disk, exactly as the terminal writes it, through its `<endpoint>_to_path` companion; the file streams to disk chunk by chunk and takes its name only once complete:

```rust
use thetadatadx::flatfiles::FlatFileFormat;

let path = client
    .market_data()
    .option_flat_file_trade_quote_to_path("20260428", "trade_quotes.csv", FlatFileFormat::Csv)
    .await?;
```

## DataFrames

With the `polars` or `arrow` feature enabled, any history result converts to a dataframe over the Arrow C Data Interface (zero-copy, with no row-by-row iteration):

```rust
let df = client.market_data().stock_history_eod("AAPL", "20240101", "20240301").await?.to_polars()?;
```

## Errors

Every public method returns `Result<_, thetadatadx::Error>`. The streaming surface adds a typed `StreamError` for the polling and subscribe paths; `Error` implements `From<StreamError>`, so callers that prefer a single error type can stay with `Error` throughout.

## Documentation

- [API reference](https://docs.rs/thetadatadx-rs)
- [Documentation site](https://userfrm.github.io/ThetaDataDx/): guides, per-endpoint pages, and a streaming deep-dive
- [Repository, issues, contributing](https://github.com/userFRM/ThetaDataDx)

Python (`pip install thetadatadx-py`), Node.js (`npm install thetadatadx-ts`), and C++ bindings sit on this same engine and share its wire format and reconnect behaviour.

## License

Licensed under the Apache License, Version 2.0.
