//! Local TCP → WebSocket bridge for unmodified PostgreSQL clients.
//!
//! Binds a TCP listener (localhost by default) and, for each accepted
//! connection, opens one WebSocket to an HTTPgres gateway endpoint and
//! bidirectionally copies native PostgreSQL wire bytes.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context};
use bytes::{Bytes, BytesMut};
use futures_util::{SinkExt, StreamExt};
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, info, warn};

#[derive(Debug, Clone)]
pub struct BridgeConfig {
    pub listen_addr: SocketAddr,
    /// WebSocket endpoint, e.g. `ws://127.0.0.1:8080/v2` or `wss://db.example.com/v2`.
    pub endpoint: String,
    pub max_sessions: usize,
    pub idle_timeout: Duration,
    pub connect_timeout: Duration,
}

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("invalid endpoint URL: {0}")]
    InvalidEndpoint(String),
    #[error("bind failed: {0}")]
    Bind(#[source] std::io::Error),
    #[error("websocket connect failed: {0}")]
    WsConnect(String),
}

pub struct Bridge {
    config: BridgeConfig,
    sessions: Arc<AtomicU64>,
    permits: Arc<Semaphore>,
}

impl Bridge {
    pub fn new(config: BridgeConfig) -> Result<Self, BridgeError> {
        validate_endpoint(&config.endpoint)?;
        let max = config.max_sessions.max(1);
        Ok(Self {
            permits: Arc::new(Semaphore::new(max)),
            sessions: Arc::new(AtomicU64::new(0)),
            config,
        })
    }

    pub fn active_sessions(&self) -> u64 {
        self.sessions.load(Ordering::Relaxed)
    }

    pub async fn run(self) -> anyhow::Result<()> {
        let listener = TcpListener::bind(self.config.listen_addr)
            .await
            .map_err(BridgeError::Bind)?;
        self.run_on(listener).await
    }

    pub async fn run_on(self, listener: TcpListener) -> anyhow::Result<()> {
        let local = listener.local_addr().unwrap_or(self.config.listen_addr);
        info!(
            listen = %local,
            endpoint = %self.config.endpoint,
            "HTTPgres bridge listening"
        );

        loop {
            let (tcp, peer) = listener.accept().await?;
            // Avoid classic ~40ms delayed-ACK / Nagle stalls on localhost multi-hop proxying.
            if let Err(e) = tcp.set_nodelay(true) {
                debug!(%peer, error = %e, "set_nodelay failed on accepted connection");
            }
            let permit = match self.permits.clone().try_acquire_owned() {
                Ok(p) => p,
                Err(_) => {
                    warn!(%peer, "bridge session limit reached; rejecting");
                    drop(tcp);
                    continue;
                }
            };

            let endpoint = self.config.endpoint.clone();
            let idle = self.config.idle_timeout;
            let connect_timeout = self.config.connect_timeout;
            let sessions = Arc::clone(&self.sessions);
            sessions.fetch_add(1, Ordering::Relaxed);
            metrics_active(sessions.load(Ordering::Relaxed));

            tokio::spawn(async move {
                let _permit = permit;
                let result = proxy_session(tcp, &endpoint, idle, connect_timeout).await;
                sessions.fetch_sub(1, Ordering::Relaxed);
                metrics_active(sessions.load(Ordering::Relaxed));
                if let Err(e) = result {
                    debug!(%peer, error = %e, "bridge session ended");
                }
            });
        }
    }
}

fn validate_endpoint(endpoint: &str) -> Result<(), BridgeError> {
    let url = url::Url::parse(endpoint)
        .map_err(|e| BridgeError::InvalidEndpoint(format!("{endpoint}: {e}")))?;
    match url.scheme() {
        "ws" | "wss" => Ok(()),
        other => Err(BridgeError::InvalidEndpoint(format!(
            "unsupported scheme '{other}' (expected ws or wss)"
        ))),
    }
}

fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

async fn proxy_session(
    tcp: TcpStream,
    endpoint: &str,
    idle_timeout: Duration,
    connect_timeout: Duration,
) -> anyhow::Result<()> {
    let url = url::Url::parse(endpoint).map_err(|e| anyhow!("invalid endpoint URL: {e}"))?;
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("endpoint missing host"))?
        .to_string();
    let port = url
        .port_or_known_default()
        .ok_or_else(|| anyhow!("endpoint missing port"))?;
    let ws_tcp = tokio::time::timeout(connect_timeout, TcpStream::connect((host.as_str(), port)))
        .await
        .map_err(|_| anyhow!("websocket TCP connect timed out"))?
        .map_err(|e| BridgeError::WsConnect(e.to_string()))?;
    if let Err(e) = ws_tcp.set_nodelay(true) {
        debug!(error = %e, "set_nodelay failed on websocket TCP");
    }
    let connect = tokio_tungstenite::client_async(endpoint, ws_tcp);
    let (ws, _resp) = tokio::time::timeout(connect_timeout, connect)
        .await
        .map_err(|_| anyhow!("websocket handshake timed out"))?
        .map_err(|e| BridgeError::WsConnect(e.to_string()))?;

    let (mut ws_tx, mut ws_rx) = ws.split();
    let (mut tcp_read, mut tcp_write) = tcp.into_split();
    let last_activity = Arc::new(AtomicU64::new(now_ms()));

    // Two tasks so neither direction can stall the other inside a single select!.
    let activity = Arc::clone(&last_activity);
    let client_to_ws = async {
        // BytesMut + read_buf + split().freeze() — same ownership path as the
        // gateway WS forwarder. Criterion `ws_buffer_copy` compares copy vs freeze.
        const READ_CAP: usize = 64 * 1024;
        let mut buf = BytesMut::with_capacity(READ_CAP);
        loop {
            if buf.capacity() < READ_CAP {
                buf.reserve(READ_CAP - buf.capacity());
            }
            let n = tcp_read.read_buf(&mut buf).await?;
            if n == 0 {
                let _ = ws_tx.close().await;
                break;
            }
            let frame: Bytes = buf.split().freeze();
            ws_tx.send(Message::Binary(frame)).await?;
            activity.store(now_ms(), Ordering::Relaxed);
        }
        Ok::<_, anyhow::Error>(())
    };

    let activity = Arc::clone(&last_activity);
    let ws_to_client = async {
        while let Some(msg) = ws_rx.next().await {
            match msg? {
                Message::Binary(data) => {
                    tcp_write.write_all(&data).await?;
                    activity.store(now_ms(), Ordering::Relaxed);
                }
                Message::Ping(_) | Message::Pong(_) => {
                    activity.store(now_ms(), Ordering::Relaxed);
                }
                Message::Close(_) => break,
                Message::Text(_) => {
                    return Err(anyhow!("unexpected text frame from gateway"));
                }
                Message::Frame(_) => {}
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
            let idle = now_ms().saturating_sub(activity.load(Ordering::Relaxed));
            if idle >= idle_timeout.as_millis() as u64 {
                return Err(anyhow!("bridge session idle timeout"));
            }
        }
    };

    tokio::select! {
        r = client_to_ws => r?,
        r = ws_to_client => r?,
        r = idle_watchdog => r?,
    }
    Ok(())
}

fn metrics_active(n: u64) {
    // Bridge may run without a global metrics recorder; ignore failures.
    let _ = n;
}

/// Convenience helper used by the CLI.
pub async fn run_bridge(config: BridgeConfig) -> anyhow::Result<()> {
    Bridge::new(config)
        .context("invalid bridge config")?
        .run()
        .await
}
