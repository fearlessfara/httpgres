use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use clap::Parser;
use httpgres::config::{BridgeArgs, Cli, Command, ServeArgs};
use httpgres::{app, metrics, state::AppState};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Serve(args)) => run_serve(args).await,
        Some(Command::Bridge(args)) => run_bridge(args).await,
        None => run_serve(cli.serve).await,
    }
}

async fn run_serve(args: ServeArgs) -> anyhow::Result<()> {
    init_tracing(&args.log_format)?;
    metrics::install_prometheus()?;

    let state = Arc::new(AppState::from_args(&args));
    let app = app::router(state);

    let addr: SocketAddr = args
        .listen_addr
        .parse()
        .with_context(|| format!("invalid listen address {}", args.listen_addr))?;

    tracing::info!(
        %addr,
        upstream = %format!("{}:{}", args.upstream_host, args.upstream_port),
        "HTTPgres listening (HTTP + WebSocket)"
    );

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("bind {addr}"))?;

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

async fn run_bridge(args: BridgeArgs) -> anyhow::Result<()> {
    init_tracing(&args.log_format)?;

    let listen: SocketAddr = args
        .listen
        .parse()
        .with_context(|| format!("invalid bridge listen address {}", args.listen))?;

    // Prefer localhost binding; warn if the operator explicitly chose otherwise.
    if !listen.ip().is_loopback() {
        tracing::warn!(
            %listen,
            "bridge is listening on a non-loopback address; prefer 127.0.0.1 for security"
        );
    }

    let config = httpgres_bridge::BridgeConfig {
        listen_addr: listen,
        endpoint: args.endpoint,
        max_sessions: args.max_sessions,
        idle_timeout: Duration::from_millis(args.idle_timeout_ms),
        connect_timeout: Duration::from_millis(args.connect_timeout_ms),
    };

    httpgres_bridge::run_bridge(config).await
}

fn init_tracing(format: &str) -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    match format {
        "json" => {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .json()
                .flatten_event(true)
                .init();
        }
        _ => {
            tracing_subscriber::fmt().with_env_filter(filter).init();
        }
    }
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutdown signal received");
    tokio::time::sleep(Duration::from_millis(100)).await;
}
