//! Criterion smoke bench: verifies the harness crate builds and Criterion runs.
//!
//! This is intentionally tiny and does **not** replace the full multi-transport
//! `httpgres-bench` suite. Full numbers live in `docs/benchmarks.md`.

use criterion::{criterion_group, criterion_main, Criterion};
use std::hint::black_box;

fn percentile_us(sorted_ns: &[u64], p: f64) -> u64 {
    if sorted_ns.is_empty() {
        return 0;
    }
    let rank = ((p / 100.0) * (sorted_ns.len() as f64 - 1.0)).round() as usize;
    let idx = rank.min(sorted_ns.len() - 1);
    sorted_ns[idx] / 1_000
}

fn bench_percentile(c: &mut Criterion) {
    let mut samples: Vec<u64> = (0..10_000).map(|i| i * 1_000).collect();
    c.bench_function("percentile_p99_10k", |b| {
        b.iter(|| {
            samples.sort_unstable();
            black_box(percentile_us(&samples, 99.0))
        })
    });
}

criterion_group!(benches, bench_percentile);
criterion_main!(benches);
