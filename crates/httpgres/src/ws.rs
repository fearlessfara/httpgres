//! Stateful PostgreSQL wire protocol over WebSockets.
//!
//! Each WebSocket session is pinned to exactly one upstream TCP connection to
//! the allowlisted PostgreSQL host. Binary frames carry native wire bytes —
//! the gateway does not interpret SQL. Client-supplied `address` query
//! parameters (Neon wsProxy style) are accepted for compatibility and ignored
//! for routing (SSRF protection).

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Query, State, WebSocketUpgrade};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tracing::{debug, warn};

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
}

impl WsSessionManager {
    pub fn new(
        max_sessions: usize,
        idle_timeout: Duration,
        connect_timeout: Duration,
        max_message_bytes: usize,
    ) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(max_sessions.max(1))),
            active: AtomicU64::new(0),
            idle_timeout,
            connect_timeout,
            max_message_bytes,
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
    Query(query): Query<NeonWsQuery>,
) -> impl IntoResponse {
    if query.address.is_some() {
        // Compatibility only — never use client-supplied hosts for dialing.
        metrics::counter!("httpgres_ws_address_param_ignored_total").increment(1);
    }
    upgrade(ws, state)
}

async fn upgrade_native(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    upgrade(ws, state)
}

fn upgrade(ws: WebSocketUpgrade, state: Arc<AppState>) -> axum::response::Response {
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
                return;
            }
        },
        Err(e) => {
            metrics::counter!("httpgres_ws_errors_total", "stage" => "resolve").increment(1);
            debug!(error = %e, "failed to resolve upstream");
            return;
        }
    };

    let connect = TcpStream::connect(addr);
    let tcp = match tokio::time::timeout(state.ws.connect_timeout, connect).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            metrics::counter!("httpgres_ws_errors_total", "stage" => "connect").increment(1);
            debug!(error = %e, "upstream connect failed");
            return;
        }
        Err(_) => {
            metrics::counter!("httpgres_ws_errors_total", "stage" => "connect_timeout")
                .increment(1);
            return;
        }
    };

    if let Err(e) = tcp.set_nodelay(true) {
        debug!(error = %e, "set_nodelay failed");
    }

    metrics::counter!("httpgres_ws_sessions_total").increment(1);
    let result = pipe(socket, tcp, state.ws.idle_timeout).await;
    drop(guard);
    if let Err(e) = result {
        debug!(error = %e, "websocket session closed with error");
        metrics::counter!("httpgres_ws_errors_total", "stage" => "pipe").increment(1);
    }
}

async fn pipe(
    socket: WebSocket,
    mut tcp: TcpStream,
    idle_timeout: Duration,
) -> Result<(), anyhow::Error> {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut tcp_buf = vec![0u8; 64 * 1024];
    let mut last_activity = tokio::time::Instant::now();

    loop {
        let idle_left = idle_timeout.saturating_sub(last_activity.elapsed());
        if idle_left.is_zero() {
            metrics::counter!("httpgres_ws_idle_timeouts_total").increment(1);
            break;
        }

        tokio::select! {
            biased;
            msg = ws_rx.next() => {
                match msg {
                    Some(Ok(Message::Binary(data))) => {
                        tcp.write_all(&data).await?;
                        last_activity = tokio::time::Instant::now();
                    }
                    Some(Ok(Message::Ping(p))) => {
                        ws_tx.send(Message::Pong(p)).await?;
                        last_activity = tokio::time::Instant::now();
                    }
                    Some(Ok(Message::Pong(_))) => {
                        last_activity = tokio::time::Instant::now();
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Text(_))) => {
                        return Err(anyhow::anyhow!("unexpected text WebSocket frame"));
                    }
                    Some(Err(e)) => return Err(e.into()),
                }
            }
            read = tcp.read(&mut tcp_buf) => {
                match read {
                    Ok(0) => break,
                    Ok(n) => {
                        ws_tx
                            .send(Message::Binary(tcp_buf[..n].to_vec().into()))
                            .await?;
                        last_activity = tokio::time::Instant::now();
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            _ = tokio::time::sleep(idle_left) => {
                metrics::counter!("httpgres_ws_idle_timeouts_total").increment(1);
                break;
            }
        }
    }

    let _ = ws_tx.send(Message::Close(None)).await;
    Ok(())
}
