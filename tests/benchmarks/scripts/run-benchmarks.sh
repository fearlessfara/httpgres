#!/usr/bin/env bash
# Run reproducible HTTPgres transport benchmarks against a live lab stack.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$ROOT"

GATEWAY="${HTTPGRES_BENCH_GATEWAY:-http://127.0.0.1:8080}"
PG_HOST="${HTTPGRES_BENCH_PG_HOST:-127.0.0.1}"
PG_PORT="${HTTPGRES_BENCH_PG_PORT:-5432}"
PGBOUNCER_PORT="${HTTPGRES_BENCH_PGBOUNCER_PORT:-6432}"
LISTEN="${HTTPGRES_BENCH_LISTEN:-127.0.0.1:8080}"
OUT_DIR="${HTTPGRES_BENCH_OUT:-docs}"
SMOKE="${HTTPGRES_BENCH_SMOKE:-0}"
START_GATEWAY="${HTTPGRES_BENCH_START_GATEWAY:-1}"

mkdir -p "$OUT_DIR" /tmp/httpgres-bench
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
JSON_OUT="${HTTPGRES_BENCH_JSON_OUT:-/tmp/httpgres-bench/results-${STAMP}.json}"
MD_OUT="${HTTPGRES_BENCH_MD_OUT:-$OUT_DIR/benchmarks-results.md}"

echo "==> checking Postgres at ${PG_HOST}:${PG_PORT}"
PGPASSWORD="${HTTPGRES_BENCH_PASSWORD:-password_a}" psql \
  -h "$PG_HOST" -p "$PG_PORT" \
  -U "${HTTPGRES_BENCH_USER:-httpgres_a}" \
  -d "${HTTPGRES_BENCH_DB:-db_a}" \
  -c 'SELECT 1' >/dev/null

if [[ "$PGBOUNCER_PORT" != "0" ]]; then
  echo "==> checking PgBouncer at ${PG_HOST}:${PGBOUNCER_PORT}"
  if ! PGPASSWORD="${HTTPGRES_BENCH_PASSWORD:-password_a}" psql \
      -h "$PG_HOST" -p "$PGBOUNCER_PORT" \
      -U "${HTTPGRES_BENCH_USER:-httpgres_a}" \
      -d "${HTTPGRES_BENCH_DB:-db_a}" \
      -c 'SELECT 1' >/dev/null 2>&1; then
    echo "WARN: PgBouncer not reachable; bench will skip that transport"
    export HTTPGRES_BENCH_PGBOUNCER_PORT=0
  fi
fi

GW_PID=""
cleanup() {
  if [[ -n "$GW_PID" ]] && kill -0 "$GW_PID" 2>/dev/null; then
    kill "$GW_PID" 2>/dev/null || true
    wait "$GW_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

if [[ "$START_GATEWAY" == "1" ]]; then
  if curl -sf "${GATEWAY}/health" >/dev/null 2>&1; then
    echo "==> gateway already healthy at ${GATEWAY}"
    START_GATEWAY=0
  fi
fi

if [[ "$START_GATEWAY" == "1" ]]; then
  echo "==> building release gateway"
  cargo build -p httpgres --release
  echo "==> starting gateway on ${LISTEN}"
  ./target/release/httpgres \
    --listen-addr "$LISTEN" \
    --upstream-host "$PG_HOST" \
    --upstream-port "$PG_PORT" \
    --trusted-local \
    --max-connections 200 \
    --max-ws-sessions 200 \
    --log-format text \
    >/tmp/httpgres-bench/gateway.log 2>&1 &
  GW_PID=$!
  for _ in $(seq 1 60); do
    if curl -sf "${GATEWAY}/health" >/dev/null 2>&1; then
      break
    fi
    sleep 0.25
  done
  curl -sf "${GATEWAY}/health" >/dev/null
fi

echo "==> building httpgres-bench"
cargo build -p httpgres-benchmarks --release

EXTRA=()
if [[ "$SMOKE" == "1" ]]; then
  EXTRA+=(--smoke)
fi

echo "==> running benchmarks"
# macOS bash 3.2 + `set -u` rejects empty `"${arr[@]}"`; expand only when set.
./target/release/httpgres-bench \
  --gateway "$GATEWAY" \
  --pg-host "$PG_HOST" \
  --pg-port "$PG_PORT" \
  --pgbouncer-host "$PG_HOST" \
  --pgbouncer-port "${HTTPGRES_BENCH_PGBOUNCER_PORT:-$PGBOUNCER_PORT}" \
  --json-out "$JSON_OUT" \
  --md-out "$MD_OUT" \
  ${EXTRA[@]+"${EXTRA[@]}"}

echo "==> results"
echo "  JSON: $JSON_OUT"
echo "  Markdown: $MD_OUT"
