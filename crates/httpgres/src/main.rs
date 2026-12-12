use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use clap::Parser;
use httpgres::config::{BridgeArgs, Cli, Command, ServeArgs, TlsMode};
use httpgres::{app, metrics, otel, state::AppState};
use tracing::info;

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
    let _tracing_guard = otel::init(&args.log_format, args.otel_endpoint.as_deref())?;
    metrics::install_prometheus()?;

    let tls_mode = args.resolve_tls_mode().map_err(|e| anyhow::anyhow!(e))?;
    let addr = args.listen_socket().map_err(|e| anyhow::anyhow!(e))?;
    let state = Arc::new(AppState::from_args(&args));
    app::spawn_idle_cleanup(Arc::clone(&state));
    let router = app::router(Arc::clone(&state));

    info!(
        %addr,
        ?tls_mode,
        upstream = %format!("{}:{}", args.upstream_host, args.upstream_port),
        max_request_bytes = args.max_request_bytes,
        max_response_bytes = args.max_response_bytes,
        max_ws_sessions = args.max_ws_sessions,
        "HTTPgres listening (HTTP + WebSocket)"
    );

    let handle = axum_server::Handle::new();
    {
        let handle = handle.clone();
        tokio::spawn(async move {
            shutdown_signal().await;
            info!("shutdown signal received");
            handle.graceful_shutdown(Some(Duration::from_secs(5)));
        });
    }

    let make_svc = router.into_make_service_with_connect_info::<SocketAddr>();

    match tls_mode {
        TlsMode::InProcess => {
            let cert = args.tls_cert.as_ref().expect("tls cert checked");
            let key = args.tls_key.as_ref().expect("tls key checked");
            let config = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key)
                .await
                .with_context(|| {
                    format!(
                        "load TLS cert {:?} / key {:?}",
                        cert.display(),
                        key.display()
                    )
                })?;
            info!("in-process TLS enabled (rustls)");
            axum_server::bind_rustls(addr, config)
                .handle(handle)
                .serve(make_svc)
                .await
                .context("serve HTTPS")?;
        }
        TlsMode::ExternallyTerminated | TlsMode::TrustedLocal => {
            if tls_mode == TlsMode::ExternallyTerminated {
                info!("plain HTTP; TLS expected at reverse proxy / tunnel boundary");
            } else {
                info!("trusted local mode: plain HTTP permitted");
            }
            axum_server::bind(addr)
                .handle(handle)
                .serve(make_svc)
                .await
                .context("serve HTTP")?;
        }
    }

    Ok(())
}

async fn run_bridge(args: BridgeArgs) -> anyhow::Result<()> {
    let _tracing_guard = otel::init(&args.log_format, None)?;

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

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
