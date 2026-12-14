#!/usr/bin/env python3
"""Compare two httpgres-bench JSON outputs (base vs head).

Produces machine-readable JSON and a human-readable Markdown summary suitable
for GitHub Actions job summaries. Does **not** invent numbers.

Exit codes:
  0 — comparison completed; no threshold breach (or --warn-only)
  1 — comparison completed; one or more regression thresholds breached
  2 — usage / I/O / schema error

Threshold defaults are investigation triggers for noisy shared runners — they
do not fail every PR by themselves unless this script is wired as a hard gate.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any


DEFAULT_THRESHOLDS = {
    "throughput_decrease_pct": 5.0,
    "p50_increase_pct": 5.0,
    "p99_increase_pct": 10.0,
    "rss_increase_pct": 10.0,
    "min_success_rate": 0.9,
}


def load_json(path: Path) -> dict[str, Any]:
    with path.open(encoding="utf-8") as f:
        return json.load(f)


def result_key(row: dict[str, Any]) -> tuple[Any, ...]:
    return (
        row.get("workload"),
        row.get("transport"),
        int(row.get("concurrency", -1)),
    )


def index_results(doc: dict[str, Any]) -> dict[tuple[Any, ...], dict[str, Any]]:
    out: dict[tuple[Any, ...], dict[str, Any]] = {}
    for row in doc.get("results") or []:
        out[result_key(row)] = row
    return out


def pct_change(base: float, head: float) -> float | None:
    if base == 0:
        return None if head == 0 else float("inf")
    return ((head - base) / abs(base)) * 100.0


def warm_metric(row: dict[str, Any], name: str) -> float | None:
    warm = row.get("warm") or {}
    val = warm.get(name)
    if val is None:
        return None
    return float(val)


def success_rate(row: dict[str, Any]) -> float:
    if row.get("success_rate") is not None:
        return float(row["success_rate"])
    attempted = float(row.get("attempted") or 0)
    success = float(row.get("success") or 0)
    return (success / attempted) if attempted > 0 else 0.0


def compare_pair(
    base: dict[str, Any],
    head: dict[str, Any],
    thresholds: dict[str, float],
) -> dict[str, Any]:
    key = result_key(base)
    qps_base = float(base.get("qps") or 0.0)
    qps_head = float(head.get("qps") or 0.0)
    p50_base = warm_metric(base, "p50_us")
    p50_head = warm_metric(head, "p50_us")
    p99_base = warm_metric(base, "p99_us")
    p99_head = warm_metric(head, "p99_us")
    rss_base = base.get("gateway_rss_delta_bytes")
    rss_head = head.get("gateway_rss_delta_bytes")
    if rss_base is None:
        rss_base = base.get("peak_rss_bytes")
    if rss_head is None:
        rss_head = head.get("peak_rss_bytes")

    deltas = {
        "qps_pct": pct_change(qps_base, qps_head),
        "p50_us_pct": (
            pct_change(p50_base, p50_head)
            if p50_base is not None and p50_head is not None
            else None
        ),
        "p99_us_pct": (
            pct_change(p99_base, p99_head)
            if p99_base is not None and p99_head is not None
            else None
        ),
        "rss_pct": (
            pct_change(float(rss_base), float(rss_head))
            if rss_base is not None and rss_head is not None
            else None
        ),
    }

    breaches: list[str] = []
    sr_head = success_rate(head)
    if sr_head < thresholds["min_success_rate"]:
        breaches.append(
            f"success_rate={sr_head:.3f} < min_success_rate={thresholds['min_success_rate']}"
        )
    qps_pct = deltas["qps_pct"]
    if qps_pct is not None and qps_pct < -thresholds["throughput_decrease_pct"]:
        breaches.append(
            f"qps {qps_pct:+.1f}% (decrease > {thresholds['throughput_decrease_pct']}%)"
        )
    p50_pct = deltas["p50_us_pct"]
    if p50_pct is not None and p50_pct > thresholds["p50_increase_pct"]:
        breaches.append(
            f"p50 {p50_pct:+.1f}% (increase > {thresholds['p50_increase_pct']}%)"
        )
    p99_pct = deltas["p99_us_pct"]
    if p99_pct is not None and p99_pct > thresholds["p99_increase_pct"]:
        breaches.append(
            f"p99 {p99_pct:+.1f}% (increase > {thresholds['p99_increase_pct']}%)"
        )
    rss_pct = deltas["rss_pct"]
    if rss_pct is not None and rss_pct > thresholds["rss_increase_pct"]:
        breaches.append(
            f"rss {rss_pct:+.1f}% (increase > {thresholds['rss_increase_pct']}%)"
        )

    return {
        "workload": key[0],
        "transport": key[1],
        "concurrency": key[2],
        "base": {
            "qps": qps_base,
            "p50_us": p50_base,
            "p99_us": p99_base,
            "success_rate": success_rate(base),
        },
        "head": {
            "qps": qps_head,
            "p50_us": p50_head,
            "p99_us": p99_head,
            "success_rate": sr_head,
        },
        "deltas_pct": deltas,
        "breaches": breaches,
    }


def render_md(report: dict[str, Any]) -> str:
    lines = [
        "# Performance comparison",
        "",
        f"- Base: `{report.get('base_label', 'base')}`",
        f"- Head: `{report.get('head_label', 'head')}`",
        f"- Matched rows: **{report['matched']}**",
        f"- Missing in head: **{len(report['missing_in_head'])}**",
        f"- Extra in head: **{len(report['extra_in_head'])}**",
        f"- Breaches: **{report['breach_count']}**",
        "",
        "| Workload | Transport | c | Base QPS | Head QPS | Δ QPS | Base p50 | Head p50 | Δ p50 | Flags |",
        "|---|---|---:|---:|---:|---:|---:|---:|---:|---|",
    ]
    for row in report["comparisons"]:
        d = row["deltas_pct"]
        qps = d.get("qps_pct")
        p50 = d.get("p50_us_pct")
        flags = ", ".join(row["breaches"]) if row["breaches"] else ""
        lines.append(
            "| {w} | {t} | {c} | {bq:.1f} | {hq:.1f} | {dq} | {bp} | {hp} | {dp} | {f} |".format(
                w=row["workload"],
                t=row["transport"],
                c=row["concurrency"],
                bq=row["base"]["qps"],
                hq=row["head"]["qps"],
                dq=f"{qps:+.1f}%" if qps is not None else "—",
                bp=f"{row['base']['p50_us']:.0f}" if row["base"]["p50_us"] is not None else "—",
                hp=f"{row['head']['p50_us']:.0f}" if row["head"]["p50_us"] is not None else "—",
                dp=f"{p50:+.1f}%" if p50 is not None else "—",
                f=flags,
            )
        )
    if report["missing_in_head"]:
        lines.extend(["", "## Missing in head", ""])
        for k in report["missing_in_head"]:
            lines.append(f"- `{k}`")
    if report["notes"]:
        lines.extend(["", "## Notes", "", report["notes"]])
    lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True, type=Path, help="Baseline bench JSON")
    parser.add_argument("--head", required=True, type=Path, help="Candidate bench JSON")
    parser.add_argument("--json-out", type=Path, help="Write machine-readable comparison JSON")
    parser.add_argument("--md-out", type=Path, help="Write Markdown summary")
    parser.add_argument("--base-label", default="base")
    parser.add_argument("--head-label", default="head")
    parser.add_argument(
        "--thresholds",
        type=Path,
        help="Optional JSON overriding DEFAULT_THRESHOLDS keys",
    )
    parser.add_argument(
        "--warn-only",
        action="store_true",
        help="Always exit 0 after a successful comparison (report breaches only)",
    )
    args = parser.parse_args()

    thresholds = dict(DEFAULT_THRESHOLDS)
    if args.thresholds:
        overrides = load_json(args.thresholds)
        # Allow either flat keys or {"thresholds": {...}}
        if isinstance(overrides.get("thresholds"), dict):
            thresholds.update({k: float(v) for k, v in overrides["thresholds"].items()})
        else:
            for k in DEFAULT_THRESHOLDS:
                if k in overrides:
                    thresholds[k] = float(overrides[k])

    base_doc = load_json(args.base)
    head_doc = load_json(args.head)
    base_idx = index_results(base_doc)
    head_idx = index_results(head_doc)

    comparisons: list[dict[str, Any]] = []
    missing_in_head: list[str] = []
    for key, base_row in sorted(base_idx.items(), key=lambda kv: (str(kv[0][0]), str(kv[0][1]), kv[0][2])):
        head_row = head_idx.get(key)
        if head_row is None:
            missing_in_head.append(str(key))
            continue
        comparisons.append(compare_pair(base_row, head_row, thresholds))

    extra_in_head = [
        str(k) for k in sorted(head_idx.keys(), key=lambda k: (str(k[0]), str(k[1]), k[2]))
        if k not in base_idx
    ]
    breach_count = sum(1 for c in comparisons if c["breaches"])

    report = {
        "base_label": args.base_label,
        "head_label": args.head_label,
        "thresholds": thresholds,
        "matched": len(comparisons),
        "missing_in_head": missing_in_head,
        "extra_in_head": extra_in_head,
        "breach_count": breach_count,
        "comparisons": comparisons,
        "notes": (
            "Shared-runner noise is expected. Prefer --warn-only on PRs; "
            "use scheduled/manual runs for hard investigation gates."
        ),
    }

    md = render_md(report)
    print(md)

    if args.json_out:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if args.md_out:
        args.md_out.parent.mkdir(parents=True, exist_ok=True)
        args.md_out.write_text(md, encoding="utf-8")

    if args.warn_only:
        return 0
    return 1 if breach_count else 0


if __name__ == "__main__":
    sys.exit(main())
