//! Latency / throughput statistics from measured samples only.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct LatencyStats {
    pub samples: usize,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub p999_us: u64,
    pub mean_us: u64,
    pub min_us: u64,
    pub max_us: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResourceSample {
    /// Gateway process RSS from /proc/<pid>/status (kB), if available.
    pub gateway_rss_kb: Option<u64>,
    /// Gateway voluntary + involuntary context switches delta when sampled.
    pub gateway_cpu_jiffies: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunResult {
    pub transport: String,
    pub workload: String,
    pub concurrency: u32,
    pub iterations_per_worker: u32,
    pub init_time_us: Option<u64>,
    pub first_query_us: Option<u64>,
    pub warm: LatencyStats,
    pub qps: f64,
    pub wall_secs: f64,
    pub errors: u64,
    pub expect_error: bool,
    pub resources: Option<ResourceSample>,
    pub notes: Vec<String>,
}

pub fn percentile_us(sorted_ns: &[u64], p: f64) -> u64 {
    if sorted_ns.is_empty() {
        return 0;
    }
    let rank = ((p / 100.0) * (sorted_ns.len() as f64 - 1.0)).round() as usize;
    let idx = rank.min(sorted_ns.len() - 1);
    sorted_ns[idx] / 1_000
}

pub fn summarize(latencies_ns: &mut [u64]) -> LatencyStats {
    latencies_ns.sort_unstable();
    let samples = latencies_ns.len();
    if samples == 0 {
        return LatencyStats {
            samples: 0,
            p50_us: 0,
            p95_us: 0,
            p99_us: 0,
            p999_us: 0,
            mean_us: 0,
            min_us: 0,
            max_us: 0,
        };
    }
    let sum: u128 = latencies_ns.iter().map(|&v| v as u128).sum();
    let mean_ns = (sum / samples as u128) as u64;
    LatencyStats {
        samples,
        p50_us: percentile_us(latencies_ns, 50.0),
        p95_us: percentile_us(latencies_ns, 95.0),
        p99_us: percentile_us(latencies_ns, 99.0),
        p999_us: percentile_us(latencies_ns, 99.9),
        mean_us: mean_ns / 1_000,
        min_us: latencies_ns[0] / 1_000,
        max_us: latencies_ns[samples - 1] / 1_000,
    }
}
