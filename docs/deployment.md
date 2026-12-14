# Deployment

HTTPgres is a single statically linked Rust binary (also shipped as a Docker image). It speaks to one allowlisted upstream PostgreSQL host/port.

## Docker Compose

Repository root `docker-compose.yml` runs Postgres 16 + HTTPgres:

```bash
docker compose up --build
```

| Service | Address |
|---------|---------|
| Gateway | `http://127.0.0.1:8080` |
| Postgres | `127.0.0.1:5432` (password `postgres`) |

Compose sets `HTTPGRES_TLS_TERMINATED_EXTERNALLY=true` so the published port can listen without in-process certs. For production, put TLS in front (see [tls.md](tls.md)) and do not expose the gateway publicly without a Tunnel or reverse proxy.

Configuration defaults live in `.env.example`.

### Image build

The default image is a multi-stage **distroless** runtime (`gcr.io/distroless/cc-debian13:nonroot`) built from `rust:1-trixie`. A `debug` target adds busybox for troubleshooting.

```bash
docker build -t httpgres:local .
docker build --target debug -t httpgres:debug .
docker run --rm -p 8080:8080 \
  -e HTTPGRES_UPSTREAM_HOST=host.docker.internal \
  -e HTTPGRES_TLS_TERMINATED_EXTERNALLY=true \
  httpgres:local
```

Multi-architecture images (`linux/amd64`, `linux/arm64`) are prepared via `.github/workflows/docker.yml` (runtime + debug). Registry push is **off by default** until authorised — see [distribution.md](distribution.md).

**Image size / cold-start:** pending measurement (record digest-pinned image size and gateway `/health` cold-start once measured on CI or a lab host; do not invent numbers).

## Cloudflare Tunnel

Recommended edge path for private Postgres without opening inbound ports:

```text
Client --HTTPS--> Cloudflare --tunnel--> cloudflared --HTTP--> HTTPgres --PG--> Postgres
```

1. Run HTTPgres on a private interface (or loopback behind `cloudflared`).
2. Set `HTTPGRES_TLS_TERMINATED_EXTERNALLY=true`.
3. Point a Tunnel public hostname at `http://127.0.0.1:8080` (or the Compose service name on a shared Docker network).
4. Optionally set `HTTPGRES_TRUST_FORWARDED_HEADERS=true` **only** when the Tunnel is the sole ingress and injects trustworthy client IPs (auth lockout uses them).

Do not publish the gateway port on `0.0.0.0` to the Internet when using Tunnel.

Detailed TLS modes: [tls.md](tls.md). Threat boundaries: [threat-model.md](threat-model.md).

## Kubernetes

A minimal Deployment + Service example is in [`deploy/kubernetes/httpgres.yaml`](../deploy/kubernetes/httpgres.yaml).

Checklist:

- Provide upstream host/port via ConfigMap/Secret env (`HTTPGRES_UPSTREAM_*`).
- Terminate TLS at Ingress / Gateway API / Cloudflare Tunnel; set `HTTPGRES_TLS_TERMINATED_EXTERNALLY=true`.
- Use a `NetworkPolicy` so only the ingress/tunnel path can reach the Service.
- Mount TLS secrets only if using in-process rustls (`HTTPGRES_TLS_CERT` / `HTTPGRES_TLS_KEY`).
- Scrape `GET /metrics` from the Prometheus annotations or a PodMonitor.
- Readiness: `GET /ready`; liveness: `GET /health`.

Horizontal scaling: each replica has its **own** in-memory auth lockout and connection pools. Cap `HTTPGRES_MAX_CONNECTIONS` so `replicas × max` stays within Postgres `max_connections`. Pair with edge rate limits.

## AWS Lambda / serverless clients

The gateway itself is not a Lambda. Serverless **clients** call HTTPgres over HTTPS:

- TypeScript: `@httpgres/client` or `@neondatabase/serverless` with `neonConfig.fetchEndpoint`
- Python: `httpgres` (httpx) from Lambda containers or functions with outbound HTTPS
- Example sketch: [`examples/aws-lambda/`](../examples/aws-lambda/)

Ensure the Lambda VPC/security group can reach the Tunnel hostname or reverse-proxy URL. Prefer short HTTP batches over interactive WebSocket sessions in Lambda.

## Reverse proxy (Caddy / Traefik / nginx)

Terminate HTTPS at the proxy and forward to loopback:

```text
Client --HTTPS--> proxy --HTTP--> 127.0.0.1:8080
```

Bind HTTPgres to `127.0.0.1` when possible (plain HTTP on loopback is allowed without extra flags).

## Operations endpoints

| Path | Purpose |
|------|---------|
| `GET /health` | Process up |
| `GET /ready` | Ready to accept traffic |
| `GET /metrics` | Prometheus metrics |

Structured logs: `HTTPGRES_LOG_FORMAT=json`. Optional OTLP: `HTTPGRES_OTEL_ENDPOINT`.
