//! Aggregate worker outcomes into a [`RunResult`].

use crate::stats::{summarize, RequestCounters, RunResult, WorkerOutcome};

pub struct AggregateInput<'a> {
    pub transport: &'a str,
    pub workload: &'a str,
    pub concurrency: u32,
    pub iterations_per_worker: u32,
    pub duration_secs: u64,
    pub init_time_us: Option<u64>,
    pub first_query_us: Option<u64>,
    pub wall_secs: f64,
    pub expect_error: bool,
    pub resources: Option<crate::stats::ResourceSample>,
    pub base_notes: Vec<String>,
    pub workers: Vec<Result<WorkerOutcome, String>>,
}

pub fn aggregate(input: AggregateInput<'_>) -> RunResult {
    let workers_started = input.workers.len() as u32;
    let mut all = Vec::new();
    let mut counters = RequestCounters::default();
    let mut notes = input.base_notes;
    let mut workers_finished = 0u32;

    for w in input.workers {
        workers_finished = workers_finished.saturating_add(1);
        match w {
            Ok(mut outcome) => {
                counters.merge(&outcome.counters);
                all.append(&mut outcome.samples_ns);
                for n in outcome.error_notes {
                    if notes.len() < 8 {
                        notes.push(n);
                    }
                }
            }
            Err(e) => {
                // Worker died before/during setup (connection refused, etc.).
                // Count as one failed attempt so high-c saturation is visible.
                counters.attempted = counters.attempted.saturating_add(1);
                counters.completed = counters.completed.saturating_add(1);
                counters.failed = counters.failed.saturating_add(1);
                if notes.len() < 8 {
                    notes.push(format!("worker setup/abort: {e}"));
                }
            }
        }
    }

    let warm = summarize(&mut all);
    let qps = if input.wall_secs > 0.0 {
        counters.success as f64 / input.wall_secs
    } else {
        0.0
    };
    let success_rate = if counters.attempted > 0 {
        counters.success as f64 / counters.attempted as f64
    } else {
        0.0
    };
    let sample_completion_pct = if input.duration_secs == 0 && input.iterations_per_worker > 0 {
        let intended =
            (input.concurrency as u64).saturating_mul(input.iterations_per_worker as u64);
        if intended > 0 {
            Some((warm.samples as f64) * 100.0 / intended as f64)
        } else {
            None
        }
    } else {
        None
    };
    let sustained_concurrency = if warm.samples > 0 && warm.mean_us > 0 && input.wall_secs > 0.0 {
        Some(qps * (warm.mean_us as f64) / 1_000_000.0)
    } else {
        None
    };

    if let Some(pct) = sample_completion_pct {
        if pct < 95.0 {
            notes.push(format!(
                "incomplete samples: {pct:.1}% of intended (c×iters); do not treat QPS as full-load"
            ));
        }
    }
    if counters.failed > 0 {
        notes.push(format!(
            "request counters: attempted={} completed={} success={} failed={}",
            counters.attempted, counters.completed, counters.success, counters.failed
        ));
    }

    RunResult {
        transport: input.transport.into(),
        workload: input.workload.into(),
        concurrency: input.concurrency,
        iterations_per_worker: input.iterations_per_worker,
        duration_secs: input.duration_secs,
        init_time_us: input.init_time_us,
        first_query_us: input.first_query_us,
        warm,
        qps,
        wall_secs: input.wall_secs,
        errors: counters.failed,
        attempted: counters.attempted,
        completed: counters.completed,
        success: counters.success,
        failed: counters.failed,
        workers_started,
        workers_finished,
        success_rate,
        sample_completion_pct,
        sustained_concurrency,
        expect_error: input.expect_error,
        resources: input.resources,
        notes,
    }
}

/// Classify a reqwest / anyhow error for root-cause notes.
pub fn classify_http_err(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "client: timeout".into()
    } else if err.is_connect() {
        "client: connect".into()
    } else if err.is_request() {
        format!("client: request ({err})")
    } else if err.is_body() {
        format!("client: body ({err})")
    } else if err.is_decode() {
        format!("client: decode ({err})")
    } else {
        format!("client: {err}")
    }
}

pub fn classify_status(code: u16) -> String {
    match code {
        429 => "gateway: 429 rate limited / auth lockout".into(),
        503 => "gateway: 503 unavailable".into(),
        400 => "gateway: 400 (query/pool/auth error body)".into(),
        401 | 403 => format!("gateway: {code} auth"),
        413 | 54000 => "gateway: size limit".into(),
        s if (500..600).contains(&s) => format!("gateway: {s}"),
        s => format!("gateway: HTTP {s}"),
    }
}
