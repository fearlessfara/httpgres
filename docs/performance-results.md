# HTTPgres performance results

**Real measurements only — never fabricated.**

- Gateway: `http://127.0.0.1:8080`
- Postgres: `127.0.0.1:5432`
- PgBouncer: `127.0.0.1:0`
- Default iterations/worker: `40`
- Concurrency: `[1]`
- Generated (unix): `unix:1797264620`

| Transport | Workload | Conc | p50 µs | p95 µs | p99 µs | p99.9 µs | QPS | Errors | RSS kB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| httpgres_http1_neon | select_1 | 1 | 114 | 207 | 3841 | 3841 | 4453.9 | 0 | 10228 |
| httpgres_http1_neon | param_select | 1 | 104 | 171 | 247 | 247 | 8194.2 | 0 | 10252 |
| httpgres_http1_neon | prep_cache_hit | 1 | 102 | 144 | 175 | 175 | 8900.3 | 0 | 10268 |
| httpgres_http1_neon | prep_cache_miss | 1 | 125 | 183 | 199 | 199 | 7330.2 | 0 | 10300 |
| httpgres_http1_neon | rows_10 | 1 | 109 | 178 | 351 | 351 | 7778.2 | 0 | 10332 |
| httpgres_http1_neon | rows_100 | 1 | 135 | 170 | 188 | 188 | 6853.1 | 0 | 10352 |
| httpgres_http1_neon | rows_1000 | 1 | 367 | 433 | 471 | 471 | 2556.0 | 0 | 10408 |
| httpgres_http1_neon | wide_rows | 1 | 251 | 349 | 370 | 370 | 3482.8 | 0 | 10680 |
| httpgres_http1_neon | json_jsonb | 1 | 99 | 144 | 254 | 254 | 8749.0 | 0 | 10680 |
| httpgres_http1_neon | types_mixed | 1 | 109 | 171 | 317 | 317 | 8004.9 | 0 | 10680 |
| httpgres_http1_neon | arrays | 1 | 95 | 144 | 191 | 191 | 8756.4 | 0 | 10680 |
| httpgres_http1_neon | insert | 1 | 147 | 352 | 527 | 527 | 5290.8 | 0 | 10680 |
| httpgres_http1_neon | update | 1 | 3854 | 4204 | 5819 | 5819 | 248.2 | 0 | 10680 |
| httpgres_http1_neon | insert_returning | 1 | 116 | 397 | 613 | 613 | 5593.4 | 0 | 10680 |
| httpgres_http1_neon | batch_5 | 1 | 226 | 355 | 362 | 362 | 3798.7 | 0 | 10676 |
| httpgres_http1_neon | batch_10 | 1 | 339 | 404 | 492 | 492 | 2750.6 | 0 | 10700 |
| httpgres_http1_neon | batch_50 | 1 | 1571 | 1739 | 1828 | 1828 | 610.5 | 0 | 10764 |
| httpgres_http1_neon | mixed_rw | 1 | 12116 | 13350 | 14051 | 14051 | 79.4 | 0 | 10764 |
| httpgres_http1_neon | multi_cred | 1 | 98 | 208 | 3645 | 3645 | 4766.2 | 0 | 10784 |
| httpgres_http1_neon | response_limit_reject | 1 | 9153 | 11482 | 33097 | 33097 | 89.7 | 0 | 47616 |
| httpgres_http1_neon | pool_saturation | 1 | 91 | 171 | 560 | 560 | 7807.5 | 0 | 47616 |
