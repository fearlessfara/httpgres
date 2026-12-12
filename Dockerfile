# syntax=docker/dockerfile:1.7
# Multi-arch capable (linux/amd64, linux/arm64) via Docker Buildx.
# Build locally:  docker build -t httpgres:local .
# Multi-arch:     docker buildx build --platform linux/amd64,linux/arm64 -t httpgres:local .

FROM rust:1-bookworm AS builder
WORKDIR /app

COPY rust-toolchain.toml Cargo.toml Cargo.lock ./
COPY crates ./crates

# Workspace lists test/bench members; omit them from image builds.
RUN sed -i '/"tests\/integration",/d;/"tests\/benchmarks",/d' Cargo.toml

RUN cargo build --release -p httpgres \
 && strip target/release/httpgres

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home httpgres
COPY --from=builder /app/target/release/httpgres /usr/local/bin/httpgres
USER httpgres
EXPOSE 8080
ENV HTTPGRES_LISTEN_ADDR=0.0.0.0:8080
LABEL org.opencontainers.image.title="httpgres" \
      org.opencontainers.image.description="PostgreSQL over HTTPS gateway" \
      org.opencontainers.image.source="https://github.com/httpgres/httpgres" \
      org.opencontainers.image.licenses="Apache-2.0"
ENTRYPOINT ["/usr/local/bin/httpgres"]
