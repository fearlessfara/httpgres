#!/usr/bin/env bash
# Phase 9: cold vs warm SDK benches (Rust official client, TypeScript, Python).
# Requires a running gateway + Postgres. Never invents numbers.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

GATEWAY="${HTTPGRES_BENCH_GATEWAY:-http://127.0.0.1:8080}"
CONN="${HTTPGRES_SDK_CONN:-postgresql://httpgres_a:password_a@127.0.0.1/db_a}"
ITERS="${HTTPGRES_SDK_ITERS:-80}"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
RUN_DIR="${HTTPGRES_PERF_RUN_DIR:-/tmp/httpgres-perf/sdk-${STAMP}}"
mkdir -p "$RUN_DIR"
OUT_JSON="$RUN_DIR/sdk-cold-warm.json"
OUT_MD="$RUN_DIR/sdk-cold-warm.md"

curl -sf "${GATEWAY}/health" >/dev/null

PYTHON="${PYTHON:-/usr/bin/python3}"
"$PYTHON" - "$GATEWAY" "$CONN" "$ITERS" "$OUT_JSON" "$OUT_MD" "$ROOT" <<'PY'
import json, os, statistics, subprocess, sys, time, urllib.request
from pathlib import Path

gateway, conn, iters_s, out_json, out_md, root = sys.argv[1:7]
iters = int(iters_s)
results = {"generated_at_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "gateway": gateway, "iterations": iters, "sdks": {}}

def pct(xs, p):
    if not xs:
        return None
    s = sorted(xs)
    i = int(round((p/100)*(len(s)-1)))
    return s[min(i, len(s)-1)]

def summarize(name, cold_ms, warm_ms):
    return {
        "cold_first_ms": cold_ms[0] if cold_ms else None,
        "cold_p50_ms": pct(cold_ms, 50),
        "warm_p50_ms": pct(warm_ms, 50),
        "warm_p95_ms": pct(warm_ms, 95),
        "warm_samples": len(warm_ms),
    }

# --- Rust official client via a tiny one-shot using httpgres-bench official transport ---
# Prefer measuring through the existing release bench binary for consistency.
bench = Path(root) / "target/release/httpgres-bench"
if not bench.exists():
    subprocess.check_call(["cargo", "build", "-p", "httpgres-benchmarks", "--release"], cwd=root)
rust_json = Path(out_json).with_name("rust-official.json")
subprocess.check_call([
    str(bench),
    "--gateway", gateway,
    "--suite", "smoke",
    "--concurrency", "1",
    "--iterations", str(iters),
    "--transports", "httpgres_official_client",
    "--json-out", str(rust_json),
], cwd=root)
rust = json.loads(rust_json.read_text())
r0 = (rust.get("results") or [None])[0]
if r0:
    results["sdks"]["rust_official_client"] = {
        "cold_first_us": r0.get("first_query_us"),
        "init_time_us": r0.get("init_time_us"),
        "warm_p50_us": r0["warm"]["p50_us"],
        "warm_p95_us": r0["warm"]["p95_us"],
        "qps": r0["qps"],
        "notes": "first_query_us ≈ cold; warm_* from harness after warmup",
    }

# --- TypeScript official client: cold = new client each time; warm = reuse ---
ts_dir = Path(root) / "drivers/typescript"
ts_script = Path(out_json).with_name("ts-bench.mjs")
ts_entry = ts_dir / "dist" / "index.js"
if not ts_entry.exists():
    ts_entry = ts_dir / "src" / "index.ts"
ts_script.write_text(f"""
import {{ performance }} from 'node:perf_hooks';
import {{ createRequire }} from 'node:module';
import {{ pathToFileURL }} from 'node:url';

const gateway = {gateway!r};
const conn = {conn!r};
const iters = {iters};
const dist = {str(ts_dir / 'dist' / 'index.js')!r};

let httpgres;
try {{
  httpgres = (await import(pathToFileURL(dist).href)).httpgres;
}} catch {{
  // Fall back to raw fetch keep-alive measurement if package is not built.
  httpgres = null;
}}

async function oneWithSdk(sql) {{
  const t0 = performance.now();
  await sql`SELECT 1::int AS n`;
  return performance.now() - t0;
}}

async function oneFetch() {{
  const t0 = performance.now();
  const res = await fetch(gateway + '/sql', {{
    method: 'POST',
    headers: {{
      'content-type': 'application/json',
      'neon-connection-string': conn,
      'neon-raw-text-output': 'true',
      'neon-array-mode': 'true',
    }},
    body: JSON.stringify({{ query: 'SELECT 1::int AS n', params: [] }}),
  }});
  if (!res.ok) throw new Error('HTTP ' + res.status + ' ' + await res.text());
  await res.json();
  return performance.now() - t0;
}}

const cold = [];
const warm = [];
if (httpgres) {{
  for (let i = 0; i < 5; i++) {{
    const sql = httpgres(conn, {{ endpoint: gateway }});
    cold.push(await oneWithSdk(sql));
  }}
  const sql = httpgres(conn, {{ endpoint: gateway }});
  for (let i = 0; i < iters; i++) {{
    warm.push(await oneWithSdk(sql));
  }}
  console.log(JSON.stringify({{ mode: 'sdk', cold_ms: cold, warm_ms: warm }}));
}} else {{
  for (let i = 0; i < 5; i++) cold.push(await oneFetch());
  for (let i = 0; i < iters; i++) warm.push(await oneFetch());
  console.log(JSON.stringify({{ mode: 'fetch_fallback', cold_ms: cold, warm_ms: warm }}));
}}
""")
try:
    out = subprocess.check_output(["node", str(ts_script)], text=True, cwd=str(ts_dir))
    ts = json.loads(out.strip().splitlines()[-1])
    row = summarize("ts", ts["cold_ms"], ts["warm_ms"])
    row["mode"] = ts.get("mode")
    results["sdks"]["typescript_client"] = row
except Exception as e:
    results["sdks"]["typescript_client"] = {"skipped": str(e)}

# --- Python official transport: cold = new client; warm = reused httpx ---
py_script = Path(out_json).with_name("py-bench.py")
py_root = Path(root) / "drivers/python/src"
py_script.write_text(f"""
import json, sys, time
sys.path.insert(0, {str(py_root)!r})
from httpgres.transport import HttpTransport

gateway = {gateway!r}
conn = {conn!r}
iters = {iters}

cold = []
for _ in range(5):
    t = HttpTransport(conn, endpoint=gateway)
    try:
        t0 = time.perf_counter()
        t.execute("SELECT 1::int AS n")
        cold.append((time.perf_counter() - t0) * 1000.0)
    finally:
        t.close()

warm = []
t = HttpTransport(conn, endpoint=gateway)
try:
    for _ in range(iters):
        t0 = time.perf_counter()
        t.execute("SELECT 1::int AS n")
        warm.append((time.perf_counter() - t0) * 1000.0)
finally:
    t.close()
print(json.dumps({{"mode": "sdk", "cold_ms": cold, "warm_ms": warm}}))
""")
try:
    out = subprocess.check_output([sys.executable, str(py_script)], text=True)
    py = json.loads(out.strip().splitlines()[-1])
    row = summarize("py", py["cold_ms"], py["warm_ms"])
    row["mode"] = py.get("mode")
    results["sdks"]["python_client"] = row
except Exception as e:
    results["sdks"]["python_client"] = {"skipped": str(e)}

Path(out_json).write_text(json.dumps(results, indent=2) + "\n")

lines = [
    "# SDK cold vs warm",
    "",
    "**Real measurements only.**",
    "",
    f"- Gateway: `{gateway}`",
    f"- Iterations (warm): `{iters}`",
    "",
    "| SDK | Cold | Warm p50 | Notes |",
    "|---|---:|---:|---|",
]
for name, data in results["sdks"].items():
    if "skipped" in data:
        lines.append(f"| {name} | - | - | skipped: {data['skipped']} |")
    elif "warm_p50_us" in data:
        cold = data.get("cold_first_us")
        lines.append(f"| {name} | {cold} µs first | {data['warm_p50_us']} µs | qps={data.get('qps')} |")
    else:
        lines.append(
            f"| {name} | {data.get('cold_first_ms')} ms first / p50 {data.get('cold_p50_ms')} | {data.get('warm_p50_ms')} ms | samples={data.get('warm_samples')} |"
        )
Path(out_md).write_text("\n".join(lines) + "\n")
print(Path(out_md).read_text())
print(f"wrote {out_json}")
PY
