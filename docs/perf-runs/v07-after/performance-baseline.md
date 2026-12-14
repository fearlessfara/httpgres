# HTTPgres performance results

**Real measurements only — never fabricated.**

- Gateway: `http://127.0.0.1:8080`
- Postgres: `127.0.0.1:5432`
- PgBouncer: `127.0.0.1:0`
- Default iterations/worker: `40`
- Duration secs (0=iteration mode): `0`
- Concurrency: `[1, 4, 16]`
- Generated (unix): `unix:1797274827`

| Transport | Workload | Conc | p50 µs | p95 µs | p99 µs | p99.9 µs | QPS | Attempted | Success | Failed | Samp% | Sustained c | RSS kB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| direct_postgres_prepared | select_1 | 1 | 249 | 412 | 501 | 501 | 2323.3 | 40 | 40 | 0 | 100.0 | 0.6 | 9776 |
| direct_postgres_prepared | select_1 | 4 | 252 | 327 | 367 | 379 | 9431.3 | 160 | 160 | 0 | 100.0 | 2.4 | 9776 |
| direct_postgres_prepared | select_1 | 16 | 398 | 606 | 937 | 1224 | 18325.0 | 640 | 640 | 0 | 100.0 | 7.7 | 9776 |
| httpgres_http1_neon | select_1 | 1 | 226 | 285 | 317 | 317 | 3300.3 | 40 | 40 | 0 | 100.0 | 0.7 | 11232 |
| httpgres_http1_neon | select_1 | 4 | 367 | 608 | 3841 | 4105 | 7196.9 | 160 | 160 | 0 | 100.0 | 3.3 | 11888 |
| httpgres_http1_neon | select_1 | 16 | 1436 | 1775 | 2353 | 2570 | 10609.6 | 640 | 640 | 0 | 100.0 | 15.3 | 12832 |
| httpgres_native_v1 | select_1 | 1 | 168 | 192 | 213 | 213 | 5652.1 | 40 | 40 | 0 | 100.0 | 1.0 | 12832 |
| httpgres_native_v1 | select_1 | 4 | 373 | 540 | 604 | 621 | 10139.0 | 160 | 160 | 0 | 100.0 | 3.8 | 12848 |
| httpgres_native_v1 | select_1 | 16 | 1391 | 1789 | 2444 | 2678 | 10903.1 | 640 | 640 | 0 | 100.0 | 15.3 | 13024 |
| direct_postgres_prepared | param_select | 1 | 96 | 110 | 140 | 140 | 6232.2 | 40 | 40 | 0 | 100.0 | 0.6 | 13024 |
| direct_postgres_prepared | param_select | 4 | 148 | 187 | 204 | 212 | 15734.5 | 160 | 160 | 0 | 100.0 | 2.3 | 13024 |
| direct_postgres_prepared | param_select | 16 | 364 | 556 | 850 | 981 | 24983.9 | 640 | 640 | 0 | 100.0 | 9.5 | 13024 |
| httpgres_http1_neon | param_select | 1 | 194 | 257 | 409 | 409 | 4729.2 | 40 | 40 | 0 | 100.0 | 0.9 | 13040 |
| httpgres_http1_neon | param_select | 4 | 380 | 605 | 651 | 712 | 9552.6 | 160 | 160 | 0 | 100.0 | 3.7 | 13072 |
| httpgres_http1_neon | param_select | 16 | 1406 | 1697 | 1930 | 2631 | 10870.1 | 640 | 640 | 0 | 100.0 | 15.4 | 13184 |
| httpgres_native_v1 | param_select | 1 | 168 | 210 | 245 | 245 | 5659.3 | 40 | 40 | 0 | 100.0 | 1.0 | 13200 |
| httpgres_native_v1 | param_select | 4 | 362 | 516 | 580 | 699 | 10220.3 | 160 | 160 | 0 | 100.0 | 3.8 | 13216 |
| httpgres_native_v1 | param_select | 16 | 1359 | 1676 | 3413 | 3700 | 10933.7 | 640 | 640 | 0 | 100.0 | 15.3 | 13344 |
| direct_postgres_prepared | prep_cache_hit | 1 | 97 | 111 | 112 | 112 | 6437.3 | 40 | 40 | 0 | 100.0 | 0.6 | 13344 |
| direct_postgres_prepared | prep_cache_hit | 4 | 149 | 188 | 212 | 220 | 16941.4 | 160 | 160 | 0 | 100.0 | 2.5 | 13344 |
| direct_postgres_prepared | prep_cache_hit | 16 | 346 | 534 | 898 | 1293 | 25463.6 | 640 | 640 | 0 | 100.0 | 9.3 | 13344 |
| httpgres_http1_neon | prep_cache_hit | 1 | 178 | 237 | 247 | 247 | 5060.2 | 40 | 40 | 0 | 100.0 | 0.9 | 13344 |
| httpgres_http1_neon | prep_cache_hit | 4 | 370 | 620 | 822 | 1008 | 9516.6 | 160 | 160 | 0 | 100.0 | 3.8 | 13376 |
| httpgres_http1_neon | prep_cache_hit | 16 | 1414 | 1729 | 1960 | 2358 | 10915.3 | 640 | 640 | 0 | 100.0 | 15.5 | 13488 |
| httpgres_native_v1 | prep_cache_hit | 1 | 168 | 207 | 210 | 210 | 5600.4 | 40 | 40 | 0 | 100.0 | 1.0 | 13504 |
| httpgres_native_v1 | prep_cache_hit | 4 | 352 | 524 | 596 | 653 | 10175.9 | 160 | 160 | 0 | 100.0 | 3.8 | 13520 |
| httpgres_native_v1 | prep_cache_hit | 16 | 1349 | 1608 | 2336 | 2448 | 11372.0 | 640 | 640 | 0 | 100.0 | 15.4 | 13648 |
| direct_postgres_prepared | prep_cache_miss | 1 | 101 | 124 | 136 | 136 | 3879.9 | 40 | 40 | 0 | 100.0 | 0.4 | 13648 |
| direct_postgres_prepared | prep_cache_miss | 4 | 153 | 210 | 225 | 269 | 10066.3 | 160 | 160 | 0 | 100.0 | 1.6 | 13648 |
| direct_postgres_prepared | prep_cache_miss | 16 | 385 | 592 | 750 | 1109 | 15371.2 | 640 | 640 | 0 | 100.0 | 6.1 | 13648 |
| httpgres_http1_neon | prep_cache_miss | 1 | 283 | 314 | 329 | 329 | 3371.0 | 40 | 40 | 0 | 100.0 | 1.0 | 13664 |
| httpgres_http1_neon | prep_cache_miss | 4 | 554 | 712 | 772 | 891 | 6890.9 | 160 | 160 | 0 | 100.0 | 3.8 | 13856 |
| httpgres_http1_neon | prep_cache_miss | 16 | 1942 | 2225 | 2473 | 3012 | 8040.8 | 640 | 640 | 0 | 100.0 | 15.5 | 14464 |
| httpgres_native_v1 | prep_cache_miss | 1 | 272 | 314 | 331 | 331 | 3516.8 | 40 | 40 | 0 | 100.0 | 1.0 | 14464 |
| httpgres_native_v1 | prep_cache_miss | 4 | 597 | 817 | 881 | 935 | 6376.2 | 160 | 160 | 0 | 100.0 | 3.8 | 14480 |
| httpgres_native_v1 | prep_cache_miss | 16 | 1913 | 3674 | 12325 | 12618 | 6847.4 | 640 | 640 | 0 | 100.0 | 15.6 | 14624 |
| direct_postgres_prepared | rows_10 | 1 | 89 | 117 | 198 | 198 | 4924.4 | 40 | 40 | 0 | 100.0 | 0.5 | 14624 |
| direct_postgres_prepared | rows_10 | 4 | 154 | 201 | 208 | 234 | 16648.0 | 160 | 160 | 0 | 100.0 | 2.6 | 14624 |
| direct_postgres_prepared | rows_10 | 16 | 360 | 536 | 617 | 1357 | 25735.5 | 640 | 640 | 0 | 100.0 | 9.6 | 14624 |
| httpgres_http1_neon | rows_10 | 1 | 179 | 215 | 228 | 228 | 5167.3 | 40 | 40 | 0 | 100.0 | 0.9 | 14624 |
| httpgres_http1_neon | rows_10 | 4 | 375 | 585 | 943 | 1124 | 9403.0 | 160 | 160 | 0 | 100.0 | 3.7 | 14656 |
| httpgres_http1_neon | rows_10 | 16 | 1441 | 1779 | 2548 | 3016 | 10490.3 | 640 | 640 | 0 | 100.0 | 15.3 | 14784 |
| httpgres_native_v1 | rows_10 | 1 | 170 | 208 | 228 | 228 | 5551.9 | 40 | 40 | 0 | 100.0 | 1.0 | 14784 |
| httpgres_native_v1 | rows_10 | 4 | 394 | 757 | 1171 | 1946 | 8423.8 | 160 | 160 | 0 | 100.0 | 3.8 | 14816 |
| httpgres_native_v1 | rows_10 | 16 | 1441 | 1760 | 2010 | 2620 | 10707.3 | 640 | 640 | 0 | 100.0 | 15.5 | 14928 |
| direct_postgres_prepared | rows_100 | 1 | 118 | 128 | 141 | 141 | 5689.4 | 40 | 40 | 0 | 100.0 | 0.7 | 14928 |
| direct_postgres_prepared | rows_100 | 4 | 175 | 254 | 287 | 303 | 14412.0 | 160 | 160 | 0 | 100.0 | 2.6 | 14928 |
| direct_postgres_prepared | rows_100 | 16 | 481 | 725 | 888 | 1181 | 21316.1 | 640 | 640 | 0 | 100.0 | 10.5 | 14928 |
| httpgres_http1_neon | rows_100 | 1 | 195 | 261 | 872 | 872 | 4413.5 | 40 | 40 | 0 | 100.0 | 0.9 | 14960 |
| httpgres_http1_neon | rows_100 | 4 | 389 | 597 | 808 | 1008 | 9283.3 | 160 | 160 | 0 | 100.0 | 3.7 | 14976 |
| httpgres_http1_neon | rows_100 | 16 | 1494 | 1768 | 2313 | 2582 | 10253.5 | 640 | 640 | 0 | 100.0 | 15.3 | 15104 |
| httpgres_native_v1 | rows_100 | 1 | 191 | 215 | 224 | 224 | 5040.8 | 40 | 40 | 0 | 100.0 | 1.0 | 15120 |
| httpgres_native_v1 | rows_100 | 4 | 393 | 580 | 636 | 799 | 9314.4 | 160 | 160 | 0 | 100.0 | 3.8 | 15216 |
| httpgres_native_v1 | rows_100 | 16 | 1475 | 1777 | 2407 | 2588 | 10407.3 | 640 | 640 | 0 | 100.0 | 15.3 | 15344 |
| direct_postgres_prepared | rows_1000 | 1 | 227 | 248 | 254 | 254 | 2842.0 | 20 | 20 | 0 | 100.0 | 0.7 | 15344 |
| direct_postgres_prepared | rows_1000 | 4 | 401 | 537 | 575 | 634 | 6522.2 | 80 | 80 | 0 | 100.0 | 2.7 | 15344 |
| direct_postgres_prepared | rows_1000 | 16 | 1020 | 1539 | 1797 | 2107 | 9438.7 | 320 | 320 | 0 | 100.0 | 10.1 | 15344 |
| httpgres_http1_neon | rows_1000 | 1 | 296 | 358 | 444 | 444 | 2824.6 | 20 | 20 | 0 | 100.0 | 0.9 | 15376 |
| httpgres_http1_neon | rows_1000 | 4 | 648 | 1001 | 1124 | 1159 | 5437.8 | 80 | 80 | 0 | 100.0 | 3.6 | 15376 |
| httpgres_http1_neon | rows_1000 | 16 | 2268 | 2896 | 3457 | 4336 | 6408.3 | 320 | 320 | 0 | 100.0 | 14.7 | 15568 |
| httpgres_native_v1 | rows_1000 | 1 | 318 | 366 | 404 | 404 | 2878.0 | 20 | 20 | 0 | 100.0 | 0.9 | 15600 |
| httpgres_native_v1 | rows_1000 | 4 | 653 | 865 | 930 | 1214 | 5692.6 | 80 | 80 | 0 | 100.0 | 3.7 | 15648 |
| httpgres_native_v1 | rows_1000 | 16 | 2179 | 2689 | 3320 | 4331 | 6806.7 | 320 | 320 | 0 | 100.0 | 15.0 | 15744 |
| direct_postgres_prepared | wide_rows | 1 | 301 | 335 | 336 | 336 | 2288.7 | 20 | 20 | 0 | 100.0 | 0.7 | 15744 |
| direct_postgres_prepared | wide_rows | 4 | 745 | 895 | 959 | 988 | 4065.4 | 80 | 80 | 0 | 100.0 | 3.0 | 15744 |
| direct_postgres_prepared | wide_rows | 16 | 3035 | 3473 | 3595 | 3897 | 4285.8 | 320 | 320 | 0 | 100.0 | 12.7 | 15744 |
| httpgres_http1_neon | wide_rows | 1 | 448 | 487 | 496 | 496 | 2057.8 | 20 | 20 | 0 | 100.0 | 0.9 | 15936 |
| httpgres_http1_neon | wide_rows | 4 | 1029 | 1564 | 2021 | 2337 | 3401.6 | 80 | 80 | 0 | 100.0 | 3.6 | 16144 |
| httpgres_http1_neon | wide_rows | 16 | 4264 | 5007 | 5571 | 7879 | 3526.7 | 320 | 320 | 0 | 100.0 | 15.0 | 16480 |
| httpgres_native_v1 | wide_rows | 1 | 449 | 485 | 510 | 510 | 2124.3 | 20 | 20 | 0 | 100.0 | 0.9 | 16544 |
| httpgres_native_v1 | wide_rows | 4 | 1042 | 1412 | 1564 | 1671 | 3463.1 | 80 | 80 | 0 | 100.0 | 3.7 | 16688 |
| httpgres_native_v1 | wide_rows | 16 | 4974 | 6154 | 6515 | 9727 | 3050.9 | 320 | 320 | 0 | 100.0 | 15.1 | 16768 |
| direct_postgres_prepared | json_jsonb | 1 | 97 | 106 | 112 | 112 | 6395.5 | 40 | 40 | 0 | 100.0 | 0.6 | 16768 |
| direct_postgres_prepared | json_jsonb | 4 | 149 | 192 | 199 | 206 | 17505.5 | 160 | 160 | 0 | 100.0 | 2.6 | 16768 |
| direct_postgres_prepared | json_jsonb | 16 | 355 | 585 | 862 | 1366 | 26526.1 | 640 | 640 | 0 | 100.0 | 10.1 | 16768 |
| httpgres_http1_neon | json_jsonb | 1 | 183 | 242 | 951 | 951 | 4610.0 | 40 | 40 | 0 | 100.0 | 0.9 | 16768 |
| httpgres_http1_neon | json_jsonb | 4 | 369 | 589 | 700 | 904 | 9290.3 | 160 | 160 | 0 | 100.0 | 3.6 | 16800 |
| httpgres_http1_neon | json_jsonb | 16 | 1578 | 2110 | 2557 | 3186 | 9466.0 | 640 | 640 | 0 | 100.0 | 15.2 | 16928 |
| httpgres_native_v1 | json_jsonb | 1 | 155 | 196 | 222 | 222 | 6084.7 | 40 | 40 | 0 | 100.0 | 1.0 | 16928 |
| httpgres_native_v1 | json_jsonb | 4 | 371 | 542 | 622 | 721 | 10082.8 | 160 | 160 | 0 | 100.0 | 3.9 | 16960 |
| httpgres_native_v1 | json_jsonb | 16 | 1449 | 1830 | 3942 | 4115 | 10186.6 | 640 | 640 | 0 | 100.0 | 15.3 | 17072 |
| direct_postgres_prepared | types_mixed | 1 | 86 | 100 | 107 | 107 | 7108.5 | 40 | 40 | 0 | 100.0 | 0.6 | 17072 |
| direct_postgres_prepared | types_mixed | 4 | 149 | 212 | 238 | 278 | 16130.7 | 160 | 160 | 0 | 100.0 | 2.4 | 17072 |
| direct_postgres_prepared | types_mixed | 16 | 386 | 921 | 1474 | 1573 | 22457.7 | 640 | 640 | 0 | 100.0 | 10.4 | 17072 |
| httpgres_http1_neon | types_mixed | 1 | 169 | 233 | 339 | 339 | 5179.0 | 40 | 40 | 0 | 100.0 | 0.9 | 17136 |
| httpgres_http1_neon | types_mixed | 4 | 383 | 586 | 721 | 1249 | 9348.9 | 160 | 160 | 0 | 100.0 | 3.8 | 17168 |
| httpgres_http1_neon | types_mixed | 16 | 1414 | 1655 | 2120 | 2622 | 10908.8 | 640 | 640 | 0 | 100.0 | 15.4 | 17296 |
| httpgres_native_v1 | types_mixed | 1 | 163 | 196 | 399 | 399 | 5650.0 | 40 | 40 | 0 | 100.0 | 1.0 | 17296 |
| httpgres_native_v1 | types_mixed | 4 | 384 | 540 | 583 | 668 | 9812.3 | 160 | 160 | 0 | 100.0 | 3.8 | 17328 |
| httpgres_native_v1 | types_mixed | 16 | 1379 | 1693 | 2164 | 2506 | 11132.7 | 640 | 640 | 0 | 100.0 | 15.4 | 17440 |
| direct_postgres_prepared | arrays | 1 | 94 | 105 | 117 | 117 | 6582.0 | 40 | 40 | 0 | 100.0 | 0.6 | 17440 |
| direct_postgres_prepared | arrays | 4 | 144 | 175 | 207 | 256 | 16952.1 | 160 | 160 | 0 | 100.0 | 2.4 | 17440 |
| direct_postgres_prepared | arrays | 16 | 394 | 608 | 933 | 1367 | 23894.6 | 640 | 640 | 0 | 100.0 | 9.8 | 17440 |
| httpgres_http1_neon | arrays | 1 | 176 | 248 | 416 | 416 | 4998.5 | 40 | 40 | 0 | 100.0 | 0.9 | 17456 |
| httpgres_http1_neon | arrays | 4 | 374 | 544 | 688 | 864 | 9722.1 | 160 | 160 | 0 | 100.0 | 3.7 | 17472 |
| httpgres_http1_neon | arrays | 16 | 1429 | 1726 | 2306 | 2733 | 10775.2 | 640 | 640 | 0 | 100.0 | 15.4 | 17600 |
| httpgres_native_v1 | arrays | 1 | 170 | 208 | 231 | 231 | 5635.4 | 40 | 40 | 0 | 100.0 | 1.0 | 17600 |
| httpgres_native_v1 | arrays | 4 | 372 | 533 | 636 | 732 | 10007.1 | 160 | 160 | 0 | 100.0 | 3.8 | 17632 |
| httpgres_native_v1 | arrays | 16 | 1368 | 1642 | 2255 | 2436 | 11171.9 | 640 | 640 | 0 | 100.0 | 15.4 | 17760 |
| direct_postgres_prepared | insert | 1 | 154 | 190 | 191 | 191 | 4513.2 | 40 | 40 | 0 | 100.0 | 0.7 | 17760 |
| direct_postgres_prepared | insert | 4 | 284 | 347 | 405 | 449 | 10705.4 | 160 | 160 | 0 | 100.0 | 2.9 | 17760 |
| direct_postgres_prepared | insert | 16 | 623 | 887 | 1580 | 1944 | 17345.0 | 640 | 640 | 0 | 100.0 | 11.3 | 17760 |
| httpgres_http1_neon | insert | 1 | 246 | 324 | 387 | 387 | 3713.2 | 40 | 40 | 0 | 100.0 | 0.9 | 17760 |
| httpgres_http1_neon | insert | 4 | 576 | 803 | 911 | 1638 | 6281.3 | 160 | 160 | 0 | 100.0 | 3.7 | 17776 |
| httpgres_http1_neon | insert | 16 | 1957 | 2326 | 2693 | 3262 | 7896.6 | 640 | 640 | 0 | 100.0 | 15.5 | 17888 |
| httpgres_native_v1 | insert | 1 | 226 | 265 | 356 | 356 | 4102.3 | 40 | 40 | 0 | 100.0 | 1.0 | 17888 |
| httpgres_native_v1 | insert | 4 | 541 | 725 | 788 | 821 | 6925.8 | 160 | 160 | 0 | 100.0 | 3.8 | 17904 |
| httpgres_native_v1 | insert | 16 | 1845 | 2232 | 2760 | 3197 | 8325.2 | 640 | 640 | 0 | 100.0 | 15.4 | 18016 |
| direct_postgres_prepared | update | 1 | 431 | 450 | 464 | 464 | 1993.7 | 40 | 40 | 0 | 100.0 | 0.9 | 18016 |
| direct_postgres_prepared | update | 4 | 610 | 698 | 742 | 784 | 5528.7 | 160 | 160 | 0 | 100.0 | 3.4 | 18016 |
| direct_postgres_prepared | update | 16 | 1946 | 8477 | 12683 | 18885 | 4768.0 | 640 | 640 | 0 | 100.0 | 13.5 | 18016 |
| httpgres_http1_neon | update | 1 | 515 | 551 | 552 | 552 | 1856.0 | 40 | 40 | 0 | 100.0 | 1.0 | 18016 |
| httpgres_http1_neon | update | 4 | 910 | 1135 | 1308 | 1709 | 4144.6 | 160 | 160 | 0 | 100.0 | 3.8 | 18048 |
| httpgres_http1_neon | update | 16 | 3504 | 5994 | 6935 | 8252 | 4048.8 | 640 | 640 | 0 | 100.0 | 15.3 | 18160 |
| httpgres_native_v1 | update | 1 | 513 | 553 | 696 | 696 | 1851.4 | 40 | 40 | 0 | 100.0 | 1.0 | 18160 |
| httpgres_native_v1 | update | 4 | 893 | 1209 | 1279 | 1307 | 4247.4 | 160 | 160 | 0 | 100.0 | 3.8 | 18176 |
| httpgres_native_v1 | update | 16 | 3421 | 5946 | 7485 | 8740 | 4109.7 | 640 | 640 | 0 | 100.0 | 15.1 | 18288 |
| direct_postgres_prepared | insert_returning | 1 | 147 | 221 | 295 | 295 | 4492.1 | 40 | 40 | 0 | 100.0 | 0.7 | 18288 |
| direct_postgres_prepared | insert_returning | 4 | 274 | 358 | 412 | 437 | 10777.4 | 160 | 160 | 0 | 100.0 | 2.9 | 18288 |
| direct_postgres_prepared | insert_returning | 16 | 625 | 839 | 1312 | 1450 | 18160.2 | 640 | 640 | 0 | 100.0 | 11.5 | 18288 |
| httpgres_http1_neon | insert_returning | 1 | 246 | 294 | 353 | 353 | 3760.6 | 40 | 40 | 0 | 100.0 | 0.9 | 18320 |
| httpgres_http1_neon | insert_returning | 4 | 549 | 757 | 906 | 989 | 6572.0 | 160 | 160 | 0 | 100.0 | 3.7 | 18336 |
| httpgres_http1_neon | insert_returning | 16 | 1896 | 2227 | 2481 | 3389 | 8159.6 | 640 | 640 | 0 | 100.0 | 15.4 | 18464 |
| httpgres_native_v1 | insert_returning | 1 | 238 | 339 | 431 | 431 | 3830.0 | 40 | 40 | 0 | 100.0 | 1.0 | 18464 |
| httpgres_native_v1 | insert_returning | 4 | 548 | 730 | 778 | 804 | 6987.8 | 160 | 160 | 0 | 100.0 | 3.8 | 18480 |
| httpgres_native_v1 | insert_returning | 16 | 1817 | 2105 | 2263 | 2577 | 8494.1 | 640 | 640 | 0 | 100.0 | 15.4 | 18608 |
| httpgres_http1_neon | batch_5 | 1 | 739 | 822 | 961 | 961 | 1324.5 | 40 | 40 | 0 | 100.0 | 1.0 | 18704 |
| httpgres_http1_neon | batch_5 | 4 | 1286 | 1524 | 1630 | 1793 | 2954.1 | 160 | 160 | 0 | 100.0 | 3.8 | 18752 |
| httpgres_http1_neon | batch_5 | 16 | 4212 | 4599 | 4866 | 6367 | 3687.7 | 640 | 640 | 0 | 100.0 | 15.5 | 18944 |
| httpgres_native_v1 | batch_5 | 1 | 778 | 1131 | 1383 | 1383 | 1176.5 | 40 | 40 | 0 | 100.0 | 1.0 | 18960 |
| httpgres_native_v1 | batch_5 | 4 | 1314 | 1508 | 1573 | 1596 | 2933.2 | 160 | 160 | 0 | 100.0 | 3.8 | 18992 |
| httpgres_native_v1 | batch_5 | 16 | 4170 | 4739 | 7552 | 7812 | 3649.3 | 640 | 640 | 0 | 100.0 | 15.4 | 19200 |
| httpgres_http1_neon | batch_10 | 1 | 1198 | 1250 | 1307 | 1307 | 832.5 | 40 | 40 | 0 | 100.0 | 1.0 | 19280 |
| httpgres_http1_neon | batch_10 | 4 | 2062 | 2421 | 2803 | 2873 | 1839.0 | 160 | 160 | 0 | 100.0 | 3.8 | 19328 |
| httpgres_http1_neon | batch_10 | 16 | 6558 | 7069 | 7383 | 10317 | 2369.0 | 640 | 640 | 0 | 100.0 | 15.5 | 19600 |
| httpgres_native_v1 | batch_10 | 1 | 1214 | 1266 | 1276 | 1276 | 817.6 | 40 | 40 | 0 | 100.0 | 1.0 | 19616 |
| httpgres_native_v1 | batch_10 | 4 | 2084 | 2391 | 2471 | 2520 | 1839.7 | 160 | 160 | 0 | 100.0 | 3.9 | 19664 |
| httpgres_native_v1 | batch_10 | 16 | 6626 | 7525 | 8091 | 10715 | 2327.0 | 640 | 640 | 0 | 100.0 | 15.5 | 19936 |
| httpgres_http1_neon | batch_50 | 1 | 4916 | 4978 | 5000 | 5000 | 192.3 | 20 | 20 | 0 | 100.0 | 0.9 | 20016 |
| httpgres_http1_neon | batch_50 | 4 | 8029 | 10819 | 11350 | 11832 | 456.0 | 80 | 80 | 0 | 100.0 | 3.8 | 20240 |
| httpgres_http1_neon | batch_50 | 16 | 24616 | 25996 | 28730 | 37335 | 611.4 | 320 | 320 | 0 | 100.0 | 15.1 | 20976 |
| httpgres_native_v1 | batch_50 | 1 | 4953 | 5806 | 6108 | 6108 | 186.7 | 20 | 20 | 0 | 100.0 | 0.9 | 21024 |
| httpgres_native_v1 | batch_50 | 4 | 7878 | 8260 | 8385 | 8411 | 479.5 | 80 | 80 | 0 | 100.0 | 3.8 | 21120 |
| httpgres_native_v1 | batch_50 | 16 | 24890 | 33064 | 36879 | 37778 | 587.5 | 320 | 320 | 0 | 100.0 | 15.2 | 21616 |
| httpgres_http1_neon | mixed_rw | 1 | 2114 | 2199 | 4088 | 4088 | 446.3 | 40 | 40 | 0 | 100.0 | 1.0 | 21632 |
| httpgres_http1_neon | mixed_rw | 4 | 2957 | 3604 | 4175 | 4481 | 1269.6 | 160 | 160 | 0 | 100.0 | 3.8 | 21664 |
| httpgres_http1_neon | mixed_rw | 16 | 9823 | 12573 | 15352 | 16029 | 1539.0 | 640 | 640 | 0 | 100.0 | 15.5 | 21824 |
| httpgres_native_v1 | mixed_rw | 1 | 2090 | 2140 | 3634 | 3634 | 456.7 | 40 | 40 | 0 | 100.0 | 1.0 | 21824 |
| httpgres_native_v1 | mixed_rw | 4 | 2985 | 3698 | 5307 | 5355 | 1262.4 | 160 | 160 | 0 | 100.0 | 3.9 | 21856 |
| httpgres_native_v1 | mixed_rw | 16 | 10084 | 13547 | 15401 | 18374 | 1493.7 | 640 | 640 | 0 | 100.0 | 15.4 | 22016 |
| direct_postgres_prepared | multi_cred | 1 | 95 | 106 | 121 | 121 | 6388.4 | 40 | 40 | 0 | 100.0 | 0.6 | 22016 |
| direct_postgres_prepared | multi_cred | 4 | 142 | 191 | 225 | 241 | 16052.0 | 160 | 160 | 0 | 100.0 | 2.4 | 22016 |
| direct_postgres_prepared | multi_cred | 16 | 327 | 557 | 952 | 1450 | 26727.9 | 640 | 640 | 0 | 100.0 | 9.5 | 22016 |
| httpgres_http1_neon | multi_cred | 1 | 167 | 211 | 2305 | 2305 | 3611.1 | 40 | 40 | 0 | 100.0 | 0.8 | 22080 |
| httpgres_http1_neon | multi_cred | 4 | 370 | 528 | 3465 | 3702 | 7391.7 | 160 | 160 | 0 | 100.0 | 3.2 | 22176 |
| httpgres_http1_neon | multi_cred | 16 | 1410 | 1660 | 1899 | 2662 | 10864.1 | 640 | 640 | 0 | 100.0 | 15.4 | 22320 |
| httpgres_native_v1 | multi_cred | 1 | 172 | 190 | 208 | 208 | 5613.2 | 40 | 40 | 0 | 100.0 | 1.0 | 22320 |
| httpgres_native_v1 | multi_cred | 4 | 363 | 485 | 564 | 579 | 10427.1 | 160 | 160 | 0 | 100.0 | 3.8 | 22352 |
| httpgres_native_v1 | multi_cred | 16 | 1373 | 1617 | 2244 | 2425 | 11246.1 | 640 | 640 | 0 | 100.0 | 15.4 | 22480 |
| httpgres_http1_neon | response_limit_reject | 1 | 23319 | 25914 | 35792 | 35792 | 38.8 | 20 | 20 | 0 | 100.0 | 0.9 | 42496 |
| httpgres_http1_neon | response_limit_reject | 4 | 49413 | 124012 | 220757 | 320199 | 52.3 | 80 | 80 | 0 | 100.0 | 3.2 | 88368 |
| httpgres_http1_neon | response_limit_reject | 16 | 280597 | 355882 | 382504 | 539098 | 52.2 | 320 | 320 | 0 | 100.0 | 15.0 | 96624 |
| httpgres_native_v1 | response_limit_reject | 1 | 23578 | 23959 | 24068 | 24068 | 40.4 | 20 | 20 | 0 | 100.0 | 1.0 | 96624 |
| httpgres_native_v1 | response_limit_reject | 4 | 73543 | 104577 | 117092 | 122415 | 49.8 | 80 | 80 | 0 | 100.0 | 3.7 | 96640 |
| httpgres_native_v1 | response_limit_reject | 16 | 277387 | 314667 | 412004 | 1697192 | 51.5 | 320 | 320 | 0 | 100.0 | 14.3 | 96688 |
| direct_postgres_prepared | pool_saturation | 1 | 96 | 108 | 136 | 136 | 6409.4 | 40 | 40 | 0 | 100.0 | 0.6 | 96688 |
| httpgres_http1_neon | pool_saturation | 1 | 185 | 209 | 246 | 246 | 5210.9 | 40 | 40 | 0 | 100.0 | 1.0 | 96704 |
| httpgres_native_v1 | pool_saturation | 1 | 163 | 203 | 221 | 221 | 5787.4 | 40 | 40 | 0 | 100.0 | 1.0 | 96704 |

## Skipped

- `batch_5@any: batch not supported on direct_postgres_prepared`
- `batch_10@any: batch not supported on direct_postgres_prepared`
- `batch_50@any: batch not supported on direct_postgres_prepared`
- `mixed_rw@any: batch not supported on direct_postgres_prepared`
- `response_limit_reject: expect_error only on HTTP transports (skip direct_postgres_prepared)`

## Honesty notes

- Workers stay alive after request failures; `failed` is request-level.
- QPS uses `success / wall_secs` only.
- Rows with `Samp%` ≪ 100% (iteration mode) or high `failed` are incomplete loads — do not treat as saturated capacity.
