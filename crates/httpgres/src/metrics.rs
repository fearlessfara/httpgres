//! Prometheus metrics installer with latency-oriented histogram buckets.
//!
//! Buckets are tuned for microsecond–second gateway/pool/DB stage timings.
//! See `docs/metrics.md` for metric semantics (what each duration includes).

use metrics_exporter_prometheus::{Matcher, PrometheusBuilder, PrometheusHandle};
use std::sync::OnceLock;

static HANDLE: OnceLock<PrometheusHandle> = OnceLock::new();

/// Suggested request / stage latency buckets (seconds), µs-resolute at the low end.
pub const LATENCY_BUCKETS_SECONDS: &[f64] = &[
    0.000_001,  // 1 µs
    0.000_002,  // 2 µs
    0.000_005,  // 5 µs
    0.000_010,  // 10 µs
    0.000_020,  // 20 µs
    0.000_030,  // 30 µs
    0.000_050,  // 50 µs
    0.000_075,  // 75 µs
    0.000_100,  // 100 µs
    0.000_150,  // 150 µs
    0.000_200,  // 200 µs
    0.000_300,  // 300 µs
    0.000_500,  // 500 µs
    0.000_750,  // 750 µs
    0.001,      // 1 ms
    0.002,      // 2 ms
    0.005,      // 5 ms
    0.010,      // 10 ms
    0.020,      // 20 ms
    0.050,      // 50 ms
    0.100,      // 100 ms
    0.250,      // 250 ms
    0.500,      // 500 ms
    1.0,        // 1 s
    2.0,        // 2 s
    5.0,        // 5 s
    10.0,       // 10 s
    30.0,       // 30 s
];

/// Response / request size buckets (bytes).
pub const BYTES_BUCKETS: &[f64] = &[
    64.0,
    256.0,
    1_024.0,
    4_096.0,
    16_384.0,
    65_536.0,
    262_144.0,
    1_048_576.0,
    4_194_304.0,
    16_777_216.0,
];

pub fn install_prometheus() -> anyhow::Result<()> {
    if HANDLE.get().is_some() {
        return Ok(());
    }
    let mut builder = PrometheusBuilder::new().set_buckets(LATENCY_BUCKETS_SECONDS)?;

    // Size histograms use byte buckets rather than latency buckets.
    for name in ["httpgres_response_bytes", "httpgres_request_bytes"] {
        builder = builder.set_buckets_for_metric(Matcher::Full(name.to_string()), BYTES_BUCKETS)?;
    }

    let handle = builder.install_recorder()?;
    let _ = HANDLE.set(handle);
    Ok(())
}

pub fn render() -> String {
    HANDLE
        .get()
        .map(|h| h.render())
        .unwrap_or_else(|| "# prometheus recorder not installed\n".into())
}
