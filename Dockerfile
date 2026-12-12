FROM rust:1-bookworm AS builder
WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY tests/integration ./tests/integration
RUN cargo build --locked --release -p httpgres

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home httpgres
COPY --from=builder /app/target/release/httpgres /usr/local/bin/httpgres
USER httpgres
EXPOSE 8080
ENV HTTPGRES_LISTEN_ADDR=0.0.0.0:8080
ENTRYPOINT ["/usr/local/bin/httpgres"]
