# TLS and transport security

HTTPgres accepts SQL over HTTP(S). Production deployments must encrypt client traffic. This document describes the supported TLS modes.

## Modes

| Mode | When | How |
|------|------|-----|
| **In-process TLS** | You want the binary to terminate HTTPS | Set `HTTPGRES_TLS_CERT` + `HTTPGRES_TLS_KEY` (PEM). Uses rustls via `axum-server`. |
| **Externally terminated** | Reverse proxy / Cloudflare Tunnel terminates TLS | Set `HTTPGRES_TLS_TERMINATED_EXTERNALLY=true`. Gateway may listen on plain HTTP on a private interface only. |
| **Trusted local** | Loopback or explicit lab/dev | Listening on loopback (`127.0.0.1` / `::1`) allows plain HTTP automatically. Non-loopback plain HTTP requires `HTTPGRES_TRUSTED_LOCAL=true`. |

Outside trusted local and without in-process certs or the external-termination flag, the process **refuses to start**.

## Recommended production topologies

### Cloudflare Tunnel (or similar)

```text
Client --HTTPS--> Cloudflare edge --encrypted tunnel--> cloudflared
                                                      |
                                                      v
                                              HTTPgres (HTTP on private net)
                                              HTTPGRES_TLS_TERMINATED_EXTERNALLY=true
```

- Do not expose the gateway port publicly.
- Optionally set `HTTPGRES_TRUST_FORWARDED_HEADERS=true` only if the tunnel/proxy is the sole path and injects trustworthy `X-Forwarded-For`.

### Reverse proxy (Caddy / Traefik / nginx)

```text
Client --HTTPS--> Caddy/Traefik/nginx --HTTP--> 127.0.0.1:8080 HTTPgres
```

- Bind HTTPgres to loopback **or** set `HTTPGRES_TLS_TERMINATED_EXTERNALLY=true` on a private network interface.
- Prefer loopback + local proxy when possible (smallest trust surface).

### In-process HTTPS

```bash
export HTTPGRES_TLS_CERT=/etc/httpgres/fullchain.pem
export HTTPGRES_TLS_KEY=/etc/httpgres/privkey.pem
httpgres --listen-addr 0.0.0.0:8443 ...
```

Certificate verification is performed by clients against the presented chain. Rotate certs by restarting or by replacing files and restarting (hot reload can be added later via `RustlsConfig::reload_from_pem_file`).

## Upstream PostgreSQL TLS

Milestone HTTP mode connects to Postgres with `NoTls` by default when the gateway and database share a trusted private network (Compose, VPC). Prefer network isolation, and enable Postgres TLS separately when the upstream path crosses untrusted networks (future hardening).

## Related

- [Threat model](threat-model.md)
- [Protocol](protocol.md)
