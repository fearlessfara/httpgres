# SDK cold vs warm

**Real measurements only.**

- Gateway: `http://127.0.0.1:8080`
- Iterations (warm): `80`

| SDK | Cold | Warm p50 | Notes |
|---|---:|---:|---|
| rust_official_client | 12324 µs first | 477 µs | qps=1988.4957072230393 |
| typescript_fetch | 39.04975 ms first / p50 1.4600420000000014 | 0.5618750000000006 ms | samples=80 |
| python_urllib | 4.180999999999997 ms first / p50 0.7107919999999948 | 0.5407919999999983 ms | samples=80 |
