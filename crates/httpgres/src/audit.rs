//! Structured audit events without SQL parameters or credentials.

use tracing::info;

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
    pub duration_ms: u64,
    pub error_code: Option<&'a str>,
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
        error_code = evt.error_code,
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
