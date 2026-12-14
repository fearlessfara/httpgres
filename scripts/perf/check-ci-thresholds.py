#!/usr/bin/env python3
"""Compare httpgres-bench JSON output against checked-in CI smoke thresholds.

Fails (exit 1) when QPS is below floor, p50 is above ceiling, success_rate is
too low, or no matching result row exists. Never invents baseline numbers —
thresholds live in tests/benchmarks/ci-thresholds.json.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any


def load_json(path: Path) -> dict[str, Any]:
    with path.open(encoding="utf-8") as f:
        return json.load(f)


def find_result(results: list[dict[str, Any]], check: dict[str, Any]) -> dict[str, Any] | None:
    for row in results:
        if (
            row.get("workload") == check["workload"]
            and row.get("transport") == check["transport"]
            and int(row.get("concurrency", -1)) == int(check["concurrency"])
        ):
            return row
    return None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--results",
        required=True,
        type=Path,
        help="Path to httpgres-bench --json-out file",
    )
    parser.add_argument(
        "--thresholds",
        required=True,
        type=Path,
        help="Path to ci-thresholds.json",
    )
    args = parser.parse_args()

    results_doc = load_json(args.results)
    thresholds = load_json(args.thresholds)
    results = results_doc.get("results") or []
    checks = thresholds.get("checks") or []

    if not checks:
        print("ERROR: thresholds file has no checks", file=sys.stderr)
        return 1

    print(f"mode={thresholds.get('mode', 'unknown')}")
    if notes := thresholds.get("notes"):
        print(f"notes: {notes}")

    failures: list[str] = []
    for check in checks:
        label = (
            f"{check['transport']} / {check['workload']} @ c={check['concurrency']}"
        )
        row = find_result(results, check)
        if row is None:
            failures.append(f"{label}: no matching result row")
            continue

        attempted = int(row.get("attempted") or 0)
        success = int(row.get("success") or 0)
        failed = int(row.get("failed") or 0)
        # Prefer explicit success_rate; fall back to success/attempted.
        if "success_rate" in row and row["success_rate"] is not None:
            success_rate = float(row["success_rate"])
        elif attempted > 0:
            success_rate = success / attempted
        else:
            success_rate = 0.0

        qps = float(row.get("qps") or 0.0)
        warm = row.get("warm") or {}
        p50 = float(warm.get("p50_us") or 0.0)

        print(
            f"check {label}: qps={qps:.1f} p50_us={p50:.0f} "
            f"success_rate={success_rate:.3f} "
            f"attempted={attempted} success={success} failed={failed}"
        )

        min_qps = float(check.get("min_qps", 0))
        max_p50 = float(check.get("max_p50_us", float("inf")))
        min_sr = float(check.get("min_success_rate", 0.0))

        if attempted <= 0:
            failures.append(f"{label}: attempted={attempted} (expected > 0)")
        if success_rate < min_sr:
            failures.append(
                f"{label}: success_rate={success_rate:.3f} < min_success_rate={min_sr}"
            )
        if qps < min_qps:
            failures.append(f"{label}: qps={qps:.1f} < min_qps={min_qps}")
        if p50 > max_p50:
            failures.append(f"{label}: p50_us={p50:.0f} > max_p50_us={max_p50:.0f}")

    if failures:
        print("THRESHOLD FAILURES:", file=sys.stderr)
        for msg in failures:
            print(f"  - {msg}", file=sys.stderr)
        return 1

    print("all CI smoke thresholds passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
