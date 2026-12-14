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
    /// Gateway process RSS (kB) at end of the run, if available.
    pub gateway_rss_kb: Option<u64>,
    /// Absolute CPU time units at end of the run (Linux jiffies or `ps` centiseconds).
    pub gateway_cpu_jiffies: Option<u64>,
    /// CPU time units consumed during the measured window (end − start), if both samples exist.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway_cpu_delta: Option<u64>,
    /// `gateway_cpu_delta / samples` when both are known. Units match `gateway_cpu_jiffies`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_units_per_request: Option<f64>,
    /// Peak RSS observed across start/end samples (kB).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_rss_kb: Option<u64>,
}

/// Per-request outcome counters. Workers stay alive after failures; these are
/// request-level (not worker-death) counts.
#[derive(Debug, Clone, Default, Serialize)]
pub struct RequestCounters {
    /// Requests started (timer armed).
    pub attempted: u64,
    /// Requests that finished with a transport-level outcome (HTTP response or
    /// classified client/PG error). Always >= success + failed for HTTP paths.
    pub completed: u64,
    /// Outcomes counted as successes for latency/QPS (2xx, or expected errors).
    pub success: u64,
    /// Outcomes counted as failures.
    pub failed: u64,
}

impl RequestCounters {
    pub fn record_success(&mut self) {
        self.attempted = self.attempted.saturating_add(1);
        self.completed = self.completed.saturating_add(1);
        self.success = self.success.saturating_add(1);
    }

    pub fn record_failure(&mut self) {
        self.attempted = self.attempted.saturating_add(1);
        self.completed = self.completed.saturating_add(1);
        self.failed = self.failed.saturating_add(1);
    }

    pub fn merge(&mut self, other: &Self) {
        self.attempted = self.attempted.saturating_add(other.attempted);
        self.completed = self.completed.saturating_add(other.completed);
        self.success = self.success.saturating_add(other.success);
        self.failed = self.failed.saturating_add(other.failed);
    }
}

/// Aggregate from one worker task (keeps going after request failures).
#[derive(Debug, Default)]
pub struct WorkerOutcome {
    pub samples_ns: Vec<u64>,
    pub counters: RequestCounters,
    /// First few error messages for notes (root-cause breadcrumbs).
    pub error_notes: Vec<String>,
}

impl WorkerOutcome {
    pub fn push_success(&mut self, latency_ns: u64) {
        self.counters.record_success();
        self.samples_ns.push(latency_ns);
    }

    pub fn push_failure(&mut self, note: impl Into<String>) {
        self.counters.record_failure();
        if self.error_notes.len() < 2 {
            self.error_notes.push(note.into());
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RunResult {
    pub transport: String,
    pub workload: String,
    pub concurrency: u32,
    pub iterations_per_worker: u32,
    /// Wall-clock target for sustained runs (`--duration-secs`); 0 = iteration mode.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub duration_secs: u64,
    pub init_time_us: Option<u64>,
    pub first_query_us: Option<u64>,
    pub warm: LatencyStats,
    /// Successful requests / wall_secs (not attempted).
    pub qps: f64,
    pub wall_secs: f64,
    /// Deprecated alias of `failed` (kept for older consumers). Prefer
    /// `attempted` / `completed` / `success` / `failed`.
    pub errors: u64,
    pub attempted: u64,
    pub completed: u64,
    pub success: u64,
    pub failed: u64,
    /// Workers that were spawned for this run.
    pub workers_started: u32,
    /// Workers that returned after the measurement loop (including those with
    /// only failures). Connection-setup failures that abort the worker early
    /// still count once the task finishes.
    pub workers_finished: u32,
    /// `success / attempted` when attempted > 0.
    pub success_rate: f64,
    /// `warm.samples / (concurrency * iterations)` in iteration mode; null when
    /// duration mode or iterations==0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_completion_pct: Option<f64>,
    /// Observed sustained concurrency ≈ successful requests / (wall_secs /
    /// mean latency) when samples exist; otherwise workers that produced ≥1
    /// success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sustained_concurrency: Option<f64>,
    pub expect_error: bool,
    pub resources: Option<ResourceSample>,
    pub notes: Vec<String>,
}

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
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
