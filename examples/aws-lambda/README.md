# AWS Lambda + HTTPgres

Lambda (and other serverless runtimes) call HTTPgres over HTTPS. The gateway runs beside Postgres (EC2, ECS, EKS, or on-prem) behind Cloudflare Tunnel or a private ALB — not inside the Lambda.

## Pattern

```text
Lambda --HTTPS--> Tunnel/ALB --HTTP--> HTTPgres --> PostgreSQL
```

## TypeScript (Node 20.x)

```bash
# from monorepo until npm publish is authorised
npm install ../../../drivers/typescript
```

```js
import { httpgres } from '@httpgres/client';

const sql = httpgres(process.env.DATABASE_URL, {
  endpoint: process.env.HTTPGRES_ENDPOINT, // e.g. https://db.example.com
});

export async function handler() {
  const rows = await sql`SELECT now() AS ts`;
  return { statusCode: 200, body: JSON.stringify(rows) };
}
```

Prefer atomic `sql.transaction([...])` batches over interactive sessions. WebSockets are a poor fit for short-lived Lambda invocations.

## Python

```python
import json
import os
import httpgres

ENDPOINT = os.environ["HTTPGRES_ENDPOINT"]
DATABASE_URL = os.environ["DATABASE_URL"]

def handler(event, context):
    with httpgres.connect(DATABASE_URL, endpoint=ENDPOINT) as conn:
        with conn.cursor() as cur:
            cur.execute("SELECT now() AS ts")
            rows = cur.fetchall()
    return {"statusCode": 200, "body": json.dumps(rows, default=str)}
```

Package `httpgres` from `drivers/python` into the deployment artifact (or a Lambda layer) until PyPI publish is authorised.

## Networking

- Grant the function outbound HTTPS to the Tunnel hostname or ALB.
- Do not place the gateway on a public listener without TLS termination.
- Store `DATABASE_URL` in Secrets Manager / SSM; rotate Postgres passwords independently.
