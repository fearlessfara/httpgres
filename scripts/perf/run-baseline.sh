#!/usr/bin/env bash
# Phase 0 performance baseline runner (release builds, real measurements only).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

GATEWAY="${HTTPGRES_BENCH_GATEWAY:-http://127.0.0.1:8080}"
PG_HOST="${HTTPGRES_BENCH_PG_HOST:-127.0.0.1}"
PG_PORT="${HTTPGRES_BENCH_PG_PORT:-5432}"
PGBOUNCER_PORT="${HTTPGRES_BENCH_PGBOUNCER_PORT:-0}"
LISTEN="${HTTPGRES_BENCH_LISTEN:-127.0.0.1:8080}"
SUITE="${HTTPGRES_PERF_SUITE:-quick-baseline}"
START_GATEWAY="${HTTPGRES_BENCH_START_GATEWAY:-1}"
ITERATIONS="${HTTPGRES_PERF_ITERATIONS:-80}"
CONCURRENCY="${HTTPGRES_PERF_CONCURRENCY:-1,4,16,32,64}"
TRANSPORTS="${HTTPGRES_PERF_TRANSPORTS:-direct_postgres,direct_postgres_prepared,httpgres_http1_neon,httpgres_native_v1,httpgres_official_client,httpgres_websocket_bridge}"
# Empty or 0 = iteration mode (default). Set HTTPGRES_BENCH_DURATION_SECS for
# sustained wall-clock windows (preferred for high-c honesty).
DURATION_SECS="${HTTPGRES_BENCH_DURATION_SECS:-0}"
OUT_DIR="${HTTPGRES_PERF_OUT:-docs}"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
RUN_DIR="${HTTPGRES_PERF_RUN_DIR:-/tmp/httpgres-perf/${STAMP}}"
mkdir -p "$OUT_DIR" "$RUN_DIR"

# Document PgBouncer skip when the optional transport is absent from the list
# or the port is 0 (harness bails with "pgbouncer disabled").
if [[ "$PGBOUNCER_PORT" == "0" ]] || [[ ",${TRANSPORTS}," != *",pgbouncer,"* ]]; then
  echo "==> PgBouncer: skipped (set HTTPGRES_BENCH_PGBOUNCER_PORT + include pgbouncer in HTTPGRES_PERF_TRANSPORTS)"
  echo "pgbouncer: skipped (port=${PGBOUNCER_PORT})" >>"$RUN_DIR/skips.txt"
fi

echo "==> host fingerprint"
./scripts/perf/capture-host.sh "$RUN_DIR/host.txt"
cp "$RUN_DIR/host.txt" "$OUT_DIR/performance-host.txt"

echo "==> checking Postgres at ${PG_HOST}:${PG_PORT}"
pg_ok=0
if command -v psql >/dev/null 2>&1; then
  if PGPASSWORD="${HTTPGRES_BENCH_PASSWORD:-password_a}" psql \
    -h "$PG_HOST" -p "$PG_PORT" \
    -U "${HTTPGRES_BENCH_USER:-httpgres_a}" \
    -d "${HTTPGRES_BENCH_DB:-db_a}" \
    -c 'SELECT 1' >/dev/null; then
    pg_ok=1
  fi
elif command -v docker >/dev/null 2>&1; then
  # Lab without host psql: probe via the compose Postgres container when present.
  if docker compose exec -T postgres pg_isready -U postgres >/dev/null 2>&1; then
    pg_ok=1
  fi
fi
if [[ "$pg_ok" != "1" ]]; then
  # Last resort: TCP accept on the port (does not validate credentials).
  PYTHON="${PYTHON:-/usr/bin/python3}"
  if "$PYTHON" - "$PG_HOST" "$PG_PORT" <<'PY'
import socket, sys
host, port = sys.argv[1], int(sys.argv[2])
s = socket.create_connection((host, port), timeout=3)
s.close()
PY
  then
    echo "==> Postgres TCP open (no psql; credential check deferred to harness)"
    pg_ok=1
  fi
fi
if [[ "$pg_ok" != "1" ]]; then
  echo "ERROR: Postgres not reachable at ${PG_HOST}:${PG_PORT}" >&2
  exit 1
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
    --max-batch-queries 100 \
    --max-response-bytes $((4 * 1024 * 1024)) \
    --log-format text \
    >"$RUN_DIR/gateway.log" 2>&1 &
  GW_PID=$!
  export HTTPGRES_BENCH_GATEWAY_PID="$GW_PID"
  for _ in $(seq 1 80); do
    if curl -sf "${GATEWAY}/health" >/dev/null 2>&1; then
      break
    fi
    sleep 0.25
  done
  curl -sf "${GATEWAY}/health" >/dev/null
else
  # Best-effort PID discovery for RSS sampling.
  export HTTPGRES_BENCH_GATEWAY_PID="${HTTPGRES_BENCH_GATEWAY_PID:-}"
fi

echo "==> building httpgres-bench (release)"
cargo build -p httpgres-benchmarks --release

JSON_OUT="$RUN_DIR/performance-baseline.json"
MD_OUT="$RUN_DIR/performance-baseline.md"

DURATION_ARGS=()
if [[ -n "$DURATION_SECS" && "$DURATION_SECS" != "0" ]]; then
  DURATION_ARGS+=(--duration-secs "$DURATION_SECS")
  echo "==> duration-secs=${DURATION_SECS}"
fi

echo "==> running suite=${SUITE} concurrency=${CONCURRENCY}"
# macOS bash 3.2 + `set -u` rejects empty `"${arr[@]}"`; expand only when set.
./target/release/httpgres-bench \
  --gateway "$GATEWAY" \
  --pg-host "$PG_HOST" \
  --pg-port "$PG_PORT" \
  --pgbouncer-host "$PG_HOST" \
  --pgbouncer-port "$PGBOUNCER_PORT" \
  --suite "$SUITE" \
  --concurrency "$CONCURRENCY" \
  --iterations "$ITERATIONS" \
  --transports "$TRANSPORTS" \
  ${DURATION_ARGS[@]+"${DURATION_ARGS[@]}"} \
  --json-out "$JSON_OUT" \
  --md-out "$MD_OUT"

# Promote machine-readable outputs. Never overwrite a frozen Phase 0 baseline
# unless HTTPGRES_PERF_WRITE_BASELINE=1 is set explicitly.
if [[ "${HTTPGRES_PERF_WRITE_BASELINE:-0}" == "1" ]]; then
  cp "$JSON_OUT" "$OUT_DIR/performance-baseline.json"
  cp "$MD_OUT" "$OUT_DIR/performance-baseline.md"
  cp "$RUN_DIR/host.txt" "$OUT_DIR/performance-host.txt"
  echo "==> wrote Phase 0 baseline docs (HTTPGRES_PERF_WRITE_BASELINE=1)"
fi
cp "$JSON_OUT" "$OUT_DIR/performance-results.json"
# Markdown narrative in docs/performance-results.md is hand-maintained; keep
# the raw harness table alongside the run dir.
cp "$MD_OUT" "$RUN_DIR/performance-results-table.md"

echo "==> results"
echo "  run dir: $RUN_DIR"
echo "  docs JSON: $OUT_DIR/performance-results.json"
