# Cloudflare Tunnel

Expose HTTPgres to serverless clients without opening inbound firewall ports.

## Topology

```text
Client (Lambda / Workers)
        | HTTPS
        v
Cloudflare edge
        | encrypted tunnel
        v
cloudflared (private network)
        | HTTP
        v
HTTPgres (HTTPGRES_TLS_TERMINATED_EXTERNALLY=true)
        |
        v
PostgreSQL
```

## Steps

1. Run Postgres + HTTPgres privately (`docker compose` or systemd).
2. Install `cloudflared` and create a Tunnel with a public hostname mapping to `http://127.0.0.1:8080` (or `http://httpgres:8080` on a Docker network).
3. Set on the gateway:

   ```bash
   HTTPGRES_TLS_TERMINATED_EXTERNALLY=true
   # optional, only if Tunnel is sole ingress and forwards client IP:
   # HTTPGRES_TRUST_FORWARDED_HEADERS=true
   ```

4. Point drivers at `https://<your-hostname>` (Neon SDK: `fetchEndpoint = 'https://<host>/sql'`).

5. Do **not** publish host port `8080` to the Internet.

See also [docs/tls.md](../../docs/tls.md) and [docs/deployment.md](../../docs/deployment.md).
