#!/usr/bin/env bash
# Phase 10: optional PGO evaluation. Skips cleanly when tooling is missing.
# Never invents numbers. Does not enable PGO in the default release profile.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
RUN_DIR="${HTTPGRES_PERF_RUN_DIR:-/tmp/httpgres-perf/pgo-${STAMP}}"
mkdir -p "$RUN_DIR"
OUT="$RUN_DIR/pgo-eval.md"

{
  echo "# PGO evaluation (Phase 10)"
  echo
  echo "Captured UTC: ${STAMP}"
  echo
} >"$OUT"

if ! command -v rustup >/dev/null 2>&1; then
  echo "SKIP: rustup not found" | tee -a "$OUT"
  exit 0
fi

# Prefer llvm-profdata from the active toolchain when present.
if ! command -v llvm-profdata >/dev/null 2>&1 && ! rustup component list --installed 2>/dev/null | grep -q llvm-tools; then
  echo "SKIP: llvm-profdata / rustup llvm-tools not installed" | tee -a "$OUT"
  echo "Install: \`rustup component add llvm-tools-preview\` then re-run." | tee -a "$OUT"
  echo "Default release profile remains thin LTO without PGO (portable AMD64/ARM64)." | tee -a "$OUT"
  exit 0
fi

PG_HOST="${HTTPGRES_BENCH_PG_HOST:-127.0.0.1}"
PG_PORT="${HTTPGRES_BENCH_PG_PORT:-5432}"

echo "==> building instrumented binary"
export RUSTFLAGS="-Cprofile-generate=${RUN_DIR}/pgodata"
cargo build -p httpgres --release
cp target/release/httpgres "$RUN_DIR/httpgres-instr"

echo "==> training with select_1 / batch_10"
"$RUN_DIR/httpgres-instr" \
  --listen-addr 127.0.0.1:18090 \
  --upstream-host "$PG_HOST" \
  --upstream-port "$PG_PORT" \
  --trusted-local \
  --log-format text \
  >"$RUN_DIR/train.log" 2>&1 &
pid=$!
for _ in $(seq 1 80); do
  curl -sf http://127.0.0.1:18090/health >/dev/null 2>&1 && break
  sleep 0.25
done
cargo build -p httpgres-benchmarks --release
./target/release/httpgres-bench \
  --gateway http://127.0.0.1:18090 \
  --suite core \
  --concurrency 1,16 \
  --iterations 40 \
  --transports httpgres_http1_neon \
  --json-out "$RUN_DIR/train.json" || true
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true

echo "==> merging profiles"
llvm-profdata merge -o "$RUN_DIR/merged.profdata" "$RUN_DIR/pgodata" || {
  echo "SKIP: llvm-profdata merge failed" | tee -a "$OUT"
  exit 0
}

echo "==> building PGO-optimized binary"
export RUSTFLAGS="-Cprofile-use=${RUN_DIR}/merged.profdata -Cllvm-args=-pgo-warn-missing-function"
cargo build -p httpgres --release
cp target/release/httpgres "$RUN_DIR/httpgres-pgo"

echo "==> measuring baseline vs PGO (smoke)"
# Baseline (rebuilt without PGO flags)
unset RUSTFLAGS
cargo build -p httpgres --release
cp target/release/httpgres "$RUN_DIR/httpgres-base"

measure() {
  local name="$1" bin="$2" port="$3"
  "$bin" --listen-addr "127.0.0.1:${port}" --upstream-host "$PG_HOST" --upstream-port "$PG_PORT" \
    --trusted-local --log-format text >"$RUN_DIR/${name}.log" 2>&1 &
  local pid=$!
  for _ in $(seq 1 80); do
    curl -sf "http://127.0.0.1:${port}/health" >/dev/null 2>&1 && break
    sleep 0.25
  done
  ./target/release/httpgres-bench \
    --gateway "http://127.0.0.1:${port}" \
    --suite smoke --concurrency 1 --iterations 120 \
    --transports httpgres_http1_neon \
    --json-out "$RUN_DIR/${name}.json"
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}

measure base "$RUN_DIR/httpgres-base" 18091
measure pgo "$RUN_DIR/httpgres-pgo" 18092

PYTHON="${PYTHON:-/usr/bin/python3}"
"$PYTHON" - "$RUN_DIR" "$OUT" <<'PY'
import json, pathlib, sys
run, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
lines = ["", "| Variant | p50 µs | QPS |", "|---|---:|---:|"]
for name in ("base", "pgo"):
    data = json.loads((run / f"{name}.json").read_text())
    r = (data.get("results") or [None])[0]
    if not r:
        lines.append(f"| {name} | - | - |")
        continue
    lines.append(f"| {name} | {r['warm']['p50_us']} | {r['qps']:.1f} |")
lines += ["", "Keep PGO in default builds only if the win is clear and CI-reproducible across AMD64/ARM64.",
          "This evaluation does **not** change `[profile.release]`."]
out.write_text(out.read_text() + "\n".join(lines) + "\n")
print(out.read_text())
PY
