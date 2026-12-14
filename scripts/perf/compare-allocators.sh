#!/usr/bin/env bash
# Phase 10: A/B default vs mimalloc vs jemalloc on a tiny Neon select_1 suite.
# Keeps results under a run dir; does not change the default allocator.
# Never invents numbers. No target-cpu=native.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

GATEWAY_BASE_PORT="${HTTPGRES_ALLOC_BASE_PORT:-18080}"
PG_HOST="${HTTPGRES_BENCH_PG_HOST:-127.0.0.1}"
PG_PORT="${HTTPGRES_BENCH_PG_PORT:-5432}"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
RUN_DIR="${HTTPGRES_PERF_RUN_DIR:-/tmp/httpgres-perf/alloc-${STAMP}}"
mkdir -p "$RUN_DIR"

./scripts/perf/capture-host.sh "$RUN_DIR/host.txt"

VARIANTS=(default mimalloc jemalloc)
SUMMARY="$RUN_DIR/allocator-compare.md"
{
  echo "# Allocator compare (Phase 10)"
  echo
  echo "**Real measurements only.** Suite: Neon HTTP/1.1 \`select_1\` c=1, release builds."
  echo
  echo "| Variant | p50 µs | QPS | peak RSS kB | notes |"
  echo "|---|---:|---:|---:|---|"
} >"$SUMMARY"

cleanup_pids=()
cleanup() {
  for p in "${cleanup_pids[@]:-}"; do
    kill "$p" 2>/dev/null || true
  done
}
trap cleanup EXIT

idx=0
for variant in "${VARIANTS[@]}"; do
  port=$((GATEWAY_BASE_PORT + idx))
  idx=$((idx + 1))
  feature_args=()
  bin="$RUN_DIR/httpgres-${variant}"
  case "$variant" in
    default)
      echo "==> building default allocator → $bin"
      cargo build -p httpgres --release
      cp target/release/httpgres "$bin"
      ;;
    mimalloc)
      echo "==> building mimalloc → $bin"
      cargo build -p httpgres --release --features mimalloc
      cp target/release/httpgres "$bin"
      ;;
    jemalloc)
      echo "==> building jemalloc → $bin"
      cargo build -p httpgres --release --features jemalloc
      cp target/release/httpgres "$bin"
      ;;
  esac

  echo "==> starting $variant on 127.0.0.1:${port}"
  "$bin" \
    --listen-addr "127.0.0.1:${port}" \
    --upstream-host "$PG_HOST" \
    --upstream-port "$PG_PORT" \
    --trusted-local \
    --max-connections 100 \
    --log-format text \
    >"$RUN_DIR/${variant}.log" 2>&1 &
  pid=$!
  cleanup_pids+=("$pid")
  export HTTPGRES_BENCH_GATEWAY_PID="$pid"

  for _ in $(seq 1 80); do
    if curl -sf "http://127.0.0.1:${port}/health" >/dev/null 2>&1; then
      break
    fi
    sleep 0.25
  done
  curl -sf "http://127.0.0.1:${port}/health" >/dev/null

  cargo build -p httpgres-benchmarks --release
  json_out="$RUN_DIR/${variant}.json"
  ./target/release/httpgres-bench \
    --gateway "http://127.0.0.1:${port}" \
    --pg-host "$PG_HOST" \
    --pg-port "$PG_PORT" \
    --pgbouncer-port 0 \
    --suite smoke \
    --concurrency 1 \
    --iterations 120 \
    --transports httpgres_http1_neon \
    --json-out "$json_out" \
    --md-out "$RUN_DIR/${variant}.md"

  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  # Remove from cleanup list by zeroing — keep simple: leave trap harmless.

  PYTHON="${PYTHON:-/usr/bin/python3}"
"$PYTHON" - "$json_out" "$variant" "$SUMMARY" <<'PY'
import json, sys
path, variant, summary = sys.argv[1:4]
with open(path) as f:
    data = json.load(f)
rows = data.get("results") or []
if not rows:
    line = f"| {variant} | - | - | - | no results |"
else:
    r = rows[0]
    warm = r.get("warm") or {}
    res = r.get("resources") or {}
    rss = res.get("peak_rss_kb") or res.get("gateway_rss_kb") or "-"
    line = f"| {variant} | {warm.get('p50_us', '-')} | {r.get('qps', 0):.1f} | {rss} | |"
with open(summary, "a") as f:
    f.write(line + "\n")
print(line)
PY
done

{
  echo
  echo "## Decision rule"
  echo
  echo "- Keep an alternate allocator in the **default** binary only if it shows a clear,"
  echo "  portable win on this smoke (and preferably extended) suite without regressions."
  echo "- This script does **not** flip the default; record the table in \`docs/performance-results.md\`."
  echo "- PGO is evaluated separately via \`scripts/perf/run-pgo-eval.sh\`."
} >>"$SUMMARY"

echo "==> wrote $SUMMARY"
cat "$SUMMARY"
