# HTTPgres Phase 0 performance baseline

**Real measurements only — never fabricated.** This baseline was captured **before** Phases 1–10 production-code changes on branch work for v0.6.

**Frozen:** later gap-fill runs (extended concurrency / macOS lab) update [`performance-results.md`](performance-results.md) only — they do **not** rewrite this Phase 0 baseline.

Machine-readable twin: [`performance-baseline.json`](performance-baseline.json).  
Host fingerprint: [`performance-host.txt`](performance-host.txt).  
How to reproduce: [`performance.md`](performance.md) / `scripts/perf/run-baseline.sh`.

## Lab

| Item | Value |
|------|-------|
| Captured (UTC) | 2026-12-14T15:55:02Z |
| Host | Linux 6.12.115+ x86_64, 4 vCPU, ~16 GiB RAM (Cursor Cloud agent VM) |
| rustc | 1.100.1 (20ddd0171 2026-11-25) |
| PostgreSQL | 16.16 (Ubuntu), loopback, cleartext |
| Gateway | `target/release/httpgres`, `--trusted-local`, max connections/ws 200, max response 4 MiB, max batch 100 |
| Suite | `quick-baseline` |
| Iterations / worker (default) | 80 (heavy workloads clamped to ≤20) |
| Concurrency | 1, 4, 16, 32, 64 |
| PgBouncer | not available in this lab (`port=0`, skipped) |

Timezone note for humans: captured afternoon of **14 Dec 2026 Europe/London** (UTC same day).

## Headline warm path (`select_1`, concurrency=1)

| Transport | p50 (µs) | p99 (µs) | QPS | Gateway RSS (kB) |
|-----------|---------:|---------:|----:|-----------------:|
| direct_postgres | 50 | 65 | 11221 | 8976 |
| direct_postgres_prepared | 20 | 23 | 17830 | 8976 |
| httpgres_http1_neon | 88 | 298 | 6940 | 10244 |
| httpgres_native_v1 | 86 | 139 | 10712 | 13480 |
| httpgres_official_client | 89 | 154 | 10297 | 13788 |
| httpgres_websocket_bridge | 60 | 492 | 7342 | 14044 |

## Other Phase 0 anchors (HTTP/1.1 Neon, c=1)

| Workload | p50 (µs) | QPS |
|----------|---------:|----:|
| rows_1000 | 549 | 1627 |
| batch_10 | 371 | 2336 |

Full matrix (all workloads × transports × concurrency that ran): see table below and JSON. Result rows: **494**. Skipped combinations (batch on direct PG, expect-error on non-HTTP, WS limits, etc.): **20**.

## Interpreting later phases

Compare post-change runs in [`performance-results.md`](performance-results.md) against this file. Prefer the same suite flags, release builds, and warm iterations. Do not mix debug builds into deltas.

## Full measured table

| Transport | Workload | Conc | p50 µs | p95 µs | p99 µs | p99.9 µs | QPS | Errors | RSS kB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| direct_postgres | select_1 | 1 | 50 | 57 | 65 | 68 | 11220.9 | 0 | 8976 |
| direct_postgres | select_1 | 4 | 72 | 127 | 160 | 622 | 28618.9 | 0 | 8976 |
| direct_postgres | select_1 | 16 | 185 | 697 | 1906 | 3171 | 35057.1 | 0 | 8976 |
| direct_postgres | select_1 | 32 | 420 | 1270 | 2709 | 3760 | 36837.5 | 0 | 8976 |
| direct_postgres | select_1 | 64 | 909 | 2662 | 4628 | 7789 | 35904.6 | 0 | 8976 |
| direct_postgres_prepared | select_1 | 1 | 20 | 22 | 23 | 26 | 17829.6 | 0 | 8976 |
| direct_postgres_prepared | select_1 | 4 | 28 | 63 | 106 | 827 | 39871.4 | 0 | 8976 |
| direct_postgres_prepared | select_1 | 16 | 102 | 153 | 1287 | 2665 | 53342.3 | 0 | 8976 |
| direct_postgres_prepared | select_1 | 32 | 173 | 711 | 1920 | 3209 | 53552.6 | 0 | 8976 |
| direct_postgres_prepared | select_1 | 64 | 332 | 1678 | 3562 | 5396 | 54091.3 | 0 | 8976 |
| httpgres_http1_neon | select_1 | 1 | 88 | 193 | 298 | 2964 | 6939.5 | 0 | 10244 |
| httpgres_http1_neon | select_1 | 4 | 177 | 432 | 2918 | 3682 | 14311.1 | 0 | 10752 |
| httpgres_http1_neon | select_1 | 16 | 459 | 1272 | 1718 | 2569 | 26980.0 | 0 | 11536 |
| httpgres_http1_neon | select_1 | 32 | 798 | 3586 | 5762 | 7908 | 24031.6 | 0 | 12520 |
| httpgres_http1_neon | select_1 | 64 | 825 | 3596 | 5793 | 8591 | 23340.9 | 32 | 13488 |
| httpgres_native_v1 | select_1 | 1 | 86 | 116 | 139 | 140 | 10711.6 | 0 | 13480 |
| httpgres_native_v1 | select_1 | 4 | 157 | 287 | 446 | 530 | 21696.7 | 0 | 13484 |
| httpgres_native_v1 | select_1 | 16 | 488 | 1194 | 1745 | 2485 | 26355.8 | 0 | 13492 |
| httpgres_native_v1 | select_1 | 32 | 766 | 3818 | 5816 | 7954 | 23334.4 | 0 | 13536 |
| httpgres_native_v1 | select_1 | 64 | 806 | 3702 | 6141 | 8171 | 23082.1 | 32 | 13888 |
| httpgres_official_client | select_1 | 1 | 89 | 115 | 154 | 171 | 10296.8 | 0 | 13788 |
| httpgres_official_client | select_1 | 4 | 174 | 319 | 414 | 865 | 19452.0 | 0 | 13660 |
| httpgres_official_client | select_1 | 16 | 517 | 1222 | 1717 | 2710 | 25435.0 | 0 | 13660 |
| httpgres_official_client | select_1 | 32 | 821 | 3772 | 5816 | 8764 | 23110.1 | 0 | 13704 |
| httpgres_official_client | select_1 | 64 | 862 | 4117 | 6536 | 8541 | 20967.3 | 32 | 13980 |
| httpgres_websocket_bridge | select_1 | 1 | 60 | 83 | 492 | 922 | 7342.0 | 0 | 14044 |
| httpgres_websocket_bridge | select_1 | 4 | 120 | 198 | 292 | 1533 | 17736.6 | 0 | 14148 |
| httpgres_websocket_bridge | select_1 | 16 | 394 | 801 | 1484 | 1909 | 23628.0 | 0 | 14428 |
| httpgres_websocket_bridge | select_1 | 32 | 831 | 1722 | 2759 | 4709 | 23984.1 | 0 | 15780 |
| httpgres_websocket_bridge | select_1 | 64 | 1428 | 2722 | 6398 | 11169 | 26725.8 | 0 | 14356 |
| direct_postgres | param_select | 1 | 50 | 65 | 77 | 226 | 10728.0 | 0 | 14356 |
| direct_postgres | param_select | 4 | 76 | 128 | 167 | 459 | 28727.6 | 0 | 14356 |
| direct_postgres | param_select | 16 | 194 | 497 | 1387 | 1785 | 37255.3 | 0 | 14356 |
| direct_postgres | param_select | 32 | 416 | 1509 | 2357 | 4668 | 37858.9 | 0 | 14356 |
| direct_postgres | param_select | 64 | 904 | 2730 | 6832 | 11153 | 36156.6 | 0 | 14356 |
| direct_postgres_prepared | param_select | 1 | 22 | 27 | 56 | 112 | 16361.0 | 0 | 14356 |
| direct_postgres_prepared | param_select | 4 | 33 | 64 | 91 | 1520 | 37046.9 | 0 | 14356 |
| direct_postgres_prepared | param_select | 16 | 67 | 292 | 1573 | 2724 | 50670.6 | 0 | 14356 |
| direct_postgres_prepared | param_select | 32 | 167 | 586 | 2115 | 4019 | 52786.9 | 0 | 14356 |
| direct_postgres_prepared | param_select | 64 | 368 | 1900 | 2834 | 4758 | 52542.8 | 0 | 14356 |
| httpgres_http1_neon | param_select | 1 | 90 | 185 | 335 | 360 | 8852.6 | 0 | 14356 |
| httpgres_http1_neon | param_select | 4 | 197 | 360 | 510 | 643 | 17673.6 | 0 | 14356 |
| httpgres_http1_neon | param_select | 16 | 530 | 1329 | 1913 | 2477 | 24726.2 | 0 | 14356 |
| httpgres_http1_neon | param_select | 32 | 840 | 3691 | 5971 | 7410 | 22897.9 | 0 | 14368 |
| httpgres_http1_neon | param_select | 64 | 809 | 4213 | 6268 | 10823 | 21439.7 | 32 | 14588 |
| httpgres_native_v1 | param_select | 1 | 91 | 153 | 176 | 183 | 9882.6 | 0 | 14588 |
| httpgres_native_v1 | param_select | 4 | 193 | 349 | 447 | 535 | 18464.4 | 0 | 14588 |
| httpgres_native_v1 | param_select | 16 | 534 | 1225 | 1749 | 2370 | 24643.5 | 0 | 14588 |
| httpgres_native_v1 | param_select | 32 | 785 | 4275 | 6721 | 11960 | 21745.5 | 0 | 14588 |
| httpgres_native_v1 | param_select | 64 | 860 | 4119 | 6506 | 9882 | 21136.7 | 32 | 14844 |
| httpgres_official_client | param_select | 1 | 116 | 168 | 188 | 189 | 8107.4 | 0 | 14704 |
| httpgres_official_client | param_select | 4 | 217 | 401 | 537 | 914 | 16020.0 | 0 | 14704 |
| httpgres_official_client | param_select | 16 | 555 | 1314 | 1941 | 3126 | 23261.0 | 0 | 14704 |
| httpgres_official_client | param_select | 32 | 838 | 3929 | 5843 | 7714 | 22376.6 | 0 | 14704 |
| httpgres_official_client | param_select | 64 | 937 | 4277 | 6618 | 10676 | 20135.6 | 32 | 14736 |
| direct_postgres | prep_cache_hit | 1 | 54 | 61 | 63 | 64 | 10326.0 | 0 | 14736 |
| direct_postgres | prep_cache_hit | 4 | 75 | 131 | 637 | 1620 | 22764.9 | 0 | 14736 |
| direct_postgres | prep_cache_hit | 16 | 199 | 487 | 1550 | 2842 | 35420.3 | 0 | 14736 |
| direct_postgres | prep_cache_hit | 32 | 425 | 1037 | 2869 | 4940 | 36432.2 | 0 | 14736 |
| direct_postgres | prep_cache_hit | 64 | 927 | 2948 | 5753 | 9985 | 33632.0 | 0 | 14736 |
| direct_postgres_prepared | prep_cache_hit | 1 | 23 | 26 | 30 | 34 | 14431.0 | 0 | 14736 |
| direct_postgres_prepared | prep_cache_hit | 4 | 33 | 68 | 97 | 1339 | 34650.9 | 0 | 14736 |
| direct_postgres_prepared | prep_cache_hit | 16 | 75 | 491 | 1536 | 2664 | 46447.3 | 0 | 14736 |
| direct_postgres_prepared | prep_cache_hit | 32 | 156 | 1224 | 2258 | 2889 | 49126.6 | 0 | 14736 |
| direct_postgres_prepared | prep_cache_hit | 64 | 350 | 1959 | 3537 | 5854 | 50584.8 | 0 | 14736 |
| httpgres_http1_neon | prep_cache_hit | 1 | 101 | 207 | 308 | 466 | 7957.0 | 0 | 14736 |
| httpgres_http1_neon | prep_cache_hit | 4 | 190 | 324 | 369 | 486 | 18767.6 | 0 | 14736 |
| httpgres_http1_neon | prep_cache_hit | 16 | 523 | 1290 | 1952 | 2617 | 23905.5 | 0 | 14736 |
| httpgres_http1_neon | prep_cache_hit | 32 | 860 | 3925 | 6036 | 8317 | 21818.6 | 0 | 14736 |
| httpgres_http1_neon | prep_cache_hit | 64 | 906 | 4070 | 6578 | 9254 | 21767.0 | 31 | 15096 |
| httpgres_native_v1 | prep_cache_hit | 1 | 94 | 131 | 188 | 205 | 9585.0 | 0 | 15096 |
| httpgres_native_v1 | prep_cache_hit | 4 | 186 | 327 | 581 | 741 | 19002.4 | 0 | 15096 |
| httpgres_native_v1 | prep_cache_hit | 16 | 515 | 1343 | 1858 | 2305 | 24599.3 | 0 | 15096 |
| httpgres_native_v1 | prep_cache_hit | 32 | 852 | 3966 | 5959 | 9063 | 22376.5 | 0 | 15096 |
| httpgres_native_v1 | prep_cache_hit | 64 | 851 | 3786 | 6262 | 8826 | 22026.0 | 32 | 15280 |
| httpgres_official_client | prep_cache_hit | 1 | 89 | 132 | 158 | 175 | 9966.2 | 0 | 15148 |
| httpgres_official_client | prep_cache_hit | 4 | 195 | 318 | 413 | 467 | 18195.5 | 0 | 15148 |
| httpgres_official_client | prep_cache_hit | 16 | 569 | 1208 | 1637 | 2006 | 23702.9 | 0 | 15148 |
| httpgres_official_client | prep_cache_hit | 32 | 875 | 3667 | 6099 | 8297 | 22486.8 | 0 | 15148 |
| httpgres_official_client | prep_cache_hit | 64 | 907 | 4198 | 6555 | 10064 | 20341.4 | 32 | 15152 |
| httpgres_websocket_bridge | prep_cache_hit | 1 | 61 | 73 | 85 | 115 | 8696.8 | 0 | 15212 |
| httpgres_websocket_bridge | prep_cache_hit | 4 | 137 | 208 | 519 | 1662 | 16822.1 | 0 | 15536 |
| httpgres_websocket_bridge | prep_cache_hit | 16 | 432 | 881 | 2121 | 2744 | 22482.6 | 0 | 16312 |
| httpgres_websocket_bridge | prep_cache_hit | 32 | 882 | 1477 | 2909 | 5212 | 22842.0 | 0 | 16312 |
| httpgres_websocket_bridge | prep_cache_hit | 64 | 1495 | 3057 | 6282 | 10729 | 26022.4 | 0 | 15160 |
| direct_postgres | prep_cache_miss | 1 | 54 | 62 | 69 | 173 | 10479.4 | 0 | 15160 |
| direct_postgres | prep_cache_miss | 4 | 67 | 124 | 156 | 1373 | 27484.7 | 0 | 15160 |
| direct_postgres | prep_cache_miss | 16 | 205 | 537 | 1532 | 2681 | 36723.7 | 0 | 15160 |
| direct_postgres | prep_cache_miss | 32 | 394 | 1516 | 2446 | 4382 | 35751.3 | 0 | 15160 |
| direct_postgres | prep_cache_miss | 64 | 930 | 2479 | 3936 | 5609 | 36787.0 | 0 | 15160 |
| direct_postgres_prepared | prep_cache_miss | 1 | 29 | 35 | 39 | 41 | 10644.4 | 0 | 15160 |
| direct_postgres_prepared | prep_cache_miss | 4 | 33 | 57 | 75 | 80 | 29059.1 | 0 | 15160 |
| direct_postgres_prepared | prep_cache_miss | 16 | 81 | 259 | 814 | 1660 | 37627.7 | 0 | 15160 |
| direct_postgres_prepared | prep_cache_miss | 32 | 202 | 499 | 1663 | 3506 | 37598.1 | 0 | 15160 |
| direct_postgres_prepared | prep_cache_miss | 64 | 448 | 1571 | 2740 | 4421 | 37201.7 | 0 | 15160 |
| httpgres_http1_neon | prep_cache_miss | 1 | 120 | 187 | 267 | 437 | 7139.1 | 0 | 15160 |
| httpgres_http1_neon | prep_cache_miss | 4 | 268 | 404 | 539 | 608 | 13575.1 | 0 | 15160 |
| httpgres_http1_neon | prep_cache_miss | 16 | 684 | 1793 | 2602 | 3515 | 18203.0 | 0 | 15160 |
| httpgres_http1_neon | prep_cache_miss | 32 | 1081 | 5069 | 8229 | 11387 | 17033.3 | 0 | 15160 |
| httpgres_http1_neon | prep_cache_miss | 64 | 1119 | 5377 | 8234 | 11002 | 16559.3 | 32 | 15324 |
| httpgres_native_v1 | prep_cache_miss | 1 | 122 | 218 | 446 | 493 | 6592.3 | 0 | 15188 |
| httpgres_native_v1 | prep_cache_miss | 4 | 254 | 426 | 592 | 980 | 13911.2 | 0 | 15188 |
| httpgres_native_v1 | prep_cache_miss | 16 | 689 | 1909 | 2653 | 3774 | 17703.7 | 0 | 15188 |
| httpgres_native_v1 | prep_cache_miss | 32 | 996 | 5164 | 8186 | 12689 | 17493.3 | 0 | 15276 |
| httpgres_native_v1 | prep_cache_miss | 64 | 1201 | 5501 | 8270 | 12213 | 16595.2 | 31 | 15668 |
| httpgres_official_client | prep_cache_miss | 1 | 133 | 184 | 233 | 415 | 6816.5 | 0 | 15668 |
| httpgres_official_client | prep_cache_miss | 4 | 289 | 510 | 681 | 846 | 12230.5 | 0 | 15272 |
| httpgres_official_client | prep_cache_miss | 16 | 709 | 1821 | 2389 | 2987 | 17980.0 | 0 | 15272 |
| httpgres_official_client | prep_cache_miss | 32 | 1087 | 5262 | 7609 | 12018 | 16895.7 | 0 | 15272 |
| httpgres_official_client | prep_cache_miss | 64 | 1093 | 5178 | 8176 | 11983 | 16864.1 | 32 | 15296 |
| direct_postgres | rows_10 | 1 | 57 | 64 | 80 | 284 | 9658.9 | 0 | 15296 |
| direct_postgres | rows_10 | 4 | 88 | 150 | 544 | 1338 | 21145.7 | 0 | 15296 |
| direct_postgres | rows_10 | 16 | 222 | 651 | 1869 | 3068 | 31673.2 | 0 | 15296 |
| direct_postgres | rows_10 | 32 | 474 | 1475 | 2982 | 6383 | 33928.6 | 0 | 15296 |
| direct_postgres | rows_10 | 64 | 1058 | 3007 | 4597 | 6103 | 32560.4 | 0 | 15296 |
| direct_postgres_prepared | rows_10 | 1 | 24 | 26 | 38 | 241 | 14379.1 | 0 | 15296 |
| direct_postgres_prepared | rows_10 | 4 | 33 | 70 | 156 | 879 | 36957.4 | 0 | 15296 |
| direct_postgres_prepared | rows_10 | 16 | 85 | 366 | 1417 | 2373 | 46905.1 | 0 | 15296 |
| direct_postgres_prepared | rows_10 | 32 | 185 | 901 | 2003 | 3804 | 45787.9 | 0 | 15296 |
| direct_postgres_prepared | rows_10 | 64 | 435 | 1757 | 4732 | 8344 | 48950.8 | 0 | 15296 |
| httpgres_http1_neon | rows_10 | 1 | 94 | 190 | 277 | 350 | 8623.3 | 0 | 15296 |
| httpgres_http1_neon | rows_10 | 4 | 199 | 373 | 544 | 665 | 17728.3 | 0 | 15296 |
| httpgres_http1_neon | rows_10 | 16 | 559 | 1463 | 2148 | 3349 | 22312.6 | 0 | 15296 |
| httpgres_http1_neon | rows_10 | 32 | 909 | 4130 | 6614 | 10315 | 20654.3 | 0 | 15296 |
| httpgres_http1_neon | rows_10 | 64 | 992 | 4688 | 6901 | 9634 | 19641.5 | 31 | 15768 |
| httpgres_native_v1 | rows_10 | 1 | 128 | 172 | 190 | 519 | 7104.9 | 0 | 15372 |
| httpgres_native_v1 | rows_10 | 4 | 224 | 349 | 409 | 851 | 16810.2 | 0 | 15372 |
| httpgres_native_v1 | rows_10 | 16 | 633 | 1497 | 2028 | 3301 | 20764.2 | 0 | 15372 |
| httpgres_native_v1 | rows_10 | 32 | 899 | 4201 | 6846 | 10319 | 20924.7 | 0 | 15372 |
| httpgres_native_v1 | rows_10 | 64 | 938 | 4480 | 6905 | 8767 | 19988.4 | 31 | 15628 |
| httpgres_official_client | rows_10 | 1 | 107 | 136 | 197 | 202 | 8661.8 | 0 | 15628 |
| httpgres_official_client | rows_10 | 4 | 215 | 405 | 541 | 2469 | 15804.0 | 0 | 15628 |
| httpgres_official_client | rows_10 | 16 | 621 | 1463 | 2068 | 2723 | 20844.4 | 0 | 15628 |
| httpgres_official_client | rows_10 | 32 | 1000 | 4282 | 6883 | 9474 | 19506.7 | 0 | 15708 |
| httpgres_official_client | rows_10 | 64 | 974 | 4709 | 7195 | 9682 | 18909.5 | 32 | 15812 |
| httpgres_websocket_bridge | rows_10 | 1 | 65 | 84 | 113 | 138 | 6489.1 | 0 | 15820 |
| httpgres_websocket_bridge | rows_10 | 4 | 141 | 255 | 1137 | 1521 | 14975.2 | 0 | 15968 |
| httpgres_websocket_bridge | rows_10 | 16 | 445 | 1009 | 1748 | 2925 | 21116.2 | 0 | 17964 |
| httpgres_websocket_bridge | rows_10 | 32 | 815 | 1632 | 2594 | 5000 | 24752.2 | 0 | 18028 |
| httpgres_websocket_bridge | rows_10 | 64 | 1538 | 2594 | 4703 | 8524 | 25975.3 | 0 | 15664 |
| direct_postgres | rows_100 | 1 | 72 | 88 | 121 | 265 | 8792.7 | 0 | 15664 |
| direct_postgres | rows_100 | 4 | 113 | 189 | 529 | 726 | 20470.8 | 0 | 15664 |
| direct_postgres | rows_100 | 16 | 315 | 769 | 1774 | 3082 | 27793.1 | 0 | 15664 |
| direct_postgres | rows_100 | 32 | 691 | 1320 | 2714 | 5273 | 28772.4 | 0 | 15664 |
| direct_postgres | rows_100 | 64 | 1395 | 2795 | 5503 | 9366 | 28616.4 | 0 | 15664 |
| direct_postgres_prepared | rows_100 | 1 | 41 | 48 | 54 | 180 | 12124.0 | 0 | 15664 |
| direct_postgres_prepared | rows_100 | 4 | 59 | 109 | 140 | 218 | 31044.9 | 0 | 15664 |
| direct_postgres_prepared | rows_100 | 16 | 161 | 594 | 1546 | 2638 | 40200.8 | 0 | 15664 |
| direct_postgres_prepared | rows_100 | 32 | 365 | 1308 | 2568 | 3818 | 40550.2 | 0 | 15664 |
| direct_postgres_prepared | rows_100 | 64 | 840 | 2188 | 4363 | 6658 | 39553.6 | 0 | 15664 |
| httpgres_http1_neon | rows_100 | 1 | 130 | 205 | 365 | 374 | 6668.0 | 0 | 15664 |
| httpgres_http1_neon | rows_100 | 4 | 262 | 409 | 524 | 859 | 13797.0 | 0 | 15664 |
| httpgres_http1_neon | rows_100 | 16 | 696 | 1953 | 2696 | 3757 | 17812.5 | 0 | 15664 |
| httpgres_http1_neon | rows_100 | 32 | 1027 | 5364 | 8010 | 11910 | 16872.7 | 0 | 15664 |
| httpgres_http1_neon | rows_100 | 64 | 1142 | 5514 | 9271 | 12631 | 16282.3 | 31 | 16180 |
| httpgres_native_v1 | rows_100 | 1 | 165 | 196 | 214 | 304 | 5777.0 | 0 | 16180 |
| httpgres_native_v1 | rows_100 | 4 | 310 | 580 | 688 | 894 | 11188.1 | 0 | 16180 |
| httpgres_native_v1 | rows_100 | 16 | 820 | 2278 | 3389 | 4577 | 14567.9 | 0 | 16180 |
| httpgres_native_v1 | rows_100 | 32 | 1366 | 6971 | 10086 | 14624 | 13085.7 | 0 | 16364 |
| httpgres_native_v1 | rows_100 | 64 | 1342 | 7023 | 11157 | 17653 | 12588.1 | 32 | 16780 |
| httpgres_official_client | rows_100 | 1 | 175 | 237 | 314 | 389 | 5264.5 | 0 | 16780 |
| httpgres_official_client | rows_100 | 4 | 368 | 685 | 832 | 1072 | 9651.9 | 0 | 16780 |
| httpgres_official_client | rows_100 | 16 | 966 | 2089 | 2701 | 4168 | 14000.5 | 0 | 16780 |
| httpgres_official_client | rows_100 | 32 | 1354 | 6306 | 9237 | 12916 | 13966.9 | 0 | 16780 |
| httpgres_official_client | rows_100 | 64 | 1375 | 7134 | 11468 | 15824 | 13373.6 | 30 | 16984 |
| httpgres_websocket_bridge | rows_100 | 1 | 86 | 135 | 255 | 365 | 6621.1 | 0 | 17000 |
| httpgres_websocket_bridge | rows_100 | 4 | 169 | 282 | 440 | 1307 | 15467.9 | 0 | 17016 |
| httpgres_websocket_bridge | rows_100 | 16 | 513 | 1220 | 2117 | 2817 | 19213.7 | 0 | 17916 |
| httpgres_websocket_bridge | rows_100 | 32 | 945 | 1905 | 3621 | 6273 | 21095.1 | 0 | 19420 |
| httpgres_websocket_bridge | rows_100 | 64 | 1787 | 3557 | 6112 | 12790 | 22844.6 | 0 | 16992 |
| direct_postgres | rows_1000 | 1 | 242 | 362 | 572 | 572 | 2390.7 | 0 | 16992 |
| direct_postgres | rows_1000 | 4 | 410 | 724 | 1472 | 1676 | 5232.7 | 0 | 16992 |
| direct_postgres | rows_1000 | 16 | 1198 | 2372 | 3644 | 5843 | 7289.2 | 0 | 16992 |
| direct_postgres | rows_1000 | 32 | 2575 | 4292 | 5372 | 7849 | 7315.5 | 0 | 16992 |
| direct_postgres_prepared | rows_1000 | 1 | 208 | 228 | 231 | 231 | 2709.3 | 0 | 16992 |
| direct_postgres_prepared | rows_1000 | 4 | 309 | 533 | 997 | 1707 | 6032.9 | 0 | 16992 |
| direct_postgres_prepared | rows_1000 | 16 | 894 | 2354 | 3528 | 4312 | 8101.6 | 0 | 16992 |
| direct_postgres_prepared | rows_1000 | 32 | 2173 | 4468 | 5968 | 6666 | 7531.8 | 0 | 16992 |
| httpgres_http1_neon | rows_1000 | 1 | 549 | 741 | 814 | 814 | 1626.5 | 0 | 16992 |
| httpgres_http1_neon | rows_1000 | 4 | 850 | 1302 | 1332 | 1679 | 4182.2 | 0 | 17080 |
| httpgres_http1_neon | rows_1000 | 16 | 2135 | 6209 | 9507 | 11730 | 5135.1 | 0 | 17040 |
| httpgres_http1_neon | rows_1000 | 32 | 2945 | 15363 | 24717 | 32767 | 5255.9 | 0 | 17172 |
| httpgres_native_v1 | rows_1000 | 1 | 1390 | 1749 | 1840 | 1840 | 664.7 | 0 | 16956 |
| httpgres_native_v1 | rows_1000 | 4 | 1632 | 2826 | 3039 | 3489 | 2087.0 | 0 | 17028 |
| httpgres_native_v1 | rows_1000 | 16 | 4561 | 14658 | 27142 | 38325 | 2266.1 | 0 | 17488 |
| httpgres_native_v1 | rows_1000 | 32 | 5984 | 40294 | 62740 | 82125 | 2155.6 | 0 | 18544 |
| httpgres_official_client | rows_1000 | 1 | 1030 | 1214 | 1235 | 1235 | 915.1 | 0 | 18544 |
| httpgres_official_client | rows_1000 | 4 | 1389 | 2201 | 2339 | 2383 | 2493.6 | 0 | 18544 |
| httpgres_official_client | rows_1000 | 16 | 3904 | 7297 | 8711 | 10190 | 3470.7 | 0 | 18544 |
| httpgres_official_client | rows_1000 | 32 | 6760 | 15957 | 27231 | 37519 | 3579.9 | 0 | 18544 |
| httpgres_websocket_bridge | rows_1000 | 1 | 42696 | 44059 | 44092 | 44092 | 32.3 | 0 | 18544 |
| httpgres_websocket_bridge | rows_1000 | 4 | 42588 | 46474 | 47589 | 47719 | 127.1 | 0 | 18544 |
| httpgres_websocket_bridge | rows_1000 | 16 | 1527 | 46140 | 47794 | 48548 | 574.0 | 0 | 18992 |
| httpgres_websocket_bridge | rows_1000 | 32 | 2067 | 47176 | 48334 | 48590 | 924.8 | 0 | 22028 |
| direct_postgres | wide_rows | 1 | 161 | 216 | 229 | 229 | 2567.3 | 0 | 18672 |
| direct_postgres | wide_rows | 4 | 274 | 518 | 895 | 1105 | 6642.8 | 0 | 18672 |
| direct_postgres | wide_rows | 16 | 761 | 2263 | 3543 | 5759 | 8706.1 | 0 | 18672 |
| direct_postgres | wide_rows | 32 | 1959 | 6029 | 10441 | 16565 | 7171.3 | 0 | 18672 |
| direct_postgres_prepared | wide_rows | 1 | 124 | 143 | 148 | 148 | 3633.2 | 0 | 18672 |
| direct_postgres_prepared | wide_rows | 4 | 149 | 323 | 547 | 1468 | 7816.8 | 0 | 18672 |
| direct_postgres_prepared | wide_rows | 16 | 332 | 1630 | 2491 | 2649 | 11379.4 | 0 | 18672 |
| direct_postgres_prepared | wide_rows | 32 | 883 | 2363 | 3952 | 4920 | 11544.0 | 0 | 18672 |
| httpgres_http1_neon | wide_rows | 1 | 379 | 538 | 642 | 642 | 2261.9 | 0 | 18672 |
| httpgres_http1_neon | wide_rows | 4 | 666 | 1209 | 1543 | 1567 | 4796.1 | 0 | 18672 |
| httpgres_http1_neon | wide_rows | 16 | 1580 | 5041 | 6581 | 8619 | 7021.0 | 0 | 18672 |
| httpgres_http1_neon | wide_rows | 32 | 2340 | 12636 | 20040 | 23094 | 6416.9 | 0 | 19012 |
| httpgres_native_v1 | wide_rows | 1 | 754 | 877 | 919 | 919 | 1256.5 | 0 | 18880 |
| httpgres_native_v1 | wide_rows | 4 | 993 | 1370 | 1835 | 2044 | 3530.0 | 0 | 18884 |
| httpgres_native_v1 | wide_rows | 16 | 2714 | 9574 | 13165 | 24874 | 3774.9 | 0 | 18928 |
| httpgres_native_v1 | wide_rows | 32 | 3298 | 22703 | 35987 | 49746 | 3580.0 | 0 | 18988 |
| httpgres_official_client | wide_rows | 1 | 655 | 1000 | 1029 | 1029 | 1294.7 | 0 | 18740 |
| httpgres_official_client | wide_rows | 4 | 1099 | 1913 | 2201 | 3452 | 3045.5 | 0 | 18740 |
| httpgres_official_client | wide_rows | 16 | 3079 | 5316 | 6891 | 7611 | 4395.3 | 0 | 18740 |
| httpgres_official_client | wide_rows | 32 | 5361 | 11641 | 16330 | 20743 | 4654.3 | 0 | 18792 |
| httpgres_websocket_bridge | wide_rows | 1 | 42946 | 44137 | 44181 | 44181 | 32.3 | 0 | 19060 |
| httpgres_websocket_bridge | wide_rows | 4 | 42258 | 44162 | 44355 | 44356 | 120.6 | 0 | 19144 |
| httpgres_websocket_bridge | wide_rows | 16 | 1070 | 47389 | 48096 | 48897 | 619.8 | 0 | 20404 |
| httpgres_websocket_bridge | wide_rows | 32 | 1548 | 47913 | 48270 | 49947 | 890.4 | 0 | 20448 |
| direct_postgres | json_jsonb | 1 | 56 | 69 | 73 | 123 | 8879.3 | 0 | 18800 |
| direct_postgres | json_jsonb | 4 | 77 | 138 | 404 | 1443 | 23594.4 | 0 | 18800 |
| direct_postgres | json_jsonb | 16 | 201 | 603 | 1967 | 5014 | 33884.4 | 0 | 18800 |
| direct_postgres | json_jsonb | 32 | 421 | 1537 | 3004 | 5626 | 34850.3 | 0 | 18800 |
| direct_postgres | json_jsonb | 64 | 959 | 2517 | 5103 | 9463 | 34968.1 | 0 | 18800 |
| direct_postgres_prepared | json_jsonb | 1 | 24 | 28 | 37 | 118 | 14692.3 | 0 | 18800 |
| direct_postgres_prepared | json_jsonb | 4 | 33 | 60 | 75 | 142 | 41744.0 | 0 | 18800 |
| direct_postgres_prepared | json_jsonb | 16 | 94 | 378 | 1508 | 3028 | 44440.8 | 0 | 18800 |
| direct_postgres_prepared | json_jsonb | 32 | 125 | 955 | 1611 | 2983 | 53253.5 | 0 | 18800 |
| direct_postgres_prepared | json_jsonb | 64 | 331 | 1677 | 2541 | 4279 | 52360.9 | 0 | 18800 |
| httpgres_http1_neon | json_jsonb | 1 | 132 | 260 | 284 | 352 | 6537.8 | 0 | 18800 |
| httpgres_http1_neon | json_jsonb | 4 | 223 | 402 | 517 | 539 | 15658.6 | 0 | 18800 |
| httpgres_http1_neon | json_jsonb | 16 | 644 | 1594 | 2187 | 3517 | 19908.0 | 0 | 18800 |
| httpgres_http1_neon | json_jsonb | 32 | 956 | 4451 | 6947 | 8987 | 19612.6 | 0 | 18920 |
| httpgres_http1_neon | json_jsonb | 64 | 942 | 4054 | 6192 | 9852 | 20618.2 | 32 | 18672 |
| httpgres_native_v1 | json_jsonb | 1 | 98 | 133 | 162 | 164 | 9323.0 | 0 | 18672 |
| httpgres_native_v1 | json_jsonb | 4 | 201 | 317 | 396 | 687 | 18527.8 | 0 | 18672 |
| httpgres_native_v1 | json_jsonb | 16 | 550 | 1352 | 2108 | 3288 | 23075.8 | 0 | 18672 |
| httpgres_native_v1 | json_jsonb | 32 | 864 | 4004 | 6295 | 8338 | 21300.4 | 0 | 18672 |
| httpgres_native_v1 | json_jsonb | 64 | 959 | 4594 | 6723 | 10319 | 19436.3 | 32 | 18980 |
| httpgres_official_client | json_jsonb | 1 | 97 | 173 | 191 | 199 | 9027.8 | 0 | 18692 |
| httpgres_official_client | json_jsonb | 4 | 225 | 388 | 530 | 698 | 15842.8 | 0 | 18692 |
| httpgres_official_client | json_jsonb | 16 | 604 | 1434 | 1862 | 2492 | 21760.5 | 0 | 18692 |
| httpgres_official_client | json_jsonb | 32 | 946 | 4084 | 6630 | 9706 | 20528.7 | 0 | 18752 |
| httpgres_official_client | json_jsonb | 64 | 989 | 4133 | 6286 | 9683 | 20547.1 | 31 | 18956 |
| httpgres_websocket_bridge | json_jsonb | 1 | 62 | 76 | 104 | 113 | 6648.4 | 0 | 18956 |
| httpgres_websocket_bridge | json_jsonb | 4 | 131 | 204 | 451 | 1422 | 16973.2 | 0 | 18956 |
| httpgres_websocket_bridge | json_jsonb | 16 | 413 | 876 | 1935 | 2682 | 23248.3 | 0 | 20000 |
| httpgres_websocket_bridge | json_jsonb | 32 | 755 | 1790 | 3586 | 4545 | 25483.5 | 0 | 19868 |
| httpgres_websocket_bridge | json_jsonb | 64 | 1429 | 2712 | 5647 | 9251 | 27282.0 | 0 | 18844 |
| direct_postgres | types_mixed | 1 | 55 | 70 | 134 | 145 | 10549.4 | 0 | 18844 |
| direct_postgres | types_mixed | 4 | 90 | 140 | 354 | 829 | 24849.2 | 0 | 18844 |
| direct_postgres | types_mixed | 16 | 218 | 808 | 1646 | 2765 | 33364.1 | 0 | 18844 |
| direct_postgres | types_mixed | 32 | 410 | 1514 | 2623 | 7846 | 33727.1 | 0 | 18844 |
| direct_postgres | types_mixed | 64 | 1083 | 3228 | 5986 | 10398 | 32409.3 | 0 | 18844 |
| direct_postgres_prepared | types_mixed | 1 | 20 | 22 | 27 | 30 | 16949.5 | 0 | 18844 |
| direct_postgres_prepared | types_mixed | 4 | 24 | 52 | 541 | 1435 | 34631.0 | 0 | 18844 |
| direct_postgres_prepared | types_mixed | 16 | 56 | 488 | 1392 | 1850 | 51654.8 | 0 | 18844 |
| direct_postgres_prepared | types_mixed | 32 | 146 | 1026 | 1640 | 3167 | 53165.9 | 0 | 18844 |
| direct_postgres_prepared | types_mixed | 64 | 383 | 1919 | 3607 | 7095 | 51188.9 | 0 | 18844 |
| httpgres_http1_neon | types_mixed | 1 | 98 | 198 | 257 | 430 | 8440.1 | 0 | 18844 |
| httpgres_http1_neon | types_mixed | 4 | 220 | 358 | 454 | 595 | 16561.7 | 0 | 18844 |
| httpgres_http1_neon | types_mixed | 16 | 560 | 1412 | 2072 | 2905 | 22229.5 | 0 | 18844 |
| httpgres_http1_neon | types_mixed | 32 | 868 | 4442 | 7281 | 9314 | 20590.8 | 0 | 18844 |
| httpgres_http1_neon | types_mixed | 64 | 944 | 4752 | 7027 | 10113 | 19384.9 | 32 | 18852 |
| httpgres_native_v1 | types_mixed | 1 | 97 | 131 | 185 | 202 | 9137.1 | 0 | 18852 |
| httpgres_native_v1 | types_mixed | 4 | 218 | 373 | 486 | 636 | 16037.8 | 0 | 18852 |
| httpgres_native_v1 | types_mixed | 16 | 581 | 1612 | 2307 | 3578 | 20859.0 | 0 | 18852 |
| httpgres_native_v1 | types_mixed | 32 | 870 | 4606 | 7592 | 10961 | 19570.9 | 0 | 18852 |
| httpgres_native_v1 | types_mixed | 64 | 922 | 5009 | 7765 | 10871 | 18830.4 | 31 | 18852 |
| httpgres_official_client | types_mixed | 1 | 94 | 120 | 159 | 176 | 9448.7 | 0 | 18852 |
| httpgres_official_client | types_mixed | 4 | 211 | 394 | 566 | 634 | 16206.8 | 0 | 18852 |
| httpgres_official_client | types_mixed | 16 | 572 | 1437 | 2219 | 3119 | 21932.9 | 0 | 18852 |
| httpgres_official_client | types_mixed | 32 | 928 | 4479 | 7184 | 9590 | 19187.3 | 0 | 18852 |
| httpgres_official_client | types_mixed | 64 | 1014 | 4714 | 7800 | 10625 | 18791.7 | 31 | 18852 |
| httpgres_websocket_bridge | types_mixed | 1 | 68 | 83 | 89 | 220 | 8312.8 | 0 | 18852 |
| httpgres_websocket_bridge | types_mixed | 4 | 120 | 192 | 474 | 1738 | 18625.1 | 0 | 18852 |
| httpgres_websocket_bridge | types_mixed | 16 | 376 | 853 | 1921 | 3481 | 23979.0 | 0 | 19236 |
| httpgres_websocket_bridge | types_mixed | 32 | 816 | 1631 | 2904 | 5167 | 25076.0 | 0 | 19300 |
| httpgres_websocket_bridge | types_mixed | 64 | 1472 | 2781 | 4591 | 7430 | 26269.0 | 0 | 18852 |
| direct_postgres | arrays | 1 | 53 | 69 | 108 | 251 | 10804.6 | 0 | 18852 |
| direct_postgres | arrays | 4 | 83 | 130 | 152 | 196 | 28881.4 | 0 | 18852 |
| direct_postgres | arrays | 16 | 213 | 675 | 1604 | 1987 | 31204.8 | 0 | 18852 |
| direct_postgres | arrays | 32 | 469 | 1554 | 2610 | 5594 | 33876.4 | 0 | 18852 |
| direct_postgres | arrays | 64 | 928 | 2710 | 6166 | 13068 | 35662.1 | 0 | 18852 |
| direct_postgres_prepared | arrays | 1 | 22 | 24 | 27 | 33 | 15952.1 | 0 | 18852 |
| direct_postgres_prepared | arrays | 4 | 29 | 57 | 80 | 891 | 39607.3 | 0 | 18852 |
| direct_postgres_prepared | arrays | 16 | 69 | 271 | 1428 | 1870 | 53222.9 | 0 | 18852 |
| direct_postgres_prepared | arrays | 32 | 160 | 815 | 1959 | 3581 | 55192.3 | 0 | 18852 |
| direct_postgres_prepared | arrays | 64 | 368 | 1734 | 3954 | 5728 | 57631.3 | 0 | 18852 |
| httpgres_http1_neon | arrays | 1 | 96 | 158 | 216 | 328 | 8814.0 | 0 | 18852 |
| httpgres_http1_neon | arrays | 4 | 184 | 332 | 383 | 407 | 18919.4 | 0 | 18852 |
| httpgres_http1_neon | arrays | 16 | 516 | 1288 | 1872 | 2580 | 24407.2 | 0 | 18852 |
| httpgres_http1_neon | arrays | 32 | 835 | 3652 | 5554 | 7590 | 23182.7 | 0 | 18852 |
| httpgres_http1_neon | arrays | 64 | 847 | 3997 | 6081 | 8330 | 22234.8 | 32 | 19128 |
| httpgres_native_v1 | arrays | 1 | 96 | 159 | 442 | 465 | 8924.8 | 0 | 18868 |
| httpgres_native_v1 | arrays | 4 | 191 | 349 | 442 | 625 | 18655.5 | 0 | 18868 |
| httpgres_native_v1 | arrays | 16 | 567 | 1330 | 1988 | 2492 | 23404.3 | 0 | 18868 |
| httpgres_native_v1 | arrays | 32 | 891 | 4148 | 6706 | 9634 | 20873.9 | 0 | 18868 |
| httpgres_native_v1 | arrays | 64 | 900 | 4464 | 6612 | 8782 | 20137.0 | 32 | 18868 |
| httpgres_official_client | arrays | 1 | 92 | 147 | 177 | 246 | 9636.1 | 0 | 18868 |
| httpgres_official_client | arrays | 4 | 191 | 341 | 486 | 782 | 18419.3 | 0 | 18868 |
| httpgres_official_client | arrays | 16 | 557 | 1431 | 1950 | 3828 | 22800.4 | 0 | 18868 |
| httpgres_official_client | arrays | 32 | 948 | 3944 | 5881 | 9102 | 21033.0 | 0 | 18868 |
| httpgres_official_client | arrays | 64 | 943 | 4352 | 6730 | 8644 | 20572.9 | 31 | 18884 |
| httpgres_websocket_bridge | arrays | 1 | 64 | 75 | 77 | 112 | 9158.4 | 0 | 18884 |
| httpgres_websocket_bridge | arrays | 4 | 129 | 191 | 221 | 814 | 17792.4 | 0 | 18932 |
| httpgres_websocket_bridge | arrays | 16 | 363 | 868 | 1875 | 4282 | 23634.9 | 0 | 19884 |
| httpgres_websocket_bridge | arrays | 32 | 866 | 1533 | 3147 | 6375 | 24201.8 | 0 | 22500 |
| httpgres_websocket_bridge | arrays | 64 | 1549 | 2892 | 5395 | 8221 | 25329.7 | 0 | 18852 |
| direct_postgres | insert | 1 | 82 | 96 | 239 | 441 | 7814.7 | 0 | 18852 |
| direct_postgres | insert | 4 | 146 | 355 | 1207 | 1505 | 15462.2 | 0 | 18852 |
| direct_postgres | insert | 16 | 383 | 901 | 1905 | 3418 | 23111.6 | 0 | 18852 |
| direct_postgres | insert | 32 | 736 | 1739 | 2786 | 3804 | 25866.9 | 0 | 18852 |
| direct_postgres | insert | 64 | 1448 | 3648 | 6470 | 12583 | 25783.2 | 0 | 18852 |
| direct_postgres_prepared | insert | 1 | 44 | 61 | 98 | 125 | 11385.0 | 0 | 18852 |
| direct_postgres_prepared | insert | 4 | 85 | 593 | 685 | 1112 | 18653.1 | 0 | 18852 |
| direct_postgres_prepared | insert | 16 | 207 | 749 | 1664 | 2230 | 34255.2 | 0 | 18852 |
| direct_postgres_prepared | insert | 32 | 444 | 1663 | 16246 | 16739 | 27736.0 | 0 | 18852 |
| direct_postgres_prepared | insert | 64 | 905 | 2925 | 5302 | 10947 | 33094.0 | 0 | 18852 |
| httpgres_http1_neon | insert | 1 | 119 | 324 | 469 | 749 | 5986.5 | 0 | 18852 |
| httpgres_http1_neon | insert | 4 | 303 | 722 | 922 | 954 | 10847.1 | 0 | 18852 |
| httpgres_http1_neon | insert | 16 | 752 | 2171 | 3143 | 4302 | 16264.8 | 0 | 18852 |
| httpgres_http1_neon | insert | 32 | 1208 | 6634 | 10998 | 15709 | 14006.9 | 0 | 18852 |
| httpgres_http1_neon | insert | 64 | 1107 | 6309 | 9822 | 16703 | 14926.6 | 31 | 19068 |
| httpgres_native_v1 | insert | 1 | 187 | 431 | 555 | 682 | 4484.7 | 0 | 18864 |
| httpgres_native_v1 | insert | 4 | 295 | 478 | 625 | 716 | 12261.2 | 0 | 18864 |
| httpgres_native_v1 | insert | 16 | 847 | 2396 | 3616 | 4288 | 14490.9 | 0 | 18864 |
| httpgres_native_v1 | insert | 32 | 1256 | 6931 | 10188 | 12212 | 13847.3 | 0 | 18864 |
| httpgres_native_v1 | insert | 64 | 1124 | 6193 | 9520 | 14266 | 15897.1 | 30 | 18932 |
| httpgres_official_client | insert | 1 | 131 | 192 | 223 | 274 | 6768.4 | 0 | 18932 |
| httpgres_official_client | insert | 4 | 333 | 603 | 752 | 889 | 11010.0 | 0 | 18932 |
| httpgres_official_client | insert | 16 | 786 | 2222 | 3256 | 4932 | 15306.8 | 0 | 18932 |
| httpgres_official_client | insert | 32 | 1179 | 5819 | 9134 | 14723 | 14883.0 | 0 | 18932 |
| httpgres_official_client | insert | 64 | 1230 | 6150 | 9543 | 15008 | 14478.7 | 32 | 18972 |
| direct_postgres | update | 1 | 2142 | 2427 | 2474 | 2778 | 447.6 | 0 | 18972 |
| direct_postgres | update | 4 | 1931 | 3440 | 4217 | 5466 | 1779.2 | 0 | 18972 |
| direct_postgres | update | 16 | 7865 | 18229 | 25199 | 47219 | 1590.2 | 0 | 18972 |
| direct_postgres | update | 32 | 37821 | 157149 | 250857 | 383116 | 544.6 | 0 | 18972 |
| direct_postgres | update | 64 | 45596 | 232622 | 398213 | 590806 | 784.0 | 0 | 18972 |
| direct_postgres_prepared | update | 1 | 1961 | 2331 | 2810 | 3071 | 489.0 | 0 | 18972 |
| direct_postgres_prepared | update | 4 | 1782 | 2613 | 3093 | 3783 | 1871.9 | 0 | 18972 |
| direct_postgres_prepared | update | 16 | 12013 | 54057 | 86613 | 114341 | 819.3 | 0 | 18972 |
| direct_postgres_prepared | update | 32 | 16932 | 112457 | 200619 | 324794 | 935.3 | 0 | 18972 |
| direct_postgres_prepared | update | 64 | 53089 | 264685 | 418798 | 602432 | 716.7 | 0 | 18972 |
| httpgres_http1_neon | update | 1 | 2199 | 3094 | 3194 | 3251 | 436.0 | 0 | 18972 |
| httpgres_http1_neon | update | 4 | 2491 | 5474 | 7286 | 8734 | 1306.1 | 0 | 18972 |
| httpgres_http1_neon | update | 16 | 6163 | 22339 | 35309 | 50827 | 1792.3 | 0 | 18972 |
| httpgres_http1_neon | update | 32 | 6890 | 58580 | 96087 | 145905 | 1806.5 | 0 | 18972 |
| httpgres_http1_neon | update | 64 | 7161 | 63012 | 112154 | 155936 | 1740.6 | 31 | 19512 |
| httpgres_native_v1 | update | 1 | 2063 | 2594 | 2659 | 2697 | 471.6 | 0 | 19332 |
| httpgres_native_v1 | update | 4 | 2396 | 4278 | 5210 | 5827 | 1467.2 | 0 | 19332 |
| httpgres_native_v1 | update | 16 | 5867 | 21397 | 34769 | 48188 | 1833.8 | 0 | 19332 |
| httpgres_native_v1 | update | 32 | 7982 | 71654 | 168748 | 371773 | 1443.1 | 0 | 19336 |
| httpgres_native_v1 | update | 64 | 6993 | 62390 | 103259 | 145923 | 1807.3 | 30 | 19396 |
| httpgres_official_client | update | 1 | 2175 | 2738 | 2910 | 3024 | 444.2 | 0 | 19396 |
| httpgres_official_client | update | 4 | 2085 | 3746 | 5278 | 7144 | 1597.6 | 0 | 19400 |
| httpgres_official_client | update | 16 | 6189 | 25773 | 76674 | 165459 | 1503.7 | 0 | 19400 |
| httpgres_official_client | update | 32 | 7900 | 70048 | 111570 | 248720 | 1564.6 | 0 | 19400 |
| httpgres_official_client | update | 64 | 7527 | 62158 | 99503 | 137714 | 1709.1 | 30 | 19436 |
| direct_postgres | insert_returning | 1 | 121 | 454 | 605 | 652 | 4136.3 | 0 | 19436 |
| direct_postgres | insert_returning | 4 | 176 | 650 | 905 | 2219 | 12820.2 | 0 | 19436 |
| direct_postgres | insert_returning | 16 | 520 | 1063 | 2763 | 3730 | 18435.1 | 0 | 19436 |
| direct_postgres | insert_returning | 32 | 870 | 1928 | 3703 | 5201 | 22411.2 | 0 | 19436 |
| direct_postgres | insert_returning | 64 | 1795 | 4042 | 6186 | 10350 | 22856.7 | 0 | 19436 |
| direct_postgres_prepared | insert_returning | 1 | 52 | 83 | 160 | 346 | 9532.8 | 0 | 19436 |
| direct_postgres_prepared | insert_returning | 4 | 86 | 138 | 183 | 639 | 25259.1 | 0 | 19436 |
| direct_postgres_prepared | insert_returning | 16 | 226 | 621 | 1745 | 1865 | 29861.9 | 0 | 19436 |
| direct_postgres_prepared | insert_returning | 32 | 432 | 1644 | 3219 | 5120 | 31235.6 | 0 | 19436 |
| direct_postgres_prepared | insert_returning | 64 | 981 | 3098 | 5405 | 8910 | 31448.9 | 0 | 19436 |
| httpgres_http1_neon | insert_returning | 1 | 152 | 378 | 431 | 456 | 4871.2 | 0 | 19436 |
| httpgres_http1_neon | insert_returning | 4 | 325 | 560 | 777 | 901 | 10930.7 | 0 | 19436 |
| httpgres_http1_neon | insert_returning | 16 | 894 | 2579 | 3816 | 7051 | 13312.8 | 0 | 19436 |
| httpgres_http1_neon | insert_returning | 32 | 1295 | 7257 | 11816 | 16650 | 12768.7 | 0 | 19436 |
| httpgres_http1_neon | insert_returning | 64 | 1303 | 7287 | 20059 | 24584 | 12635.7 | 31 | 19736 |
| httpgres_native_v1 | insert_returning | 1 | 156 | 407 | 491 | 730 | 4980.7 | 0 | 19508 |
| httpgres_native_v1 | insert_returning | 4 | 316 | 504 | 646 | 689 | 11603.8 | 0 | 19508 |
| httpgres_native_v1 | insert_returning | 16 | 705 | 2107 | 3077 | 5305 | 16735.6 | 0 | 19508 |
| httpgres_native_v1 | insert_returning | 32 | 917 | 5567 | 9347 | 12864 | 16858.3 | 0 | 19516 |
| httpgres_native_v1 | insert_returning | 64 | 981 | 5906 | 10362 | 13086 | 15743.5 | 32 | 19680 |
| httpgres_official_client | insert_returning | 1 | 117 | 144 | 316 | 340 | 7638.5 | 0 | 19680 |
| httpgres_official_client | insert_returning | 4 | 319 | 524 | 818 | 1079 | 11349.7 | 0 | 19680 |
| httpgres_official_client | insert_returning | 16 | 760 | 2183 | 2984 | 4263 | 16408.1 | 0 | 19680 |
| httpgres_official_client | insert_returning | 32 | 1172 | 5834 | 9662 | 15137 | 15135.5 | 0 | 19704 |
| httpgres_official_client | insert_returning | 64 | 972 | 6036 | 10041 | 13307 | 15911.7 | 31 | 19952 |
| httpgres_http1_neon | batch_5 | 1 | 298 | 679 | 1036 | 1582 | 2747.9 | 0 | 19952 |
| httpgres_http1_neon | batch_5 | 4 | 504 | 713 | 857 | 1011 | 7446.8 | 0 | 19952 |
| httpgres_http1_neon | batch_5 | 16 | 1088 | 3520 | 5321 | 7411 | 10264.7 | 0 | 19952 |
| httpgres_http1_neon | batch_5 | 32 | 1508 | 9094 | 14471 | 24346 | 10097.9 | 0 | 19952 |
| httpgres_http1_neon | batch_5 | 64 | 1765 | 10575 | 18088 | 24992 | 9360.0 | 30 | 20156 |
| httpgres_native_v1 | batch_5 | 1 | 262 | 336 | 399 | 962 | 3496.2 | 0 | 20156 |
| httpgres_native_v1 | batch_5 | 4 | 518 | 703 | 770 | 1041 | 7384.1 | 0 | 20156 |
| httpgres_native_v1 | batch_5 | 16 | 1199 | 3807 | 5665 | 7734 | 9512.3 | 0 | 20156 |
| httpgres_native_v1 | batch_5 | 32 | 1639 | 10279 | 15196 | 24885 | 9409.2 | 0 | 20156 |
| httpgres_native_v1 | batch_5 | 64 | 1724 | 11753 | 18664 | 28165 | 9158.2 | 28 | 20368 |
| httpgres_official_client | batch_5 | 1 | 234 | 295 | 305 | 312 | 4080.5 | 0 | 20136 |
| httpgres_official_client | batch_5 | 4 | 455 | 615 | 705 | 741 | 8221.0 | 0 | 20136 |
| httpgres_official_client | batch_5 | 16 | 1064 | 3652 | 5092 | 7420 | 10455.2 | 0 | 20136 |
| httpgres_official_client | batch_5 | 32 | 1559 | 9371 | 14393 | 22526 | 10136.2 | 0 | 20256 |
| httpgres_official_client | batch_5 | 64 | 1720 | 9676 | 15207 | 21215 | 9757.8 | 31 | 20260 |
| httpgres_http1_neon | batch_10 | 1 | 371 | 683 | 819 | 1070 | 2335.6 | 0 | 20260 |
| httpgres_http1_neon | batch_10 | 4 | 701 | 914 | 1069 | 1331 | 5457.0 | 0 | 20260 |
| httpgres_http1_neon | batch_10 | 16 | 1508 | 5321 | 8013 | 11924 | 6957.4 | 0 | 20260 |
| httpgres_http1_neon | batch_10 | 32 | 2108 | 14200 | 22602 | 35556 | 6827.1 | 0 | 20260 |
| httpgres_http1_neon | batch_10 | 64 | 2301 | 15976 | 23018 | 40156 | 6868.1 | 28 | 20584 |
| httpgres_native_v1 | batch_10 | 1 | 401 | 556 | 694 | 748 | 2282.3 | 0 | 20292 |
| httpgres_native_v1 | batch_10 | 4 | 762 | 1018 | 1168 | 1388 | 4972.9 | 0 | 20292 |
| httpgres_native_v1 | batch_10 | 16 | 1603 | 4982 | 8484 | 13432 | 6634.6 | 0 | 20292 |
| httpgres_native_v1 | batch_10 | 32 | 2167 | 14406 | 24757 | 38315 | 6495.8 | 0 | 20312 |
| httpgres_native_v1 | batch_10 | 64 | 2642 | 19082 | 31993 | 40407 | 5865.0 | 28 | 20316 |
| httpgres_official_client | batch_10 | 1 | 480 | 590 | 616 | 618 | 2019.1 | 0 | 20316 |
| httpgres_official_client | batch_10 | 4 | 776 | 991 | 1133 | 1400 | 4896.1 | 0 | 20316 |
| httpgres_official_client | batch_10 | 16 | 1667 | 5477 | 8735 | 11319 | 6450.0 | 0 | 20316 |
| httpgres_official_client | batch_10 | 32 | 2198 | 14405 | 23135 | 31596 | 6553.3 | 0 | 20316 |
| httpgres_official_client | batch_10 | 64 | 2444 | 15848 | 24902 | 40912 | 6779.4 | 28 | 20316 |
| httpgres_http1_neon | batch_50 | 1 | 1616 | 2755 | 2919 | 2919 | 522.1 | 0 | 20316 |
| httpgres_http1_neon | batch_50 | 4 | 2465 | 2822 | 4651 | 4821 | 1432.1 | 0 | 20316 |
| httpgres_http1_neon | batch_50 | 16 | 4476 | 19156 | 32078 | 54091 | 1899.4 | 0 | 20052 |
| httpgres_http1_neon | batch_50 | 32 | 4945 | 51969 | 81505 | 116097 | 1952.8 | 0 | 20056 |
| httpgres_native_v1 | batch_50 | 1 | 1645 | 1871 | 2359 | 2359 | 558.0 | 0 | 20056 |
| httpgres_native_v1 | batch_50 | 4 | 2640 | 3177 | 3269 | 3369 | 1384.0 | 0 | 20056 |
| httpgres_native_v1 | batch_50 | 16 | 5011 | 21066 | 45199 | 51906 | 1752.9 | 0 | 20056 |
| httpgres_native_v1 | batch_50 | 32 | 5659 | 56864 | 91399 | 110610 | 1717.2 | 0 | 20140 |
| httpgres_official_client | batch_50 | 1 | 1636 | 2120 | 2220 | 2220 | 564.6 | 0 | 20140 |
| httpgres_official_client | batch_50 | 4 | 2372 | 2719 | 2822 | 2903 | 1566.0 | 0 | 20140 |
| httpgres_official_client | batch_50 | 16 | 4295 | 18871 | 30697 | 70991 | 1976.7 | 0 | 20140 |
| httpgres_official_client | batch_50 | 32 | 5081 | 50030 | 84930 | 138849 | 1899.4 | 0 | 20140 |
| httpgres_http1_neon | mixed_rw | 1 | 13354 | 16152 | 17403 | 17472 | 73.0 | 0 | 20140 |
| httpgres_http1_neon | mixed_rw | 4 | 13328 | 16857 | 20287 | 28024 | 285.1 | 0 | 20112 |
| httpgres_http1_neon | mixed_rw | 16 | 30889 | 137846 | 258831 | 405574 | 300.6 | 0 | 20456 |
| httpgres_http1_neon | mixed_rw | 32 | 31972 | 386607 | 694860 | 948669 | 309.3 | 0 | 20448 |
| httpgres_http1_neon | mixed_rw | 64 | 30314 | 370362 | 647014 | 955554 | 338.4 | 29 | 20324 |
| httpgres_native_v1 | mixed_rw | 1 | 12710 | 14232 | 14746 | 14886 | 76.7 | 0 | 20324 |
| httpgres_native_v1 | mixed_rw | 4 | 12074 | 15404 | 16635 | 18733 | 308.5 | 0 | 20324 |
| httpgres_native_v1 | mixed_rw | 16 | 28102 | 125153 | 221403 | 381474 | 334.7 | 0 | 20324 |
| httpgres_native_v1 | mixed_rw | 32 | 29404 | 348909 | 647187 | 926224 | 320.3 | 0 | 20324 |
| httpgres_native_v1 | mixed_rw | 64 | 30770 | 406588 | 754149 | 1270460 | 325.3 | 28 | 20388 |
| httpgres_official_client | mixed_rw | 1 | 12316 | 13231 | 14214 | 15062 | 79.5 | 0 | 20388 |
| httpgres_official_client | mixed_rw | 4 | 11890 | 14773 | 16601 | 19116 | 317.7 | 0 | 20388 |
| httpgres_official_client | mixed_rw | 16 | 29133 | 140957 | 223926 | 361831 | 326.6 | 0 | 20388 |
| httpgres_official_client | mixed_rw | 32 | 29755 | 375082 | 642681 | 1006552 | 329.1 | 0 | 20412 |
| httpgres_official_client | mixed_rw | 64 | 30961 | 432048 | 715082 | 1101633 | 325.2 | 28 | 21460 |
| direct_postgres | multi_cred | 1 | 52 | 65 | 66 | 72 | 10138.6 | 0 | 21460 |
| direct_postgres | multi_cred | 4 | 72 | 116 | 145 | 558 | 29258.1 | 0 | 21460 |
| direct_postgres | multi_cred | 16 | 221 | 659 | 1701 | 2142 | 32675.1 | 0 | 21032 |
| direct_postgres | multi_cred | 32 | 425 | 1619 | 2963 | 5439 | 34923.9 | 0 | 21032 |
| direct_postgres | multi_cred | 64 | 936 | 2296 | 4041 | 10704 | 35408.4 | 0 | 21032 |
| direct_postgres_prepared | multi_cred | 1 | 21 | 23 | 27 | 29 | 15790.5 | 0 | 21032 |
| direct_postgres_prepared | multi_cred | 4 | 28 | 56 | 105 | 1312 | 37253.7 | 0 | 21032 |
| direct_postgres_prepared | multi_cred | 16 | 72 | 219 | 1476 | 2278 | 50223.0 | 0 | 21032 |
| direct_postgres_prepared | multi_cred | 32 | 172 | 783 | 2065 | 3674 | 54702.7 | 0 | 21032 |
| direct_postgres_prepared | multi_cred | 64 | 380 | 1859 | 3999 | 5113 | 54882.3 | 0 | 21032 |
| httpgres_http1_neon | multi_cred | 1 | 104 | 185 | 198 | 2999 | 6601.3 | 0 | 21032 |
| httpgres_http1_neon | multi_cred | 4 | 176 | 332 | 1019 | 4687 | 14596.3 | 0 | 21032 |
| httpgres_http1_neon | multi_cred | 16 | 516 | 1260 | 1936 | 2794 | 24892.4 | 0 | 20776 |
| httpgres_http1_neon | multi_cred | 32 | 810 | 3669 | 6002 | 7625 | 23281.3 | 0 | 20908 |
| httpgres_http1_neon | multi_cred | 64 | 773 | 4201 | 6583 | 9900 | 22627.1 | 31 | 21164 |
| httpgres_native_v1 | multi_cred | 1 | 97 | 127 | 139 | 142 | 9839.2 | 0 | 20916 |
| httpgres_native_v1 | multi_cred | 4 | 190 | 317 | 473 | 720 | 18406.9 | 0 | 20916 |
| httpgres_native_v1 | multi_cred | 16 | 507 | 1324 | 1724 | 2757 | 25389.5 | 0 | 20916 |
| httpgres_native_v1 | multi_cred | 32 | 801 | 3929 | 5838 | 7844 | 23199.6 | 0 | 20924 |
| httpgres_native_v1 | multi_cred | 64 | 858 | 4354 | 6753 | 9437 | 21518.4 | 31 | 21428 |
| httpgres_official_client | multi_cred | 1 | 93 | 156 | 205 | 208 | 9058.8 | 0 | 21428 |
| httpgres_official_client | multi_cred | 4 | 191 | 365 | 506 | 823 | 17790.6 | 0 | 21184 |
| httpgres_official_client | multi_cred | 16 | 501 | 1363 | 1968 | 2720 | 24626.5 | 0 | 21188 |
| httpgres_official_client | multi_cred | 32 | 769 | 4040 | 6043 | 8936 | 22433.1 | 0 | 21188 |
| httpgres_official_client | multi_cred | 64 | 833 | 3867 | 5898 | 8709 | 22293.0 | 32 | 21312 |
| httpgres_websocket_bridge | multi_cred | 1 | 69 | 86 | 125 | 139 | 7462.9 | 0 | 21344 |
| httpgres_websocket_bridge | multi_cred | 4 | 121 | 193 | 520 | 883 | 19347.4 | 0 | 21388 |
| httpgres_websocket_bridge | multi_cred | 16 | 385 | 817 | 2161 | 2889 | 23047.2 | 0 | 22116 |
| httpgres_websocket_bridge | multi_cred | 32 | 821 | 1860 | 3057 | 4927 | 24192.1 | 0 | 22372 |
| httpgres_websocket_bridge | multi_cred | 64 | 1516 | 3123 | 5855 | 10376 | 25771.7 | 0 | 27112 |
| httpgres_http1_neon | response_limit_reject | 1 | 8929 | 11832 | 31604 | 31604 | 91.7 | 0 | 62332 |
| httpgres_http1_neon | response_limit_reject | 4 | 10882 | 16676 | 28424 | 32511 | 291.9 | 0 | 132208 |
| httpgres_http1_neon | response_limit_reject | 16 | 23790 | 93434 | 153823 | 307637 | 365.2 | 0 | 167628 |
| httpgres_http1_neon | response_limit_reject | 32 | 24198 | 227272 | 391290 | 540273 | 402.1 | 0 | 174032 |
| httpgres_native_v1 | response_limit_reject | 1 | 9127 | 10786 | 11011 | 11011 | 102.3 | 0 | 174032 |
| httpgres_native_v1 | response_limit_reject | 4 | 10543 | 14229 | 17046 | 18834 | 329.0 | 0 | 160276 |
| httpgres_native_v1 | response_limit_reject | 16 | 23812 | 97152 | 146338 | 242878 | 374.3 | 0 | 147752 |
| httpgres_native_v1 | response_limit_reject | 32 | 28933 | 218057 | 355524 | 473680 | 385.0 | 0 | 177360 |
| httpgres_official_client | response_limit_reject | 1 | 8818 | 9250 | 9431 | 9431 | 107.5 | 0 | 177360 |
| httpgres_official_client | response_limit_reject | 4 | 10594 | 14786 | 16499 | 16835 | 337.0 | 0 | 183920 |
| httpgres_official_client | response_limit_reject | 16 | 26875 | 84230 | 120047 | 160523 | 401.1 | 0 | 177360 |
| httpgres_official_client | response_limit_reject | 32 | 29820 | 236722 | 392692 | 456636 | 376.7 | 0 | 176820 |
| direct_postgres | pool_saturation | 32 | 417 | 1702 | 2304 | 3720 | 35066.7 | 0 | 161548 |
| direct_postgres | pool_saturation | 64 | 957 | 2785 | 5505 | 8163 | 36071.6 | 0 | 161548 |
| direct_postgres_prepared | pool_saturation | 32 | 153 | 895 | 2581 | 3594 | 51035.5 | 0 | 161548 |
| direct_postgres_prepared | pool_saturation | 64 | 368 | 1583 | 4141 | 8304 | 53570.8 | 0 | 161548 |
| httpgres_http1_neon | pool_saturation | 32 | 837 | 3777 | 5807 | 8391 | 22758.4 | 0 | 161548 |
| httpgres_http1_neon | pool_saturation | 64 | 803 | 4037 | 6556 | 9304 | 22419.1 | 31 | 161548 |
| httpgres_native_v1 | pool_saturation | 32 | 782 | 3694 | 5857 | 9831 | 23179.6 | 0 | 161548 |
| httpgres_native_v1 | pool_saturation | 64 | 870 | 3830 | 5591 | 8942 | 22650.4 | 31 | 161548 |
| httpgres_official_client | pool_saturation | 32 | 865 | 3818 | 6432 | 8280 | 22122.1 | 0 | 161548 |
| httpgres_official_client | pool_saturation | 64 | 910 | 4367 | 6911 | 9275 | 20120.9 | 32 | 161548 |
| httpgres_websocket_bridge | pool_saturation | 32 | 813 | 1593 | 3528 | 6110 | 23515.4 | 0 | 162596 |
| httpgres_websocket_bridge | pool_saturation | 64 | 1545 | 2643 | 4825 | 8897 | 25830.4 | 0 | 163044 |

## Skipped

- `param_select: websocket bridge suite limited to simple queries`
- `prep_cache_miss: websocket bridge suite limited to simple queries`
- `insert: websocket bridge suite limited to simple queries`
- `update: websocket bridge suite limited to simple queries`
- `insert_returning: websocket bridge suite limited to simple queries`
- `batch_5@any: batch not supported on direct_postgres`
- `batch_5@any: batch not supported on direct_postgres_prepared`
- `batch_5@any: batch not supported on httpgres_websocket_bridge`
- `batch_10@any: batch not supported on direct_postgres`
- `batch_10@any: batch not supported on direct_postgres_prepared`
- `batch_10@any: batch not supported on httpgres_websocket_bridge`
- `batch_50@any: batch not supported on direct_postgres`
- `batch_50@any: batch not supported on direct_postgres_prepared`
- `batch_50@any: batch not supported on httpgres_websocket_bridge`
- `mixed_rw@any: batch not supported on direct_postgres`
- `mixed_rw@any: batch not supported on direct_postgres_prepared`
- `mixed_rw@any: batch not supported on httpgres_websocket_bridge`
- `response_limit_reject: expect_error only on HTTP transports (skip direct_postgres)`
- `response_limit_reject: expect_error only on HTTP transports (skip direct_postgres_prepared)`
- `response_limit_reject: expect_error only on HTTP transports (skip httpgres_websocket_bridge)`
