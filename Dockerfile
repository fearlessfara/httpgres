# syntax=docker/dockerfile:1.7
# Multi-arch capable (linux/amd64, linux/arm64) via Docker Buildx.
#
# Default target (`runtime`): distroless/cc Debian 13, nonroot.
# Debug target (`debug`): distroless debug-nonroot (busybox shell).
#
# Build locally:  docker build -t httpgres:local .
# Debug image:    docker build --target debug -t httpgres:debug .
# Multi-arch:     docker buildx build --platform linux/amd64,linux/arm64 -t httpgres:local .
#
# Digests below were resolved with `docker buildx imagetools inspect` (2026-12-14).
# Refresh periodically; CI may also resolve digests at build time.

ARG RUST_IMAGE=rust:1-trixie@sha256:df62ac7989cb1de3fe91497ed50fdb5148534baafcb75bdabef0a5f7b965f7a2
ARG RUNTIME_IMAGE=gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
ARG DEBUG_IMAGE=gcr.io/distroless/cc-debian13:debug-nonroot@sha256:c366020d90478ea2a9deee4bc99aac7517a43728d717cf3b5e1c9b61a996b68f

FROM ${RUST_IMAGE} AS builder
WORKDIR /app

COPY rust-toolchain.toml Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY tests ./tests

# BuildKit cache mounts keep cargo registry + target across rebuilds.
# Binary is copied out of the cache mount into the image layer.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,target=/app/target,sharing=locked \
    cargo build --release --locked -p httpgres \
    && cp /app/target/release/httpgres /app/httpgres

# ---------------------------------------------------------------------------
# debug: distroless + busybox for interactive troubleshooting
# ---------------------------------------------------------------------------
FROM ${DEBUG_IMAGE} AS debug
COPY --from=builder /app/httpgres /usr/local/bin/httpgres
# distroless debug-nonroot runs as UID 65532 (nonroot)
USER nonroot:nonroot
EXPOSE 8080
ENV HTTPGRES_LISTEN_ADDR=0.0.0.0:8080
LABEL org.opencontainers.image.title="httpgres" \
      org.opencontainers.image.description="PostgreSQL over HTTPS gateway (debug)" \
      org.opencontainers.image.source="https://github.com/httpgres/httpgres" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.variant="debug"
ENTRYPOINT ["/usr/local/bin/httpgres"]

# ---------------------------------------------------------------------------
# runtime (default): minimal distroless/cc Debian 13, nonroot
# ---------------------------------------------------------------------------
FROM ${RUNTIME_IMAGE} AS runtime
COPY --from=builder /app/httpgres /usr/local/bin/httpgres
# distroless nonroot = UID/GID 65532
USER nonroot:nonroot
EXPOSE 8080
ENV HTTPGRES_LISTEN_ADDR=0.0.0.0:8080
LABEL org.opencontainers.image.title="httpgres" \
      org.opencontainers.image.description="PostgreSQL over HTTPS gateway" \
      org.opencontainers.image.source="https://github.com/httpgres/httpgres" \
      org.opencontainers.image.licenses="Apache-2.0"
ENTRYPOINT ["/usr/local/bin/httpgres"]
