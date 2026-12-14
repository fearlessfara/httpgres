//! Criterion microbenchmarks for hot helpers (not a substitute for httpgres-bench).
//!
//! Numbers are measured on the machine that runs `cargo bench`; they are not
//! copied into docs unless a human/script records them from Criterion output.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use std::time::Duration;

fn percentile_us(sorted_ns: &[u64], p: f64) -> u64 {
    if sorted_ns.is_empty() {
        return 0;
    }
    let rank = ((p / 100.0) * (sorted_ns.len() as f64 - 1.0)).round() as usize;
    let idx = rank.min(sorted_ns.len() - 1);
    sorted_ns[idx] / 1_000
}

fn bench_percentile(c: &mut Criterion) {
    let mut group = c.benchmark_group("stats_percentile");
    for n in [1_000usize, 10_000, 100_000] {
        let mut samples: Vec<u64> = (0..n as u64).map(|i| i * 1_000).collect();
        group.throughput(Throughput::Elements(n as u64));
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| {
                samples.sort_unstable();
                black_box(percentile_us(&samples, 99.0))
            })
        });
    }
    group.finish();
}

fn bench_ws_buffer_copy(c: &mut Criterion) {
    let mut group = c.benchmark_group("ws_buffer_copy");
    group.warm_up_time(Duration::from_millis(300));
    group.measurement_time(Duration::from_secs(2));
    // Frame sizes from the Phase 10 brief (plus 256 KiB stress).
    for size in [
        4 * 1024usize,
        8 * 1024,
        16 * 1024,
        32 * 1024,
        64 * 1024,
        256 * 1024,
    ] {
        let src = vec![0xABu8; size];
        group.throughput(Throughput::Bytes(size as u64));
        group.bench_with_input(BenchmarkId::new("to_vec", size), &size, |b, _| {
            b.iter(|| black_box(src[..].to_vec()))
        });
        group.bench_with_input(BenchmarkId::new("bytes_copy", size), &size, |b, _| {
            b.iter(|| black_box(bytes::Bytes::copy_from_slice(&src[..])))
        });
        // Mimics gateway/bridge path: fill BytesMut then split().freeze().
        group.bench_with_input(BenchmarkId::new("bytesmut_freeze", size), &size, |b, _| {
            b.iter(|| {
                let mut buf = bytes::BytesMut::with_capacity(size);
                buf.extend_from_slice(&src[..]);
                black_box(buf.split().freeze())
            })
        });
    }
    group.finish();
}

fn bench_json_int_encode(c: &mut Criterion) {
    let mut group = c.benchmark_group("json_int_encode");
    group.bench_function("itoa_i64", |b| {
        let mut buf = itoa::Buffer::new();
        b.iter(|| {
            let s = buf.format(black_box(9_223_372_036_854_775_807i64));
            black_box(s.len())
        })
    });
    group.bench_function("format_i64", |b| {
        b.iter(|| black_box(format!("{}", black_box(9_223_372_036_854_775_807i64)).len()))
    });
    group.finish();
}

criterion_group!(
    benches,
    bench_percentile,
    bench_ws_buffer_copy,
    bench_json_int_encode
);
criterion_main!(benches);
