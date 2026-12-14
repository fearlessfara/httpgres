//! Structured audit events without SQL parameters or credentials.

use tracing::info;

use crate::timing::RequestTiming;

#[derive(Debug, Clone, Copy)]
pub enum AuditOutcome {
    Ok,
    Error,
    Rejected,
    RateLimited,
    AuthLocked,
}

impl AuditOutcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Error => "error",
            Self::Rejected => "rejected",
            Self::RateLimited => "rate_limited",
            Self::AuthLocked => "auth_locked",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SqlAudit<'a> {
    pub endpoint: &'a str,
    pub client_ip: &'a str,
    pub username: &'a str,
    pub database: &'a str,
    pub outcome: AuditOutcome,
    /// Wall-compatible millisecond duration (kept for existing log consumers).
    pub duration_ms: u64,
    /// Microsecond-resolution total duration (always emitted).
    pub duration_us: u64,
    pub error_code: Option<&'a str>,
    /// Optional safe timing breakdown (no SQL / credentials).
    pub auth_us: Option<u64>,
    pub pool_acquire_us: Option<u64>,
    pub pool_wait_us: Option<u64>,
    pub prepare_us: Option<u64>,
    pub db_stream_us: Option<u64>,
    pub encode_us: Option<u64>,
    pub gateway_processing_us: Option<u64>,
    pub rows: Option<u64>,
    pub response_bytes: Option<u64>,
    pub statement_cache_hit: Option<bool>,
}

impl<'a> SqlAudit<'a> {
    /// Minimal audit fields; optional timing breakdown left empty.
    pub fn basic(
        endpoint: &'a str,
        client_ip: &'a str,
        username: &'a str,
        database: &'a str,
        outcome: AuditOutcome,
        duration_us: u64,
        error_code: Option<&'a str>,
    ) -> Self {
        Self {
            endpoint,
            client_ip,
            username,
            database,
            outcome,
            duration_ms: duration_us / 1_000,
            duration_us,
            error_code,
            auth_us: None,
            pool_acquire_us: None,
            pool_wait_us: None,
            prepare_us: None,
            db_stream_us: None,
            encode_us: None,
            gateway_processing_us: None,
            rows: None,
            response_bytes: None,
            statement_cache_hit: None,
        }
    }

    /// Attach safe stage timings from a completed [`RequestTiming`].
    pub fn with_timing(mut self, timing: &RequestTiming) -> Self {
        self.auth_us = Some(timing.auth_us);
        self.pool_acquire_us = Some(timing.pool_acquire_us);
        self.pool_wait_us = Some(timing.pool_wait_us);
        self.prepare_us = Some(timing.prepare_us);
        self.db_stream_us = Some(timing.db_stream_us);
        self.encode_us = Some(timing.encode_us);
        self.gateway_processing_us = Some(timing.gateway_processing_us);
        if timing.rows > 0 {
            self.rows = Some(timing.rows);
        }
        if timing.response_bytes > 0 {
            self.response_bytes = Some(timing.response_bytes);
        }
        self.statement_cache_hit = timing.statement_cache_hit;
        self
    }
}

/// Emit a gateway audit span. Never pass passwords, API keys, or bind params.
pub fn sql_event(enabled: bool, evt: SqlAudit<'_>) {
    if !enabled {
        return;
    }
    info!(
        target: "httpgres_audit",
        audit = true,
        event = "sql",
        endpoint = evt.endpoint,
        client_ip = evt.client_ip,
        username = evt.username,
        database = evt.database,
        outcome = evt.outcome.as_str(),
        duration_ms = evt.duration_ms,
        duration_us = evt.duration_us,
        error_code = evt.error_code,
        auth_us = evt.auth_us,
        pool_acquire_us = evt.pool_acquire_us,
        pool_wait_us = evt.pool_wait_us,
        prepare_us = evt.prepare_us,
        db_stream_us = evt.db_stream_us,
        encode_us = evt.encode_us,
        gateway_processing_us = evt.gateway_processing_us,
        rows = evt.rows,
        response_bytes = evt.response_bytes,
        statement_cache_hit = evt.statement_cache_hit,
        "audit"
    );
}

pub fn auth_event(
    enabled: bool,
    endpoint: &str,
    client_ip: &str,
    username: &str,
    outcome: AuditOutcome,
    reason: &str,
) {
    if !enabled {
        return;
    }
    info!(
        target: "httpgres_audit",
        audit = true,
        event = "auth",
        endpoint,
        client_ip,
        username,
        outcome = outcome.as_str(),
        reason,
        "audit"
    );
}

pub fn ws_event(
    enabled: bool,
    client_ip: &str,
    username: &str,
    outcome: AuditOutcome,
    reason: &str,
) {
    if !enabled {
        return;
    }
    info!(
        target: "httpgres_audit",
        audit = true,
        event = "ws",
        client_ip,
        username,
        outcome = outcome.as_str(),
        reason,
        "audit"
    );
}
