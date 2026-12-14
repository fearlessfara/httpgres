#!/usr/bin/env bash
# Capture lab host / compiler / Postgres fingerprint for performance docs.
set -euo pipefail

OUT="${1:-/dev/stdout}"
{
  echo "captured_at_utc=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "uname=$(uname -srvmo)"
  echo "cpus=$(nproc 2>/dev/null || echo unknown)"
  if command -v lscpu >/dev/null 2>&1; then
    model=$(lscpu | awk -F: '/Model name/ {gsub(/^[ \t]+/,"",$2); print $2; exit}')
    echo "cpu_model=${model}"
  fi
  echo "mem_total_kb=$(awk '/MemTotal/ {print $2}' /proc/meminfo 2>/dev/null || echo unknown)"
  if command -v rustc >/dev/null 2>&1; then
    echo "rustc=$(rustc --version)"
  fi
  if command -v cargo >/dev/null 2>&1; then
    echo "cargo=$(cargo --version)"
  fi
  if command -v psql >/dev/null 2>&1; then
    echo "psql_client=$(psql --version | head -1)"
    PGVER=$(PGPASSWORD="${HTTPGRES_BENCH_PASSWORD:-password_a}" psql \
        -h "${HTTPGRES_BENCH_PG_HOST:-127.0.0.1}" \
        -p "${HTTPGRES_BENCH_PG_PORT:-5432}" \
        -U "${HTTPGRES_BENCH_USER:-httpgres_a}" \
        -d "${HTTPGRES_BENCH_DB:-db_a}" \
        -Atqc 'SHOW server_version' 2>/dev/null || true)
    echo "postgres_server_version=${PGVER:-unavailable}"
  fi
} >"$OUT"

echo "wrote $OUT" >&2
