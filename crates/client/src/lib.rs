//! Official async HTTPgres **HTTP-mode** client (Tokio + HTTPS via reqwest).
//!
//! Speaks the Neon-compatible `POST /sql` surface used by the gateway.
//! WebSocket / interactive session support is intentionally out of scope.
//!
//! # Connection reuse
//!
//! Construct one [`Client`] (or clone it — clones share the same reqwest pool)
//! and reuse it across warm serverless invocations. Do **not** call
//! [`Client::connect`] / [`ClientBuilder::build`] per query.
//!
//! # Batching
//!
//! [`Client::batch`] sends one HTTP request for many statements and runs them
//! as a **single atomic transaction** on the gateway. Prefer batching when
//! statements share credentials and transaction options — one network RTT
//! instead of N.
//!
//! Automatic same-tick batching (`autoBatch`) is **not** implemented: the
//! `/sql` batch endpoint is transactional and cannot preserve independent
//! per-query commit/error semantics. Use [`Client::batch`] explicitly.
//!
//! # Diagnostics
//!
//! Optional [`ClientBuilder::on_diagnostics`] reports client-observed duration
//! and gateway `Server-Timing` (when the operator enables `--server-timing`)
//! without changing query return types.

mod error;
mod types;

pub use error::{Error, Result};
pub use types::{
    parse_server_timing, BatchOptions, DbError, DiagnosticsHook, Field, IsolationLevel,
    QueryOptions, QueryResult, RequestDiagnostics, Row, ServerTimingEntry,
};

use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use types::{BatchResponse, NeonErrorBody, SingleResponse};
use url::Url;

/// Async HTTPgres HTTP SQL client.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    endpoint: String,
    connection_string: String,
    on_diagnostics: Option<DiagnosticsHook>,
}

impl Client {
    /// Connect using a PostgreSQL URI and optional gateway endpoint.
    ///
    /// `connection_string` credentials are sent via `Neon-Connection-String`.
    /// Host/port in the URI are ignored by the gateway for routing; pass
    /// `endpoint` (e.g. `http://127.0.0.1:8080`) to target the gateway.
    pub async fn connect(connection_string: impl AsRef<str>) -> Result<Self> {
        Self::builder(connection_string.as_ref()).build().await
    }

    pub fn builder(connection_string: impl Into<String>) -> ClientBuilder {
        ClientBuilder::new(connection_string.into())
    }

    /// Execute a single parameterised query. Parameters are JSON values
    /// converted like the Neon HTTP proxy (`null`, strings, numbers, bools,
    /// objects, arrays).
    pub async fn query(&self, query: &str, params: &[Value]) -> Result<QueryResult> {
        self.query_with(query, params, &QueryOptions::default())
            .await
    }

    pub async fn query_with(
        &self,
        query: &str,
        params: &[Value],
        options: &QueryOptions,
    ) -> Result<QueryResult> {
        let body = json!({
            "query": query,
            "params": params,
        });
        let raw: SingleResponse = self.post_sql(&body, None, options, None).await?;
        Ok(raw.into_result(options.array_mode))
    }

    /// Convenience: return object rows only.
    pub async fn query_rows(&self, query: &str, params: &[Value]) -> Result<Vec<Row>> {
        Ok(self.query(query, params).await?.rows)
    }

    /// Run an atomic batch transaction in a single HTTP round trip.
    ///
    /// All statements share one transaction; on any failure the gateway rolls
    /// back the whole batch. This is not independent auto-batching — see the
    /// crate docs for why `autoBatch` is deferred.
    pub async fn batch(
        &self,
        queries: &[(&str, Vec<Value>)],
        options: &BatchOptions,
    ) -> Result<Vec<QueryResult>> {
        let body = json!({
            "queries": queries.iter().map(|(q, p)| json!({
                "query": q,
                "params": p,
            })).collect::<Vec<_>>(),
        });
        let raw: BatchResponse = self
            .post_sql(
                &body,
                Some(options),
                &QueryOptions::default(),
                Some(queries.len()),
            )
            .await?;
        Ok(raw
            .results
            .into_iter()
            .map(|r| r.into_result(options.array_mode))
            .collect())
    }

    async fn post_sql<T: serde::de::DeserializeOwned>(
        &self,
        body: &Value,
        batch: Option<&BatchOptions>,
        query_opts: &QueryOptions,
        batch_size: Option<usize>,
    ) -> Result<T> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(
            "neon-connection-string",
            HeaderValue::from_str(&self.connection_string)
                .map_err(|e| Error::Config(e.to_string()))?,
        );
        headers.insert("neon-raw-text-output", HeaderValue::from_static("true"));
        // Always request array rows; the client reshapes to objects unless array_mode.
        let _ = (query_opts.array_mode, batch.map(|b| b.array_mode));
        headers.insert("neon-array-mode", HeaderValue::from_static("true"));
        headers.insert("neon-pool-opt-in", HeaderValue::from_static("true"));

        if let Some(opts) = batch {
            if let Some(level) = opts.isolation_level {
                headers.insert(
                    "neon-batch-isolation-level",
                    HeaderValue::from_static(level.as_str()),
                );
            }
            if let Some(v) = opts.read_only {
                headers.insert(
                    "neon-batch-read-only",
                    HeaderValue::from_static(if v { "true" } else { "false" }),
                );
            }
            if let Some(v) = opts.deferrable {
                headers.insert(
                    "neon-batch-deferrable",
                    HeaderValue::from_static(if v { "true" } else { "false" }),
                );
            }
        }

        let mut req = self.http.post(&self.endpoint).headers(headers).json(body);
        if let Some(timeout) = query_opts.timeout {
            req = req.timeout(timeout);
        }

        let started = Instant::now();
        let response = req.send().await.map_err(Error::Http)?;
        let status = response.status();
        let server_timing = response
            .headers()
            .get("server-timing")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let bytes = response.bytes().await.map_err(Error::Http)?;
        self.emit_diagnostics(started, bytes.len(), batch_size, server_timing.as_deref());

        if status.is_success() {
            serde_json::from_slice(&bytes).map_err(Error::Json)
        } else if status.as_u16() == 400 {
            let body: NeonErrorBody = serde_json::from_slice(&bytes).unwrap_or(NeonErrorBody {
                message: String::from_utf8_lossy(&bytes).into_owned(),
                ..Default::default()
            });
            Err(Error::from(DbError::from(body)))
        } else {
            Err(Error::Server {
                status: status.as_u16(),
                body: String::from_utf8_lossy(&bytes).into_owned(),
            })
        }
    }

    fn emit_diagnostics(
        &self,
        started: Instant,
        response_bytes: usize,
        batch_size: Option<usize>,
        server_timing: Option<&str>,
    ) {
        let Some(hook) = &self.on_diagnostics else {
            return;
        };
        let entries = server_timing
            .map(parse_server_timing)
            .unwrap_or_default();
        hook(&RequestDiagnostics {
            client_duration: started.elapsed(),
            response_bytes,
            batch_size,
            server_timing: server_timing.map(str::to_owned),
            server_timing_entries: entries,
        });
    }
}

#[derive(Clone)]
pub struct ClientBuilder {
    connection_string: String,
    endpoint: Option<String>,
    timeout: Duration,
    connect_timeout: Duration,
    danger_accept_invalid_certs: bool,
    on_diagnostics: Option<DiagnosticsHook>,
}

impl ClientBuilder {
    pub fn new(connection_string: String) -> Self {
        Self {
            connection_string,
            endpoint: None,
            timeout: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(10),
            danger_accept_invalid_certs: false,
            on_diagnostics: None,
        }
    }

    /// Gateway base URL (`http://host:8080`) or full `/sql` URL.
    pub fn endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = Some(endpoint.into());
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// Disable TLS certificate validation (local/dev only).
    pub fn danger_accept_invalid_certs(mut self, accept: bool) -> Self {
        self.danger_accept_invalid_certs = accept;
        self
    }

    /// Optional hook for client duration / `Server-Timing` visibility.
    /// Does not alter [`QueryResult`] return types.
    pub fn on_diagnostics(
        mut self,
        hook: impl Fn(&RequestDiagnostics) + Send + Sync + 'static,
    ) -> Self {
        self.on_diagnostics = Some(Arc::new(hook));
        self
    }

    pub async fn build(self) -> Result<Client> {
        let endpoint = resolve_endpoint(&self.connection_string, self.endpoint.as_deref())?;
        let http = reqwest::Client::builder()
            .use_rustls_tls()
            .timeout(self.timeout)
            .connect_timeout(self.connect_timeout)
            // Persistent keep-alive pool for warm serverless / multi-query reuse.
            .pool_max_idle_per_host(8)
            .pool_idle_timeout(Duration::from_secs(90))
            .tcp_keepalive(Duration::from_secs(60))
            .http2_keep_alive_interval(Duration::from_secs(30))
            .danger_accept_invalid_certs(self.danger_accept_invalid_certs)
            .build()
            .map_err(Error::Http)?;

        Ok(Client {
            http,
            endpoint,
            connection_string: self.connection_string,
            on_diagnostics: self.on_diagnostics,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_server_timing_entries() {
        let entries = parse_server_timing("pool;dur=0.012, db;dur=0.755, encode;dur=0.021");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, "pool");
        assert_eq!(entries[0].dur_ms, Some(0.012));
        assert_eq!(entries[1].name, "db");
        assert_eq!(entries[2].name, "encode");
    }
}

fn resolve_endpoint(connection_string: &str, endpoint: Option<&str>) -> Result<String> {
    if let Some(ep) = endpoint {
        if ep.ends_with("/sql") {
            return Ok(ep.to_string());
        }
        return Ok(format!("{}/sql", ep.trim_end_matches('/')));
    }

    let url = Url::parse(connection_string).map_err(|e| Error::Config(e.to_string()))?;
    let host = url
        .host_str()
        .ok_or_else(|| Error::Config("connection string missing host".into()))?;
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    Ok(format!("https://{host}{port}/sql"))
}
