# Observability

HTTPgres is Prometheus-first. Optional OpenTelemetry span export is available when built with the `otel` feature and `HTTPGRES_OTEL_ENDPOINT` (or `OTEL_EXPORTER_OTLP_ENDPOINT`) is set. **Prometheus `/metrics` remains the primary operational signal.** Grafana and the Compose stack under `deploy/observability/` are optional — nothing in production requires them.

Metric semantics, units, and cardinality rules: [metrics.md](metrics.md).

## Endpoints

| Path | Purpose |
|------|---------|
| `GET /health` | Liveness |
| `GET /ready` | Readiness |
| `GET /metrics` | Prometheus scrape |

When `HTTPGRES_METRICS_LISTEN_ADDR` (or the equivalent CLI flag) is set, `/metrics` (and health/ready) move to that management listener and are removed from the main SQL listener.

Kubernetes examples already set scrape annotations on the pod template (`prometheus.io/scrape`, port `8080`, path `/metrics`) in [`deploy/kubernetes/httpgres.yaml`](../deploy/kubernetes/httpgres.yaml).

## Local Prometheus + Grafana (optional)

From the repository root, with the app stack (or any reachable gateway) available:

```bash
# Gateway + Postgres (root compose) and Prom/Grafana together:
docker compose -f docker-compose.yml -f deploy/observability/docker-compose.yml up --build

# Or only Prom/Grafana (edit prometheus.yml target if the gateway is not
# reachable as hostname `httpgres:8080` on a shared Docker network):
docker compose -f deploy/observability/docker-compose.yml up -d
```

| Service | URL |
|---------|-----|
| Grafana | http://127.0.0.1:3000 (`admin` / `admin`) |
| Prometheus | http://127.0.0.1:9090 |
| Gateway metrics | http://127.0.0.1:8080/metrics |

Dashboards are provisioned from:

- [`deploy/observability/grafana/httpgres-overview.json`](../deploy/observability/grafana/httpgres-overview.json)
- [`deploy/observability/grafana/httpgres-pooling.json`](../deploy/observability/grafana/httpgres-pooling.json)
- [`deploy/observability/grafana/httpgres-performance-breakdown.json`](../deploy/observability/grafana/httpgres-performance-breakdown.json)

Import the same JSON into an existing Grafana if you already run Prometheus.

Scrape config: [`deploy/observability/prometheus.yml`](../deploy/observability/prometheus.yml).

## Dashboards

Variables: **Datasource**, **Instance** (multi), and **Endpoint** where request-path histograms apply (`sql` / `v1_query`).

### Overview

Traffic (RPS, queries/s), error/reject/cancel rates, request latency p50/p95/p99/p99.9, stage p95 snapshot, rows/s, average request/response size, HTTP vs WebSocket activity, pool gauges. Optional process/container memory panels only populate if another exporter provides those series.

### Connection pool

Upstream held connections, active/idle/waiting, utilisation, acquire/wait/connect latency, reuse vs new, recycle latency and mode mix, invalidations/evictions, statement cache hit/miss/evict and prepare latency.

Connecting/recycling gauges and a dedicated acquire-timeout counter are **not** exported yet; panels document substitutes (wait gauge, connect/recycle histograms, error rates).

### Performance breakdown

Independent panels for auth, pool wait/acquire, prepare, first row, DB stream, encode, **approximate** gateway processing, commit/rollback, and recycle — each with its own `histogram_quantile` series. A final panel shows average response bytes alongside encode latency.

## PromQL conventions

```promql
histogram_quantile(
  0.99,
  sum by (le) (
    rate(httpgres_request_duration_seconds_bucket{instance=~"$instance"}[$__rate_interval])
  )
)
```

- Always aggregate `_bucket` with `sum by (le, …)` before `histogram_quantile`.
- Never subtract percentile series (e.g. request p99 − DB p99) to invent gateway time — use `httpgres_gateway_processing_duration_seconds` instead, knowing it is approximate.
- Never sum overlapping stage percentiles to reconstruct total latency.

## Alert examples

[`deploy/observability/alerts.example.yml`](../deploy/observability/alerts.example.yml) includes optional rules for high pool utilisation, waiters, recycle latency, auth failures, error/reject rates, gateway-processing regression, and low statement-cache hit ratio. Thresholds are **lab defaults** — tune against baselines before paging.

## Timing logs and Server-Timing

Operator flags (see serve CLI / env) can enable:

- Optional `Server-Timing` response header (off by default)
- Detailed stage logs (`httpgres_timing`) always or sampled
- Slow-request thresholds for total / pool / gateway / encode

Audit logs can include `duration_us` and optional safe stage fields. Never log SQL text or credentials in timing output.

Official SDKs expose optional diagnostics hooks that surface client duration and
parsed `Server-Timing` without changing query return types — see
[serverless.md](serverless.md).

## Related

- [metrics.md](metrics.md) — full metric catalogue
- [pooling.md](pooling.md) — pool behaviour
- [deployment.md](deployment.md) — deploy surface
- [performance.md](performance.md) — baselines
