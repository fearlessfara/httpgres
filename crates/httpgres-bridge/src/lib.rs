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

async fn proxy_session(
    mut tcp: TcpStream,
    endpoint: &str,
    idle_timeout: Duration,
    connect_timeout: Duration,
) -> anyhow::Result<()> {
    let connect = tokio_tungstenite::connect_async(endpoint);
    let (mut ws, _resp) = tokio::time::timeout(connect_timeout, connect)
        .await
        .map_err(|_| anyhow!("websocket connect timed out"))?
        .map_err(|e| BridgeError::WsConnect(e.to_string()))?;

    let mut tcp_buf = vec![0u8; 64 * 1024];
    let mut last_activity = tokio::time::Instant::now();

    loop {
        let idle_left = idle_timeout.saturating_sub(last_activity.elapsed());
        if idle_left.is_zero() {
            break;
        }

        tokio::select! {
            biased;
            read = tcp.read(&mut tcp_buf) => {
                match read {
                    Ok(0) => break,
                    Ok(n) => {
                        ws.send(Message::Binary(tcp_buf[..n].to_vec().into())).await?;
                        last_activity = tokio::time::Instant::now();
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            msg = ws.next() => {
                match msg {
                    Some(Ok(Message::Binary(data))) => {
                        tcp.write_all(&data).await?;
                        last_activity = tokio::time::Instant::now();
                    }
                    Some(Ok(Message::Ping(p))) => {
                        ws.send(Message::Pong(p)).await?;
                        last_activity = tokio::time::Instant::now();
                    }
                    Some(Ok(Message::Pong(_))) => {
                        last_activity = tokio::time::Instant::now();
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Text(_))) => {
                        return Err(anyhow!("unexpected text frame from gateway"));
                    }
                    Some(Ok(Message::Frame(_))) => {}
                    Some(Err(e)) => return Err(e.into()),
                }
            }
            _ = tokio::time::sleep(idle_left) => {
                break;
            }
        }
    }

    let _ = ws.close(None).await;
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
