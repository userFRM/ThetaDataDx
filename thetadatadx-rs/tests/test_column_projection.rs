//! Per-response column-projection coverage.
//!
//! Runs under `cargo test -p thetadatadx-rs --features "arrow,polars,__internal"`.
//!
//! The gRPC decode emits exactly the columns each response's wire carried —
//! terminal-exact, no superset. Two long-standing symptoms are one bug:
//!
//!   * gRPC trade endpoints never send `condition_flags` / `price_flags` /
//!     `volume_type` / `records_back`, so those columns showed as always-0.
//!   * equity / index endpoints never send `expiration` / `strike` /
//!     `right`, so those columns showed as always-null.
//!
//! `WireColumns::present_columns(headers)` computes the present column set
//! from the response header list (the wire truth pinned in each
//! `*.meta.toml`), and `to_arrow_projected` / `to_polars_projected` emit
//! only those columns. These tests decode the checked-in captures through
//! the production decode path and assert the projected frame's column set.

#![cfg(all(feature = "arrow", feature = "polars", feature = "__internal"))]

use thetadatadx::frames::{TicksArrowExt, TicksPolarsExt};
use thetadatadx::wire as proto;
use thetadatadx::{
    CalendarDay, ColumnPresence, EodTick, QuoteTick, TradeQuoteTick, TradeTick, WireColumns, decode,
};

#[path = "common/capture_loader.rs"]
mod capture_loader;
use capture_loader::{decode_capture, load_data_table};

/// Present-column set for a decoded table, computed from its headers via
/// the tick type's generated `WireColumns` impl (the same alias-aware
/// resolution the parser uses).
fn presence_of<T: WireColumns>(table: &proto::DataTable) -> ColumnPresence {
    let headers: Vec<&str> = table.headers.iter().map(String::as_str).collect();
    T::present_columns(&headers)
}

fn arrow_columns(batch: &arrow_array::RecordBatch) -> Vec<String> {
    batch
        .schema()
        .fields()
        .iter()
        .map(|f| f.name().clone())
        .collect()
}

fn polars_columns(df: &polars::prelude::DataFrame) -> Vec<String> {
    df.get_column_names()
        .iter()
        .map(|s| s.to_string())
        .collect()
}

// ── Symptom 1: gRPC trade responses omit the four flag columns ────────────

/// A stock `trade_quote` response carries neither the four trade-flag
/// columns nor the contract-identity trio — the projected frame omits both,
/// rather than emitting them always-zero / always-null.
#[test]
fn stock_trade_quote_projects_out_flags_and_contract_id() {
    let table = load_data_table("stock_history_trade_quote");
    let present = presence_of::<TradeQuoteTick>(&table);
    let ticks: Vec<TradeQuoteTick> = decode_capture(
        "stock_history_trade_quote",
        thetadatadx::decode::decode_response::<TradeQuoteTick>,
    )
    .expect("TradeQuoteTick rows decode");

    let batch = ticks.as_slice().to_arrow_projected(&present).unwrap();
    let cols = arrow_columns(&batch);

    for flag in [
        "condition_flags",
        "price_flags",
        "volume_type",
        "records_back",
    ] {
        assert!(
            !cols.contains(&flag.to_string()),
            "stock trade_quote must not carry gRPC-absent flag column {flag}; got {cols:?}"
        );
    }
    for cid in ["expiration", "strike", "right"] {
        assert!(
            !cols.contains(&cid.to_string()),
            "stock trade_quote must not carry contract-id column {cid}; got {cols:?}"
        );
    }
    // The columns the wire DID send are present.
    for kept in ["ms_of_day", "quote_ms_of_day", "bid", "ask", "price"] {
        assert!(
            cols.contains(&kept.to_string()),
            "missing {kept} in {cols:?}"
        );
    }
    // Polars frame agrees.
    let df = ticks.as_slice().to_polars_projected(&present).unwrap();
    assert_eq!(
        polars_columns(&df),
        cols,
        "arrow/polars column sets diverge"
    );
    assert_eq!(df.height(), ticks.len());
}

/// An OPTION `trade` response also omits the four flag columns (the gRPC
/// wire never sends them), but KEEPS the contract-identity trio the server
/// injected. The projected `TradeTick` frame reflects exactly that.
#[test]
fn option_trade_keeps_contract_id_drops_flags() {
    let table = load_data_table("option_history_trade");
    let present = presence_of::<TradeTick>(&table);
    let ticks: Vec<TradeTick> = decode_capture(
        "option_history_trade",
        thetadatadx::decode::decode_response::<TradeTick>,
    )
    .expect("TradeTick rows decode");

    let batch = ticks.as_slice().to_arrow_projected(&present).unwrap();
    let cols = arrow_columns(&batch);

    for cid in ["expiration", "strike", "right"] {
        assert!(
            cols.contains(&cid.to_string()),
            "option trade must keep contract-id column {cid}; got {cols:?}"
        );
    }
    for flag in [
        "condition_flags",
        "price_flags",
        "volume_type",
        "records_back",
    ] {
        assert!(
            !cols.contains(&flag.to_string()),
            "no gRPC trade response carries flag column {flag}; got {cols:?}"
        );
    }
}

/// The option `trade_quote` wildcard response keeps the contract-id trio.
#[test]
fn option_trade_quote_keeps_contract_id() {
    let table = load_data_table("option_history_trade_quote");
    let present = presence_of::<TradeQuoteTick>(&table);
    let ticks: Vec<TradeQuoteTick> = decode_capture(
        "option_history_trade_quote",
        thetadatadx::decode::decode_response::<TradeQuoteTick>,
    )
    .expect("TradeQuoteTick rows decode");

    let cols = arrow_columns(&ticks.as_slice().to_arrow_projected(&present).unwrap());
    for cid in ["expiration", "strike", "right"] {
        assert!(cols.contains(&cid.to_string()), "missing {cid} in {cols:?}");
    }
}

// ── The response's constant `symbol` (root) rides as the leading column ───
//
// Option + index endpoints send a `symbol` header constant across the
// response; the flat POD tick structs can't hold a per-row `String`, so the
// decode carries it once on the `ColumnPresence` and the projected builders
// broadcast it as the first column. Stock endpoints send no `symbol` header.
// These tests drive the same presence the decode seam builds — the wire
// header set plus the response's root read through the public
// `extract_text_column` (the alias-aware `root` <- `symbol` lookup).

/// The presence the decode seam builds for `table`: the wire's column set plus
/// the response's constant `symbol` (root) when the wire carried one.
fn presence_with_symbol<T: WireColumns>(table: &proto::DataTable) -> ColumnPresence {
    let present = presence_of::<T>(table);
    match decode::extract_text_column(table, "root")
        .into_iter()
        .flatten()
        .next()
    {
        Some(symbol) => present.with_symbol(symbol),
        None => present,
    }
}

/// The values of the `symbol` column in a projected batch, or `None` when the
/// batch carries no `symbol` column.
fn symbol_column(batch: &arrow_array::RecordBatch) -> Option<Vec<String>> {
    let idx = batch.schema().index_of("symbol").ok()?;
    use arrow_array::Array as _;
    let arr = batch
        .column(idx)
        .as_any()
        .downcast_ref::<arrow_array::StringArray>()
        .expect("symbol column is Utf8");
    Some((0..arr.len()).map(|i| arr.value(i).to_string()).collect())
}

/// An `option_history_trade` response carries a constant `symbol` (root); the
/// projected frame prepends a `symbol` Utf8 column valued on every row, first
/// in schema order to match the wire header layout.
#[test]
fn option_trade_broadcasts_symbol_as_leading_column() {
    let table = load_data_table("option_history_trade");
    let present = presence_with_symbol::<TradeTick>(&table);
    let ticks: Vec<TradeTick> = decode_capture(
        "option_history_trade",
        thetadatadx::decode::decode_response::<TradeTick>,
    )
    .expect("TradeTick rows decode");

    let batch = ticks.as_slice().to_arrow_projected(&present).unwrap();
    let cols = arrow_columns(&batch);
    assert_eq!(
        cols.first().map(String::as_str),
        Some("symbol"),
        "symbol must be the leading column; got {cols:?}"
    );
    let values = symbol_column(&batch).expect("symbol column present");
    assert_eq!(values.len(), ticks.len(), "symbol broadcast to every row");
    assert!(
        values.iter().all(|v| v == "SPY"),
        "symbol value must be the queried root on every row; got {values:?}"
    );

    // Polars agrees on the column set (symbol first).
    let df = ticks.as_slice().to_polars_projected(&present).unwrap();
    assert_eq!(
        polars_columns(&df),
        cols,
        "arrow/polars column sets diverge"
    );
    assert_eq!(df.height(), ticks.len());
}

/// A wildcard option `trade_quote` response also broadcasts `symbol` first,
/// alongside the contract-identity trio that varies per contract.
#[test]
fn option_trade_quote_broadcasts_symbol() {
    let table = load_data_table("option_history_trade_quote");
    let present = presence_with_symbol::<TradeQuoteTick>(&table);
    let ticks: Vec<TradeQuoteTick> = decode_capture(
        "option_history_trade_quote",
        thetadatadx::decode::decode_response::<TradeQuoteTick>,
    )
    .expect("TradeQuoteTick rows decode");

    let batch = ticks.as_slice().to_arrow_projected(&present).unwrap();
    let cols = arrow_columns(&batch);
    assert_eq!(
        cols.first().map(String::as_str),
        Some("symbol"),
        "got {cols:?}"
    );
    let values = symbol_column(&batch).expect("symbol column present");
    assert!(
        !values.is_empty() && values.iter().all(|v| v == &values[0]),
        "symbol constant across a wildcard response; got {values:?}"
    );
    // The contract-id trio still rides after the symbol.
    for cid in ["expiration", "strike", "right"] {
        assert!(cols.contains(&cid.to_string()), "missing {cid} in {cols:?}");
    }
}

/// `OptionContract` (the `option_list_contracts` tick) already owns a per-row
/// `symbol` column. Even when the decode attaches a broadcast root, its
/// projected frame must carry EXACTLY ONE `symbol` column — its per-row one —
/// not a duplicate broadcast field.
#[test]
fn option_contract_projects_exactly_one_symbol_column() {
    use thetadatadx::OptionContract;
    // The shape the decode seam builds: the tick's own schema columns present,
    // plus a broadcast root attached (as it would be off the `symbol` header).
    let present =
        ColumnPresence::from_names(["symbol", "expiration", "strike", "right"]).with_symbol("SPY");
    let empty: Vec<OptionContract> = Vec::new();

    let cols = arrow_columns(&empty.as_slice().to_arrow_projected(&present).unwrap());
    assert_eq!(
        cols.iter().filter(|c| c.as_str() == "symbol").count(),
        1,
        "OptionContract must carry exactly one (per-row) symbol column; got {cols:?}"
    );
    // Polars agrees.
    let dcols = polars_columns(&empty.as_slice().to_polars_projected(&present).unwrap());
    assert_eq!(
        dcols.iter().filter(|c| c.as_str() == "symbol").count(),
        1,
        "polars OptionContract must carry exactly one symbol column; got {dcols:?}"
    );
}

/// A multi-symbol snapshot response carries a per-row-varying `symbol` column
/// (`stock_snapshot_quote(["AAPL","MSFT","SPY"])`). The projected frame emits a
/// real per-row `symbol` column — the wire values, one per row — so each row is
/// attributable to its underlying, rather than dropping the column silently.
#[test]
fn multi_symbol_snapshot_projects_per_row_symbol_column() {
    // The quote columns a multi-symbol snapshot's wire carries (no `date`),
    // plus the per-row roots the seam reads off the varying `symbol` column.
    let present = ColumnPresence::from_names([
        "ms_of_day",
        "bid_size",
        "bid_exchange",
        "bid",
        "bid_condition",
        "ask_size",
        "ask_exchange",
        "ask",
        "ask_condition",
    ])
    .with_symbols(["AAPL", "MSFT", "SPY"]);
    let quote = |bid: f64, ask: f64| QuoteTick {
        ms_of_day: 1,
        bid_size: 1,
        bid_exchange: 1,
        has_bid_exchange: true,
        bid,
        bid_condition: 0,
        has_bid_condition: true,
        ask_size: 1,
        ask_exchange: 1,
        has_ask_exchange: true,
        ask,
        ask_condition: 0,
        has_ask_condition: true,
        date: 0,
        expiration: 0,
        strike: 0.0,
        right: '\0',
    };
    let ticks = vec![quote(1.0, 2.0), quote(3.0, 4.0), quote(5.0, 6.0)];

    let batch = ticks.as_slice().to_arrow_projected(&present).unwrap();
    let cols = arrow_columns(&batch);
    assert_eq!(
        cols.first().map(String::as_str),
        Some("symbol"),
        "symbol must be the leading column; got {cols:?}"
    );
    assert_eq!(
        cols.iter().filter(|c| c.as_str() == "symbol").count(),
        1,
        "exactly one symbol column; got {cols:?}"
    );
    let values = symbol_column(&batch).expect("symbol column present");
    assert_eq!(
        values,
        vec!["AAPL", "MSFT", "SPY"],
        "each row must carry its own wire symbol, not a broadcast",
    );

    // Polars agrees on the column set and the per-row values.
    let df = ticks.as_slice().to_polars_projected(&present).unwrap();
    assert_eq!(
        polars_columns(&df),
        cols,
        "arrow/polars column sets diverge"
    );
    assert_eq!(df.height(), ticks.len());
}

/// A single-symbol snapshot keeps the constant-broadcast path: one root value
/// repeated on every row (no regression from the per-row addition).
#[test]
fn single_symbol_snapshot_still_broadcasts_constant() {
    let present = ColumnPresence::from_names(["ms_of_day", "bid", "ask"]).with_symbol("AAPL");
    let quote = QuoteTick {
        ms_of_day: 1,
        bid_size: 0,
        bid_exchange: 0,
        has_bid_exchange: true,
        bid: 1.0,
        bid_condition: 0,
        has_bid_condition: true,
        ask_size: 0,
        ask_exchange: 0,
        has_ask_exchange: true,
        ask: 2.0,
        ask_condition: 0,
        has_ask_condition: true,
        date: 0,
        expiration: 0,
        strike: 0.0,
        right: '\0',
    };
    let ticks = vec![quote, quote];
    let batch = ticks.as_slice().to_arrow_projected(&present).unwrap();
    let values = symbol_column(&batch).expect("symbol column present");
    assert_eq!(
        values,
        vec!["AAPL", "AAPL"],
        "constant symbol must broadcast to every row",
    );
}

/// A stock response carries no `symbol` header — the projected frame gains no
/// `symbol` column.
#[test]
fn stock_trade_quote_has_no_symbol_column() {
    let table = load_data_table("stock_history_trade_quote");
    let present = presence_with_symbol::<TradeQuoteTick>(&table);
    let ticks: Vec<TradeQuoteTick> = decode_capture(
        "stock_history_trade_quote",
        thetadatadx::decode::decode_response::<TradeQuoteTick>,
    )
    .expect("TradeQuoteTick rows decode");

    let batch = ticks.as_slice().to_arrow_projected(&present).unwrap();
    assert!(
        symbol_column(&batch).is_none(),
        "stock response must not carry a symbol column; got {:?}",
        arrow_columns(&batch)
    );
    assert!(present.symbol().is_none(), "no symbol on a stock presence");
}

// ── Symptom 2: equity responses omit the contract-identity trio ───────────

/// A stock EOD response carries no contract-identity trio — the projected
/// `EodTick` frame omits `expiration` / `strike` / `right`.
#[test]
fn stock_eod_projects_out_contract_id() {
    let table = load_data_table("stock_history_eod");
    let present = presence_of::<EodTick>(&table);
    let ticks: Vec<EodTick> = decode_capture(
        "stock_history_eod",
        thetadatadx::decode::decode_response::<EodTick>,
    )
    .expect("EodTick rows decode");

    let batch = ticks.as_slice().to_arrow_projected(&present).unwrap();
    let cols = arrow_columns(&batch);
    for cid in ["expiration", "strike", "right"] {
        assert!(
            !cols.contains(&cid.to_string()),
            "stock EOD must not carry contract-id column {cid}; got {cols:?}"
        );
    }
    // The EOD wire sends one `created` Timestamp that the schema splits into
    // `created_ms_of_day` (time) AND `date` (YYYYMMDD). Both must survive the
    // projection: the ms-of-day field claims the header and `date` rides the
    // same column, so the trading day is not lost. Without `date` the four
    // rows are indistinguishable (their `created_ms_of_day` is a ~17:1x ET
    // near-constant).
    assert!(
        cols.contains(&"created_ms_of_day".to_string()),
        "got {cols:?}"
    );
    assert!(
        cols.contains(&"date".to_string()),
        "stock EOD must keep the trading `date` split from the `created` Timestamp; got {cols:?}"
    );
    // The `date` column carries the distinct trading days, not a constant.
    use arrow_array::Array as _;
    let date_idx = batch.schema().index_of("date").unwrap();
    let dates = batch
        .column(date_idx)
        .as_any()
        .downcast_ref::<arrow_array::Int32Array>()
        .expect("date column is Int32");
    let values: Vec<i32> = (0..dates.len()).map(|i| dates.value(i)).collect();
    assert_eq!(
        values,
        vec![20240102, 20240103, 20240104, 20240105],
        "date column must carry the distinct YYYYMMDD trading days"
    );
    assert!(
        values.windows(2).all(|w| w[0] != w[1]),
        "dates must differ across rows; got {values:?}"
    );
    // But the EOD data columns the wire sent are all present.
    for kept in [
        "open", "high", "low", "close", "volume", "count", "bid", "ask",
    ] {
        assert!(
            cols.contains(&kept.to_string()),
            "missing {kept} in {cols:?}"
        );
    }
}

// ── Per-response, not per-type: the same tick type projects differently ───
//
// `stock_snapshot_trade` sends a 6-column subset while `stock_history_trade`
// sends 8 columns, and `index_snapshot_market_value` drops `market_bid` /
// `market_ask` that stock/option market_value carry. No capture fixtures
// exist for these offline, so drive the projection from the documented wire
// header lists directly: `present_columns(headers)` is a pure function of
// the header set, and `to_arrow_projected` on an (empty) slice emits exactly
// that projected schema — keyed on the wire headers, not a static per-type
// column list.

fn present_columns_for<T: WireColumns>(headers: &[&str]) -> ColumnPresence {
    T::present_columns(headers)
}

/// Column set the projected frame would carry for `headers`, taken from the
/// projected schema on an empty slice (row values are irrelevant to the
/// column set).
fn projected_columns<T>(headers: &[&str]) -> Vec<String>
where
    [T]: TicksArrowExt,
    T: WireColumns,
{
    let present = present_columns_for::<T>(headers);
    let empty: Vec<T> = Vec::new();
    arrow_columns(&empty.as_slice().to_arrow_projected(&present).unwrap())
}

/// `stock_snapshot_trade` sends only `timestamp,symbol,sequence,size,
/// condition,price` — the projected `TradeTick` frame carries none of the
/// `ext_condition1..4`, `exchange`, or flag columns a full trade row has.
#[test]
fn stock_snapshot_trade_projects_six_column_subset() {
    let cols = projected_columns::<TradeTick>(&[
        "timestamp",
        "symbol",
        "sequence",
        "size",
        "condition",
        "price",
    ]);

    // Present: the columns the wire sent (timestamp aliases to ms_of_day).
    for kept in ["ms_of_day", "sequence", "size", "condition", "price"] {
        assert!(
            cols.contains(&kept.to_string()),
            "missing {kept} in {cols:?}"
        );
    }
    // Absent: everything the snapshot omits.
    for dropped in [
        "ext_condition1",
        "ext_condition2",
        "ext_condition3",
        "ext_condition4",
        "exchange",
        "condition_flags",
        "price_flags",
        "volume_type",
        "records_back",
        "expiration",
        "strike",
        "right",
    ] {
        assert!(
            !cols.contains(&dropped.to_string()),
            "snapshot trade must not carry {dropped}; got {cols:?}"
        );
    }
}

/// `index_snapshot_market_value` omits `market_bid` / `market_ask` (the
/// index wire has no book), while stock/option market_value carry them. The
/// projection drops them for the index subset but keeps them for the full
/// shape — same tick type, different per-response column set.
#[test]
fn index_snapshot_market_value_drops_bid_ask() {
    let full = projected_columns::<thetadatadx::MarketValueTick>(&[
        "timestamp",
        "symbol",
        "market_bid",
        "market_ask",
        "market_price",
    ]);
    assert!(full.contains(&"market_bid".to_string()), "got {full:?}");
    assert!(full.contains(&"market_ask".to_string()), "got {full:?}");

    let index =
        projected_columns::<thetadatadx::MarketValueTick>(&["timestamp", "symbol", "market_price"]);
    assert!(index.contains(&"market_price".to_string()), "got {index:?}");
    for dropped in ["market_bid", "market_ask"] {
        assert!(
            !index.contains(&dropped.to_string()),
            "index market_value must not carry {dropped}; got {index:?}"
        );
    }
}

/// `calendar_open_today` sends `type,open,close` with no `date` column. The
/// hand-written parser maps `type` to `status`; the
/// projected frame must carry those decoded fields plus the two session times
/// and must not fabricate `date`.
#[test]
fn calendar_open_today_projects_v3_fields_from_fixture() {
    let table = load_data_table("calendar_open_today");
    let present = presence_of::<CalendarDay>(&table);
    let days: Vec<CalendarDay> = decode_capture(
        "calendar_open_today",
        thetadatadx::decode::decode_response::<CalendarDay>,
    )
    .expect("CalendarDay rows decode");

    let batch = days.as_slice().to_arrow_projected(&present).unwrap();
    let cols = arrow_columns(&batch);
    assert_eq!(cols, ["open_time", "close_time", "status"]);

    let df = days.as_slice().to_polars_projected(&present).unwrap();
    assert_eq!(
        polars_columns(&df),
        cols,
        "arrow/polars column sets diverge"
    );
    assert_eq!(df.height(), days.len());
}

/// `calendar_year` includes `date` along with the same v3 day-type and
/// session-time columns. Pin the pure header mapping so the date-bearing
/// calendar shape does not regress to a date-only projection.
#[test]
fn calendar_year_headers_project_all_v3_fields() {
    let cols = projected_columns::<CalendarDay>(&["date", "type", "open", "close"]);
    assert_eq!(cols, ["date", "open_time", "close_time", "status"]);
}

// ── The full (hand-built) path is unchanged ───────────────────────────────

/// `to_arrow` (no presence) still emits the complete schema — the
/// hand-built-slice default a caller who never touched the wire relies on.
#[test]
fn full_to_arrow_still_emits_every_column() {
    let ticks = vec![TradeTick {
        ms_of_day: 1,
        sequence: 2,
        ext_condition1: 0,
        has_ext_condition1: true,
        ext_condition2: 0,
        has_ext_condition2: true,
        ext_condition3: 0,
        has_ext_condition3: true,
        ext_condition4: 0,
        has_ext_condition4: true,
        condition: 0,
        has_condition: true,
        size: 5,
        exchange: 7,
        has_exchange: true,
        price: 1.0,
        condition_flags: 0,
        price_flags: 0,
        volume_type: 0,
        records_back: 0,
        date: 20240101,
        expiration: 0,
        strike: 0.0,
        right: '\0',
    }];
    let cols = arrow_columns(&ticks.as_slice().to_arrow().unwrap());
    // Full schema carries the flags and the contract-id trio unconditionally.
    for every in [
        "condition_flags",
        "price_flags",
        "volume_type",
        "records_back",
        "expiration",
        "strike",
        "right",
    ] {
        assert!(
            cols.contains(&every.to_string()),
            "missing {every} in {cols:?}"
        );
    }
}

/// A response whose wire headers resolve to zero schema columns has an empty
/// `ColumnPresence`. The projected builders must still succeed — a 0-column
/// frame that keeps its row count — not error. Arrow's plain
/// `RecordBatch::try_new` cannot infer a row count from zero columns, so the
/// builder pins it via `try_new_with_options`. Polars carries the height in
/// `DataFrame::new(height, cols)` already.
#[test]
fn empty_presence_projects_to_zero_columns_keeping_rows() {
    let ticks = vec![
        TradeTick {
            ms_of_day: 1,
            sequence: 2,
            ext_condition1: 0,
            has_ext_condition1: true,
            ext_condition2: 0,
            has_ext_condition2: true,
            ext_condition3: 0,
            has_ext_condition3: true,
            ext_condition4: 0,
            has_ext_condition4: true,
            condition: 0,
            has_condition: true,
            size: 5,
            exchange: 7,
            has_exchange: true,
            price: 1.0,
            condition_flags: 0,
            price_flags: 0,
            volume_type: 0,
            records_back: 0,
            date: 20240101,
            expiration: 0,
            strike: 0.0,
            right: '\0',
        };
        3
    ];
    let empty = ColumnPresence::default();
    assert!(empty.is_empty());

    let batch = ticks
        .as_slice()
        .to_arrow_projected(&empty)
        .expect("empty presence must not error");
    assert_eq!(batch.num_columns(), 0, "empty presence -> zero columns");
    assert_eq!(batch.num_rows(), 3, "zero-column batch keeps its row count");

    let df = ticks
        .as_slice()
        .to_polars_projected(&empty)
        .expect("empty presence must not error");
    assert_eq!(df.width(), 0, "empty presence -> zero columns");
    assert_eq!(df.height(), 3, "zero-column frame keeps its height");
}
