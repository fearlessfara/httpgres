FROM rust:1-bookworm AS builder
WORKDIR /app

# Workspace without the integration test member for leaner image builds.
COPY <<'EOF' Cargo.toml
[workspace]
resolver = "2"
members = [
    "crates/httpgres-protocol",
    "crates/httpgres-pool",
    "crates/httpgres",
]
[workspace.package]
version = "0.1.0"
edition = "2021"
license = "Apache-2.0"
rust-version = "1.88"
[workspace.dependencies]
anyhow = "1"
axum = { version = "0.8", features = ["http1", "http2", "json", "tokio", "query"] }
base64 = "0.22"
blake3 = "1"
bytes = "1"
clap = { version = "4", features = ["derive", "env"] }
http = "1"
httpgres-pool = { path = "crates/httpgres-pool" }
httpgres-protocol = { path = "crates/httpgres-protocol" }
metrics = "0.24"
metrics-exporter-prometheus = "0.16"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "2"
tokio = { version = "1", features = ["full"] }
tokio-postgres = { version = "0.7", features = ["with-serde_json-1"] }
tower = "0.5"
tower-http = { version = "0.6", features = ["limit", "timeout", "trace", "request-id"] }
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter", "json"] }
url = "2"
uuid = { version = "1", features = ["v4", "serde"] }
EOF

COPY crates ./crates
COPY Cargo.lock ./
RUN cargo build --release -p httpgres

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home httpgres
COPY --from=builder /app/target/release/httpgres /usr/local/bin/httpgres
USER httpgres
EXPOSE 8080
ENV HTTPGRES_LISTEN_ADDR=0.0.0.0:8080
ENTRYPOINT ["/usr/local/bin/httpgres"]
