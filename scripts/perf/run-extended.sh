#!/usr/bin/env bash
# Fuller Phase 0/gaps matrix: concurrency through 256 + extended workloads.
# Never invents numbers. PgBouncer is included only when a port is configured.
#
# Optional sustained window: set HTTPGRES_BENCH_DURATION_SECS (>0) to pass
# --duration-secs through to httpgres-bench (default empty/0 = iteration mode).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

export HTTPGRES_PERF_SUITE="${HTTPGRES_PERF_SUITE:-extended}"
export HTTPGRES_PERF_CONCURRENCY="${HTTPGRES_PERF_CONCURRENCY:-1,4,16,32,64,128,256}"
export HTTPGRES_PERF_ITERATIONS="${HTTPGRES_PERF_ITERATIONS:-60}"
export HTTPGRES_PERF_TRANSPORTS="${HTTPGRES_PERF_TRANSPORTS:-direct_postgres,direct_postgres_prepared,httpgres_http1_neon,httpgres_native_v1,httpgres_official_client}"

# Pass through when set; empty/0 keeps iteration-mode default in run-baseline.sh.
if [[ -n "${HTTPGRES_BENCH_DURATION_SECS:-}" ]]; then
  export HTTPGRES_BENCH_DURATION_SECS
  echo "==> duration-secs=${HTTPGRES_BENCH_DURATION_SECS} (from HTTPGRES_BENCH_DURATION_SECS)"
fi

PGBOUNCER_PORT="${HTTPGRES_BENCH_PGBOUNCER_PORT:-0}"
if [[ "$PGBOUNCER_PORT" != "0" ]]; then
  export HTTPGRES_PERF_TRANSPORTS="${HTTPGRES_PERF_TRANSPORTS},pgbouncer"
  echo "==> PgBouncer enabled on port ${PGBOUNCER_PORT}"
else
  echo "==> PgBouncer skipped (HTTPGRES_BENCH_PGBOUNCER_PORT=0 or unset)"
  echo "    To compare: start pgbouncer (see tests/benchmarks/pgbouncer.example.ini)"
  echo "    and re-run with HTTPGRES_BENCH_PGBOUNCER_PORT=6432"
fi

exec ./scripts/perf/run-baseline.sh
