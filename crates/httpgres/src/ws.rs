//! Stateful PostgreSQL wire protocol over WebSockets.
//!
//! Each WebSocket session is pinned to exactly one upstream TCP connection to
//! the allowlisted PostgreSQL host. Binary frames carry native wire bytes —
//! the gateway does not interpret SQL. Client-supplied `address` query
//! parameters (Neon wsProxy style) are accepted for compatibility and ignored
//! for routing (SSRF protection).
//!
//! Upstream dialing is deferred until the client sends a PostgreSQL StartupMessage
//! (after optional SSLRequest negotiation), so unauthenticated sockets do not
//! consume the shared upstream connection budget.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Query, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use bytes::{Buf, Bytes, BytesMut};
use futures_util::{SinkExt, StreamExt};
use httpgres_pool::{BudgetPermit, ConnectionBudget};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tracing::{debug, warn};

use crate::api_key::ApiScope;
use crate::audit::{self, AuditOutcome};
use crate::client_addr::ClientAddr;
use crate::security::{check_rate_limit, require_api_key};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct NeonWsQuery {
    /// Neon `wsProxy` appends `?address=host:port`. Ignored for routing.
    #[serde(default)]
    pub address: Option<String>,
}

pub struct WsSessionManager {
    permits: Arc<Semaphore>,
    active: AtomicU64,
    idle_timeout: Duration,
    connect_timeout: Duration,
    max_message_bytes: usize,
    budget: ConnectionBudget,
}

impl WsSessionManager {
    pub fn new(
        max_sessions: usize,
        idle_timeout: Duration,
        connect_timeout: Duration,
        max_message_bytes: usize,
        budget: ConnectionBudget,
    ) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(max_sessions.max(1))),
            active: AtomicU64::new(0),
            idle_timeout,
            connect_timeout,
            max_message_bytes,
            budget,
        }
    }

    pub fn active(&self) -> u64 {
        self.active.load(Ordering::Relaxed)
    }

    async fn acquire(self: &Arc<Self>) -> Option<WsSessionGuard> {
        let permit = self.permits.clone().try_acquire_owned().ok()?;
        let active = self.active.fetch_add(1, Ordering::Relaxed) + 1;
        metrics::gauge!("httpgres_websocket_sessions").set(active as f64);
        Some(WsSessionGuard {
            manager: Arc::clone(self),
            _permit: permit,
        })
    }

    fn try_budget(&self) -> Option<BudgetPermit> {
        self.budget.try_acquire()
    }

    async fn acquire_budget(&self) -> BudgetPermit {
        self.budget.acquire().await
    }
}

struct WsSessionGuard {
    manager: Arc<WsSessionManager>,
    _permit: OwnedSemaphorePermit,
}

impl Drop for WsSessionGuard {
    fn drop(&mut self) {
        let active = self.manager.active.fetch_sub(1, Ordering::Relaxed) - 1;
        metrics::gauge!("httpgres_websocket_sessions").set(active as f64);
    }
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        // Neon-compatible default (`neonConfig.wsProxy` → `host/v2`).
        .route("/v2", get(upgrade_neon))
        .route("/v2/", get(upgrade_neon))
        // Native documented path.
        .route("/ws", get(upgrade_native))
}

async fn upgrade_neon(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
    client: ClientAddr,
    headers: HeaderMap,
    Query(query): Query<NeonWsQuery>,
) -> impl IntoResponse {
    if query.address.is_some() {
        // Compatibility only — never use client-supplied hosts for dialing.
        metrics::counter!("httpgres_ws_address_param_ignored_total").increment(1);
    }
    upgrade(ws, state, client, headers)
}

async fn upgrade_native(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
    client: ClientAddr,
    headers: HeaderMap,
) -> impl IntoResponse {
    upgrade(ws, state, client, headers)
}

fn upgrade(
    ws: WebSocketUpgrade,
    state: Arc<AppState>,
    client: ClientAddr,
    headers: HeaderMap,
) -> axum::response::Response {
    if let Err(resp) = require_api_key(&state, &headers, ApiScope::Ws) {
        // Also accept Sql scope for WS when keys are configured without explicit ws.
        if state.api_keys.enabled() {
            if require_api_key(&state, &headers, ApiScope::Sql).is_err() {
                audit::ws_event(
                    state.audit_log,
                    &client.ip,
                    "",
                    AuditOutcome::Rejected,
                    "api_key",
                );
                return resp;
            }
        } else {
            return resp;
        }
    }

    let origin = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    if !state.ws_origins.allows(origin) {
        metrics::counter!("httpgres_ws_rejected_total", "reason" => "origin").increment(1);
        audit::ws_event(
            state.audit_log,
            &client.ip,
            "",
            AuditOutcome::Rejected,
            "origin",
        );
        return (
            StatusCode::FORBIDDEN,
            axum::Json(serde_json::json!({"message":"origin not allowed"})),
        )
            .into_response();
    }

    if let Err(resp) = check_rate_limit(&state, &client.ip, None) {
        audit::ws_event(
            state.audit_log,
            &client.ip,
            "",
            AuditOutcome::RateLimited,
            "rate_limit",
        );
        return resp;
    }

    audit::ws_event(state.audit_log, &client.ip, "", AuditOutcome::Ok, "upgrade");

    ws.max_frame_size(state.ws.max_message_bytes)
        .max_message_size(state.ws.max_message_bytes)
        .on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: Arc<AppState>) {
    let Some(guard) = state.ws.acquire().await else {
        metrics::counter!("httpgres_ws_rejected_total", "reason" => "limit").increment(1);
        warn!("websocket session limit reached");
        let mut socket = socket;
        let _ = socket
            .send(Message::Close(Some(axum::extract::ws::CloseFrame {
                code: 1013,
                reason: "session limit".into(),
            })))
            .await;
        return;
    };

    // Defer upstream dial until the client has sent StartupMessage (auth intent).
    let (socket, startup_buf) = match read_until_startup(socket, state.ws.idle_timeout).await {
        Ok(v) => v,
        Err(e) => {
            metrics::counter!("httpgres_ws_errors_total", "stage" => "startup").increment(1);
            debug!(error = %e, "websocket closed before postgres startup");
            drop(guard);
            return;
        }
    };

    // Unified physical budget — same cap as HTTP pools.
    let budget_permit = match state.ws.try_budget() {
        Some(p) => p,
        None => {
            // Brief wait for a free slot, then reject.
            match tokio::time::timeout(state.ws.connect_timeout, state.ws.acquire_budget()).await {
                Ok(p) => p,
                Err(_) => {
                    metrics::counter!("httpgres_ws_rejected_total", "reason" => "budget")
                        .increment(1);
                    let mut socket = socket;
                    let _ = socket
                        .send(Message::Close(Some(axum::extract::ws::CloseFrame {
                            code: 1013,
                            reason: "upstream connection budget".into(),
                        })))
                        .await;
                    drop(guard);
                    return;
                }
            }
        }
    };

    let upstream = format!(
        "{}:{}",
        state.pools.upstream().host,
        state.pools.upstream().port
    );
    let addr: SocketAddr = match tokio::net::lookup_host(&upstream).await {
        Ok(mut iter) => match iter.next() {
            Some(a) => a,
            None => {
                metrics::counter!("httpgres_ws_errors_total", "stage" => "resolve").increment(1);
                drop(budget_permit);
                drop(guard);
                return;
            }
        },
        Err(e) => {
            metrics::counter!("httpgres_ws_errors_total", "stage" => "resolve").increment(1);
            debug!(error = %e, "failed to resolve upstream");
            drop(budget_permit);
            drop(guard);
            return;
        }
    };

    let connect = TcpStream::connect(addr);
    let tcp = match tokio::time::timeout(state.ws.connect_timeout, connect).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            metrics::counter!("httpgres_ws_errors_total", "stage" => "connect").increment(1);
            debug!(error = %e, "upstream connect failed");
            drop(budget_permit);
            drop(guard);
            return;
        }
        Err(_) => {
            metrics::counter!("httpgres_ws_errors_total", "stage" => "connect_timeout")
                .increment(1);
            drop(budget_permit);
            drop(guard);
            return;
        }
    };

    if let Err(e) = tcp.set_nodelay(true) {
        debug!(error = %e, "set_nodelay failed");
    }

    metrics::counter!("httpgres_ws_sessions_total").increment(1);
    let result = pipe(socket, tcp, startup_buf, state.ws.idle_timeout).await;
    drop(budget_permit);
    drop(guard);
    if let Err(e) = result {
        debug!(error = %e, "websocket session closed with error");
        metrics::counter!("httpgres_ws_errors_total", "stage" => "pipe").increment(1);
    }
}

/// Buffer client frames until a PostgreSQL StartupMessage is present.
/// Handles optional SSLRequest by replying `'N'` (TLS not offered on this path).
async fn read_until_startup(
    mut socket: WebSocket,
    idle_timeout: Duration,
) -> Result<(WebSocket, BytesMut), anyhow::Error> {
    let mut buf = BytesMut::new();
    let deadline = tokio::time::Instant::now() + idle_timeout;

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(anyhow::anyhow!("timeout waiting for startup message"));
        }

        let msg = tokio::time::timeout(remaining, socket.next())
            .await
            .map_err(|_| anyhow::anyhow!("timeout waiting for startup message"))?
            .ok_or_else(|| anyhow::anyhow!("websocket closed"))??;

        match msg {
            Message::Binary(data) => {
                buf.extend_from_slice(&data);
            }
            Message::Ping(p) => {
                let _ = socket.send(Message::Pong(p)).await;
                continue;
            }
            Message::Pong(_) => continue,
            Message::Close(_) => return Err(anyhow::anyhow!("websocket closed")),
            Message::Text(_) => {
                return Err(anyhow::anyhow!("unexpected text WebSocket frame"));
            }
        }

        // SSLRequest: int32(8) + int32(80877103)
        while buf.len() >= 8 {
            let len = i32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
            if len == 8 {
                let code = i32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
                if code == 80877103 {
                    // SSLRequest — decline TLS on the wire-proxy path.
                    buf.advance(8);
                    socket
                        .send(Message::Binary(bytes::Bytes::from_static(b"N")))
                        .await?;
                    continue;
                }
            }
            break;
        }

        // StartupMessage: int32 len (>= 8) + int32 protocol + params…
        if buf.len() >= 8 {
            let len = i32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
            if len >= 8 && buf.len() >= len {
                // Full startup message buffered — ready to dial upstream.
                return Ok((socket, buf));
            }
            if len < 8 {
                return Err(anyhow::anyhow!("invalid startup message length"));
            }
        }
    }
}

async fn pipe(
    socket: WebSocket,
    mut tcp: TcpStream,
    startup_buf: BytesMut,
    idle_timeout: Duration,
) -> Result<(), anyhow::Error> {
    // Forward the buffered StartupMessage (and any trailing bytes) first.
    tcp.write_all(&startup_buf).await?;

    let (mut ws_tx, mut ws_rx) = socket.split();
    let (mut tcp_read, mut tcp_write) = tcp.into_split();
    let last_activity = Arc::new(AtomicU64::new(now_ms()));

    // Serialize all WebSocket writes onto one task so ping/pong and upstream
    // data never contend on the sink (and so each direction stays concurrent).
    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Message>(32);

    let activity = Arc::clone(&last_activity);
    let out_tx_ping = out_tx.clone();
    let ws_to_tcp = async {
        while let Some(msg) = ws_rx.next().await {
            match msg? {
                Message::Binary(data) => {
                    tcp_write.write_all(&data).await?;
                    activity.store(now_ms(), Ordering::Relaxed);
                }
                Message::Ping(p) => {
                    let _ = out_tx_ping.send(Message::Pong(p)).await;
                    activity.store(now_ms(), Ordering::Relaxed);
                }
                Message::Pong(_) => {
                    activity.store(now_ms(), Ordering::Relaxed);
                }
                Message::Close(_) => break,
                Message::Text(_) => {
                    return Err(anyhow::anyhow!("unexpected text WebSocket frame"));
                }
            }
        }
        Ok::<_, anyhow::Error>(())
    };

    let activity = Arc::clone(&last_activity);
    let out_tx_tcp = out_tx.clone();
    let tcp_to_ws = async {
        // Reusable BytesMut: read_buf fills, then split().freeze() transfers
        // ownership into the WS frame without an extra copy_from_slice.
        // Cap reserve so we do not retain oversized shared backing allocations.
        const READ_CAP: usize = 64 * 1024;
        let mut tcp_buf = BytesMut::with_capacity(READ_CAP);
        loop {
            if tcp_buf.capacity() < READ_CAP {
                tcp_buf.reserve(READ_CAP - tcp_buf.capacity());
            }
            let n = tcp_read.read_buf(&mut tcp_buf).await?;
            if n == 0 {
                let _ = out_tx_tcp.send(Message::Close(None)).await;
                break;
            }
            let frame: Bytes = tcp_buf.split().freeze();
            out_tx_tcp
                .send(Message::Binary(frame))
                .await
                .map_err(|_| anyhow::anyhow!("websocket writer closed"))?;
            activity.store(now_ms(), Ordering::Relaxed);
        }
        Ok::<_, anyhow::Error>(())
    };
    drop(out_tx);

    let writer = async {
        while let Some(msg) = out_rx.recv().await {
            let is_close = matches!(msg, Message::Close(_));
            ws_tx.send(msg).await?;
            if is_close {
                break;
            }
        }
        Ok::<_, anyhow::Error>(())
    };

    let activity = Arc::clone(&last_activity);
    let idle_watchdog = async {
        let mut ticker = tokio::time::interval(Duration::from_secs(1));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let last = activity.load(Ordering::Relaxed);
            let idle = now_ms().saturating_sub(last);
            if idle >= idle_timeout.as_millis() as u64 {
                metrics::counter!("httpgres_ws_idle_timeouts_total").increment(1);
                return Err(anyhow::anyhow!("websocket idle timeout"));
            }
        }
    };

    tokio::select! {
        r = ws_to_tcp => r?,
        r = tcp_to_ws => r?,
        r = writer => r?,
        r = idle_watchdog => r?,
    }
    Ok(())
}

fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
