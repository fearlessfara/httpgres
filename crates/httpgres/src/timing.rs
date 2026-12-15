//! Request-local stage timing for production telemetry.
//!
//! Durations use a monotonic clock ([`Instant`]). Values are aggregated on the
//! request path and recorded to Prometheus histograms / structured logs at
//! completion. Detailed fields are optional / sampled via [`TimingConfig`].

use std::time::{Duration, Instant};

use axum::http::{HeaderName, HeaderValue};

/// Operator-tunable timing behaviour.
#[derive(Debug, Clone, Copy, Default)]
pub struct TimingConfig {
    /// Emit HTTP `Server-Timing` (disabled by default).
    pub server_timing: bool,
    /// Always include microsecond stage fields in request logs.
    pub detailed_logs: bool,
    /// Sample rate for detailed stage logs when `detailed_logs` is false (0–100).
    pub detailed_sample_pct: u8,
    /// Log when total request duration exceeds this threshold (0 = off).
    pub slow_request_us: u64,
    /// Log when pool acquire wait exceeds this threshold (0 = off).
    pub slow_pool_us: u64,
    /// Log when gateway-exclusive processing exceeds this threshold (0 = off).
    pub slow_gateway_us: u64,
    /// Log when response encoding exceeds this threshold (0 = off).
    pub slow_encode_us: u64,
}

/// Accumulated stage durations for one request.
#[derive(Debug, Default, Clone)]
pub struct RequestTiming {
    pub total_us: u64,
    pub auth_us: u64,
    pub credential_us: u64,
    pub rate_limit_us: u64,
    pub pool_lookup_us: u64,
    pub pool_acquire_us: u64,
    pub pool_wait_us: u64,
    pub pool_connect_us: u64,
    pub prepare_us: u64,
    pub cache_lookup_us: u64,
    pub param_encode_us: u64,
    pub db_first_row_us: u64,
    pub db_stream_us: u64,
    pub encode_us: u64,
    pub commit_us: u64,
    pub rollback_us: u64,
    /// Non-overlapping approximation of gateway CPU work (excludes awaits on
    /// pool/DB where attributed). Documented as approximate when stages overlap.
    pub gateway_processing_us: u64,
    pub rows: u64,
    pub response_bytes: u64,
    pub request_bytes: u64,
    pub statement_cache_hit: Option<bool>,
    pub execution_strategy: Option<&'static str>,
}

impl RequestTiming {
    pub async fn execute<F: std::future::Future>(
        &mut self,
        config: &TimingConfig,
        future: F,
    ) -> F::Output {
        let detailed = config.server_timing
            || config.detailed_logs
            || config.detailed_sample_pct > 0
            || config.slow_encode_us > 0;
        let (result, stages) = httpgres_pool::measure_execution(detailed, future).await;
        self.record_db_stream(stages.waiting);
        self.record_prepare(stages.prepare);
        self.record_encode(stages.encode);
        result
    }

    pub fn record_auth(&mut self, d: Duration) {
        self.auth_us = self.auth_us.saturating_add(as_us(d));
    }

    pub fn record_pool_acquire(&mut self, d: Duration) {
        self.pool_acquire_us = self.pool_acquire_us.saturating_add(as_us(d));
    }

    pub fn record_encode(&mut self, d: Duration) {
        self.encode_us = self.encode_us.saturating_add(as_us(d));
    }

    pub fn record_db_stream(&mut self, d: Duration) {
        self.db_stream_us = self.db_stream_us.saturating_add(as_us(d));
    }

    pub fn record_prepare(&mut self, d: Duration) {
        self.prepare_us = self.prepare_us.saturating_add(as_us(d));
    }

    /// Gateway-exclusive estimate: total minus attributed wait/DB/stream time.
    ///
    /// This is an approximation when encode overlaps stream consumption.
    pub fn finalize_gateway_estimate(&mut self, total: Duration) {
        let wait = self
            .pool_acquire_us
            .saturating_add(self.db_stream_us)
            .saturating_add(self.db_first_row_us)
            // Preparation wait is already included in the suspended duration.
            .saturating_add(self.commit_us)
            .saturating_add(self.rollback_us);
        let total_us = as_us(total);
        self.total_us = total_us;
        self.gateway_processing_us = total_us.saturating_sub(wait);
    }

    pub fn record_histograms(&self, endpoint: &'static str, total: Duration) {
        let ep = endpoint;
        metrics::histogram!("httpgres_request_duration_seconds", "endpoint" => ep)
            .record(total.as_secs_f64());
        if self.auth_us > 0 {
            metrics::histogram!("httpgres_auth_duration_seconds", "endpoint" => ep)
                .record(us_to_secs(self.auth_us));
        }
        if self.pool_acquire_us > 0 {
            metrics::histogram!("httpgres_pool_acquire_duration_seconds", "endpoint" => ep)
                .record(us_to_secs(self.pool_acquire_us));
        }
        if self.pool_wait_us > 0 {
            metrics::histogram!("httpgres_pool_wait_duration_seconds", "endpoint" => ep)
                .record(us_to_secs(self.pool_wait_us));
        }
        if self.prepare_us > 0 {
            metrics::histogram!("httpgres_statement_prepare_duration_seconds", "endpoint" => ep)
                .record(us_to_secs(self.prepare_us));
        }
        if self.db_first_row_us > 0 {
            metrics::histogram!("httpgres_db_first_row_duration_seconds", "endpoint" => ep)
                .record(us_to_secs(self.db_first_row_us));
        }
        if self.db_stream_us > 0 {
            metrics::histogram!("httpgres_db_stream_duration_seconds", "endpoint" => ep)
                .record(us_to_secs(self.db_stream_us));
        }
        if self.encode_us > 0 {
            metrics::histogram!("httpgres_response_encode_duration_seconds", "endpoint" => ep)
                .record(us_to_secs(self.encode_us));
        }
        if self.gateway_processing_us > 0 {
            metrics::histogram!("httpgres_gateway_processing_duration_seconds", "endpoint" => ep)
                .record(us_to_secs(self.gateway_processing_us));
        }
        if self.commit_us > 0 {
            metrics::histogram!("httpgres_transaction_commit_duration_seconds", "endpoint" => ep)
                .record(us_to_secs(self.commit_us));
        }
        if self.rollback_us > 0 {
            metrics::histogram!("httpgres_transaction_rollback_duration_seconds", "endpoint" => ep)
                .record(us_to_secs(self.rollback_us));
        }
        if self.response_bytes > 0 {
            metrics::histogram!("httpgres_response_bytes", "endpoint" => ep)
                .record(self.response_bytes as f64);
        }
        if self.request_bytes > 0 {
            metrics::histogram!("httpgres_request_bytes", "endpoint" => ep)
                .record(self.request_bytes as f64);
        }
        if self.rows > 0 {
            metrics::counter!("httpgres_rows_returned_total", "endpoint" => ep)
                .increment(self.rows);
        }
    }

    /// Build a `Server-Timing` header value (milliseconds, W3C).
    pub fn server_timing_value(&self) -> Option<HeaderValue> {
        let mut parts = Vec::with_capacity(7);
        parts.push(format!("total;dur={}", us_to_ms(self.total_us)));
        parts.push(format!("auth;dur={}", us_to_ms(self.auth_us)));
        if self.pool_acquire_us > 0 {
            parts.push(format!("pool;dur={}", us_to_ms(self.pool_acquire_us)));
        }
        if self.prepare_us > 0 {
            parts.push(format!("prepare;dur={}", us_to_ms(self.prepare_us)));
        }
        let db = self.db_stream_us.max(self.db_first_row_us);
        if db > 0 {
            parts.push(format!("db;dur={}", us_to_ms(db)));
        }
        if self.encode_us > 0 {
            parts.push(format!("encode;dur={}", us_to_ms(self.encode_us)));
        }
        if self.gateway_processing_us > 0 {
            parts.push(format!(
                "gateway;dur={}",
                us_to_ms(self.gateway_processing_us)
            ));
        }

        HeaderValue::from_str(&parts.join(", ")).ok()
    }
}

pub static SERVER_TIMING: HeaderName = HeaderName::from_static("server-timing");

pub fn as_us(d: Duration) -> u64 {
    d.as_micros().min(u128::from(u64::MAX)) as u64
}

fn us_to_secs(us: u64) -> f64 {
    (us as f64) / 1_000_000.0
}

fn us_to_ms(us: u64) -> f64 {
    (us as f64) / 1_000.0
}

/// Scoped timer that records elapsed into a field when dropped or finished.
pub struct ScopeTimer {
    start: Instant,
}

impl ScopeTimer {
    pub fn start() -> Self {
        Self {
            start: Instant::now(),
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }
}

/// Whether detailed stage logging should run for this request.
pub fn should_log_detailed(cfg: &TimingConfig, sample_seed: u64) -> bool {
    if cfg.detailed_logs {
        return true;
    }
    if cfg.detailed_sample_pct == 0 {
        return false;
    }
    if cfg.detailed_sample_pct >= 100 {
        return true;
    }
    (sample_seed % 100) < u64::from(cfg.detailed_sample_pct)
}

pub fn is_slow(cfg: &TimingConfig, timing: &RequestTiming, total_us: u64) -> bool {
    (cfg.slow_request_us > 0 && total_us >= cfg.slow_request_us)
        || (cfg.slow_pool_us > 0 && timing.pool_acquire_us >= cfg.slow_pool_us)
        || (cfg.slow_gateway_us > 0 && timing.gateway_processing_us >= cfg.slow_gateway_us)
        || (cfg.slow_encode_us > 0 && timing.encode_us >= cfg.slow_encode_us)
}

/// Emit optional detailed / slow-request stage logs (no SQL / credentials).
pub fn maybe_log_request_timing(
    cfg: &TimingConfig,
    timing: &RequestTiming,
    endpoint: &str,
    total_us: u64,
    outcome: &str,
) {
    let detailed = should_log_detailed(cfg, total_us);
    let slow = is_slow(cfg, timing, total_us);
    if !detailed && !slow {
        return;
    }
    tracing::info!(
        target: "httpgres_timing",
        endpoint,
        outcome,
        duration_us = total_us,
        auth_us = timing.auth_us,
        pool_acquire_us = timing.pool_acquire_us,
        pool_wait_us = timing.pool_wait_us,
        prepare_us = timing.prepare_us,
        db_stream_us = timing.db_stream_us,
        encode_us = timing.encode_us,
        gateway_processing_us = timing.gateway_processing_us,
        rows = timing.rows,
        response_bytes = timing.response_bytes,
        statement_cache_hit = timing.statement_cache_hit,
        slow,
        "request timing"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preparation_is_nested_in_execution() {
        let mut t = RequestTiming {
            pool_acquire_us: 100,
            auth_us: 10,
            db_stream_us: 600,
            prepare_us: 250,
            encode_us: 80,
            ..Default::default()
        };
        t.finalize_gateway_estimate(Duration::from_micros(1000));
        assert_eq!(t.gateway_processing_us, 300);
        let header = t.server_timing_value().unwrap();
        for stage in [
            "total", "auth", "pool", "prepare", "db", "encode", "gateway",
        ] {
            assert!(header.to_str().unwrap().contains(&format!("{stage};dur=")));
        }
    }
}
