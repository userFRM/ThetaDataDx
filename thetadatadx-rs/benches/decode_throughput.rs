//! Decode time per row on a recorded response.
//!
//! The fixture is the first four chunks, byte for byte as the upstream sent
//! them, of `option_history_quote` for the whole SPY chain expiring
//! 2024-06-14 (every strike, both rights, 10-second interval) on that date:
//! chain-shaped rows whose symbol, expiration and right arrive as text.
//!
//! `in_place` decodes the chunks as a request does, from compressed bytes to
//! typed rows. `data_table` decompresses each chunk and builds and drops its
//! generic `DataTable`, as a request did before parsing the table into typed
//! rows, so it is a floor under the old decode's cost rather than all of it.
//! Criterion reports both as rows per second.
//!
//! Run: `cargo bench -p thetadatadx-rs --features __internal --bench decode_throughput`

use std::hint::black_box;

use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use prost::Message;
use thetadatadx::QuoteTick;
use thetadatadx::decode::{decode_data_table, decode_response};
use thetadatadx::wire::ResponseData;

fn decode_throughput(c: &mut Criterion) {
    let mut bytes: &[u8] = include_bytes!("fixtures/option_history_quote_chain.pb");
    let mut chunks = Vec::new();
    while !bytes.is_empty() {
        chunks.push(ResponseData::decode_length_delimited(&mut bytes).expect("recorded chunk"));
    }
    let rows = decode_response::<QuoteTick>(chunks.clone())
        .expect("the recording decodes")
        .len();

    let mut group = c.benchmark_group("decode/option_history_quote_chain");
    group.throughput(Throughput::Elements(rows as u64));
    group.bench_function("in_place", |b| {
        b.iter_batched(
            || chunks.clone(),
            |chunks| black_box(decode_response::<QuoteTick>(chunks)),
            BatchSize::SmallInput,
        );
    });
    group.bench_function("data_table", |b| {
        b.iter_batched(
            || chunks.clone(),
            |chunks| {
                for mut chunk in chunks {
                    black_box(decode_data_table(&mut chunk).expect("a recorded chunk decodes"));
                }
            },
            BatchSize::SmallInput,
        );
    });
    group.finish();
}

criterion_group!(benches, decode_throughput);
criterion_main!(benches);
