# Allocator compare (Phase 10)

**Real measurements only.** Suite: Neon HTTP/1.1 `select_1` c=1, release builds.

| Variant | p50 µs | QPS | peak RSS kB | notes |
|---|---:|---:|---:|---|
| default | 250 | 2862.9 | 10880 | |
| mimalloc | 229 | 3831.2 | 12320 | |
| jemalloc | 212 | 4055.5 | 13488 | |

## Decision rule

- Keep an alternate allocator in the **default** binary only if it shows a clear,
  portable win on this smoke (and preferably extended) suite without regressions.
- This script does **not** flip the default; record the table in `docs/performance-results.md`.
- PGO is evaluated separately via `scripts/perf/run-pgo-eval.sh`.
