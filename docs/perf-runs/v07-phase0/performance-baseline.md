# HTTPgres performance results

**Real measurements only — never fabricated.**

- Gateway: `http://127.0.0.1:8080`
- Postgres: `127.0.0.1:5432`
- PgBouncer: `127.0.0.1:0`
- Default iterations/worker: `40`
- Duration secs (0=iteration mode): `0`
- Concurrency: `[1, 4, 16]`
- Generated (unix): `unix:1797273008`

| Transport | Workload | Conc | p50 µs | p95 µs | p99 µs | p99.9 µs | QPS | Attempted | Success | Failed | Samp% | Sustained c | RSS kB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| direct_postgres | select_1 | 1 | 380 | 484 | 512 | 512 | 1994.6 | 40 | 40 | 0 | 100.0 | 0.8 | 9584 |
| direct_postgres | select_1 | 4 | 419 | 510 | 544 | 567 | 7129.9 | 160 | 160 | 0 | 100.0 | 3.0 | 9584 |
| direct_postgres | select_1 | 16 | 840 | 1776 | 2196 | 2396 | 13595.3 | 640 | 640 | 0 | 100.0 | 12.6 | 9584 |
| direct_postgres_prepared | select_1 | 1 | 92 | 108 | 139 | 139 | 6572.4 | 40 | 40 | 0 | 100.0 | 0.6 | 9584 |
| direct_postgres_prepared | select_1 | 4 | 147 | 185 | 243 | 251 | 16811.0 | 160 | 160 | 0 | 100.0 | 2.5 | 9584 |
| direct_postgres_prepared | select_1 | 16 | 344 | 499 | 777 | 852 | 26119.7 | 640 | 640 | 0 | 100.0 | 9.2 | 9584 |
| httpgres_http1_neon | select_1 | 1 | 195 | 242 | 2397 | 2397 | 2786.5 | 40 | 40 | 0 | 100.0 | 0.8 | 10992 |
| httpgres_http1_neon | select_1 | 4 | 425 | 835 | 3858 | 4259 | 6905.9 | 160 | 160 | 0 | 100.0 | 3.6 | 11456 |
| httpgres_http1_neon | select_1 | 16 | 659 | 6121 | 9559 | 12436 | 8288.0 | 640 | 640 | 0 | 100.0 | 13.7 | 12192 |
| httpgres_native_v1 | select_1 | 1 | 189 | 265 | 772 | 772 | 4564.8 | 40 | 40 | 0 | 100.0 | 1.0 | 12224 |
| httpgres_native_v1 | select_1 | 4 | 450 | 794 | 1178 | 2007 | 7924.3 | 160 | 160 | 0 | 100.0 | 3.9 | 12272 |
| httpgres_native_v1 | select_1 | 16 | 755 | 6139 | 10797 | 14297 | 8123.4 | 640 | 640 | 0 | 100.0 | 13.2 | 12512 |
| direct_postgres | param_select | 1 | 198 | 217 | 230 | 230 | 3909.0 | 40 | 40 | 0 | 100.0 | 0.8 | 12512 |
| direct_postgres | param_select | 4 | 320 | 393 | 432 | 443 | 9820.7 | 160 | 160 | 0 | 100.0 | 3.2 | 12512 |
| direct_postgres | param_select | 16 | 850 | 1234 | 1595 | 2502 | 13835.0 | 640 | 640 | 0 | 100.0 | 12.0 | 12512 |
| direct_postgres_prepared | param_select | 1 | 94 | 107 | 139 | 139 | 6689.0 | 40 | 40 | 0 | 100.0 | 0.6 | 12512 |
| direct_postgres_prepared | param_select | 4 | 140 | 204 | 226 | 264 | 16831.0 | 160 | 160 | 0 | 100.0 | 2.5 | 12512 |
| direct_postgres_prepared | param_select | 16 | 366 | 618 | 874 | 1458 | 24558.7 | 640 | 640 | 0 | 100.0 | 9.5 | 12512 |
| httpgres_http1_neon | param_select | 1 | 189 | 249 | 394 | 394 | 4796.5 | 40 | 40 | 0 | 100.0 | 0.9 | 12528 |
| httpgres_http1_neon | param_select | 4 | 441 | 789 | 1022 | 1125 | 7821.1 | 160 | 160 | 0 | 100.0 | 3.7 | 12528 |
| httpgres_http1_neon | param_select | 16 | 768 | 6581 | 10417 | 15765 | 7754.1 | 640 | 640 | 0 | 100.0 | 13.6 | 12672 |
| httpgres_native_v1 | param_select | 1 | 188 | 231 | 347 | 347 | 5040.3 | 40 | 40 | 0 | 100.0 | 1.0 | 12672 |
| httpgres_native_v1 | param_select | 4 | 431 | 763 | 970 | 1125 | 8225.9 | 160 | 160 | 0 | 100.0 | 3.8 | 12672 |
| httpgres_native_v1 | param_select | 16 | 798 | 5224 | 8374 | 17663 | 8483.0 | 640 | 640 | 0 | 100.0 | 13.8 | 12688 |
| direct_postgres | prep_cache_hit | 1 | 195 | 212 | 233 | 233 | 3967.5 | 40 | 40 | 0 | 100.0 | 0.8 | 12688 |
| direct_postgres | prep_cache_hit | 4 | 315 | 396 | 434 | 479 | 9686.6 | 160 | 160 | 0 | 100.0 | 3.1 | 12688 |
| direct_postgres | prep_cache_hit | 16 | 756 | 994 | 1231 | 1360 | 16435.5 | 640 | 640 | 0 | 100.0 | 12.7 | 12688 |
| direct_postgres_prepared | prep_cache_hit | 1 | 94 | 105 | 110 | 110 | 6580.5 | 40 | 40 | 0 | 100.0 | 0.6 | 12688 |
| direct_postgres_prepared | prep_cache_hit | 4 | 146 | 180 | 229 | 266 | 17208.8 | 160 | 160 | 0 | 100.0 | 2.5 | 12688 |
| direct_postgres_prepared | prep_cache_hit | 16 | 347 | 504 | 622 | 968 | 24579.9 | 640 | 640 | 0 | 100.0 | 8.7 | 12688 |
| httpgres_http1_neon | prep_cache_hit | 1 | 191 | 265 | 352 | 352 | 4710.8 | 40 | 40 | 0 | 100.0 | 0.9 | 12704 |
| httpgres_http1_neon | prep_cache_hit | 4 | 438 | 724 | 798 | 1096 | 8147.2 | 160 | 160 | 0 | 100.0 | 3.8 | 12704 |
| httpgres_http1_neon | prep_cache_hit | 16 | 756 | 6310 | 9636 | 11831 | 8379.1 | 640 | 640 | 0 | 100.0 | 13.9 | 12720 |
| httpgres_native_v1 | prep_cache_hit | 1 | 183 | 224 | 250 | 250 | 5145.8 | 40 | 40 | 0 | 100.0 | 1.0 | 12720 |
| httpgres_native_v1 | prep_cache_hit | 4 | 418 | 748 | 847 | 1079 | 8228.1 | 160 | 160 | 0 | 100.0 | 3.7 | 12736 |
| httpgres_native_v1 | prep_cache_hit | 16 | 636 | 5698 | 9486 | 21185 | 8379.8 | 640 | 640 | 0 | 100.0 | 13.5 | 12736 |
| direct_postgres | prep_cache_miss | 1 | 197 | 222 | 230 | 230 | 3919.0 | 40 | 40 | 0 | 100.0 | 0.8 | 12736 |
| direct_postgres | prep_cache_miss | 4 | 312 | 395 | 435 | 482 | 10062.2 | 160 | 160 | 0 | 100.0 | 3.1 | 12736 |
| direct_postgres | prep_cache_miss | 16 | 781 | 1119 | 1821 | 2354 | 14850.8 | 640 | 640 | 0 | 100.0 | 12.0 | 12736 |
| direct_postgres_prepared | prep_cache_miss | 1 | 97 | 111 | 125 | 125 | 3984.7 | 40 | 40 | 0 | 100.0 | 0.4 | 12736 |
| direct_postgres_prepared | prep_cache_miss | 4 | 162 | 216 | 269 | 399 | 9762.5 | 160 | 160 | 0 | 100.0 | 1.6 | 12736 |
| direct_postgres_prepared | prep_cache_miss | 16 | 383 | 598 | 875 | 1618 | 15439.9 | 640 | 640 | 0 | 100.0 | 6.3 | 12736 |
| httpgres_http1_neon | prep_cache_miss | 1 | 281 | 308 | 328 | 328 | 3466.3 | 40 | 40 | 0 | 100.0 | 1.0 | 12752 |
| httpgres_http1_neon | prep_cache_miss | 4 | 630 | 864 | 941 | 1170 | 5999.9 | 160 | 160 | 0 | 100.0 | 3.8 | 12864 |
| httpgres_http1_neon | prep_cache_miss | 16 | 1038 | 7875 | 13096 | 15947 | 6238.8 | 640 | 640 | 0 | 100.0 | 14.1 | 13152 |
| httpgres_native_v1 | prep_cache_miss | 1 | 281 | 314 | 329 | 329 | 3435.3 | 40 | 40 | 0 | 100.0 | 1.0 | 13152 |
| httpgres_native_v1 | prep_cache_miss | 4 | 624 | 872 | 995 | 1171 | 6164.8 | 160 | 160 | 0 | 100.0 | 3.9 | 13168 |
| httpgres_native_v1 | prep_cache_miss | 16 | 1036 | 7259 | 11448 | 14275 | 6414.3 | 640 | 640 | 0 | 100.0 | 14.2 | 13200 |
| direct_postgres | rows_10 | 1 | 202 | 226 | 228 | 228 | 3861.5 | 40 | 40 | 0 | 100.0 | 0.8 | 13200 |
| direct_postgres | rows_10 | 4 | 313 | 413 | 421 | 478 | 9623.9 | 160 | 160 | 0 | 100.0 | 3.1 | 13200 |
| direct_postgres | rows_10 | 16 | 759 | 993 | 1238 | 1635 | 16140.9 | 640 | 640 | 0 | 100.0 | 12.5 | 13200 |
| direct_postgres_prepared | rows_10 | 1 | 97 | 113 | 116 | 116 | 6688.0 | 40 | 40 | 0 | 100.0 | 0.6 | 13200 |
| direct_postgres_prepared | rows_10 | 4 | 152 | 210 | 231 | 295 | 16631.7 | 160 | 160 | 0 | 100.0 | 2.6 | 13200 |
| direct_postgres_prepared | rows_10 | 16 | 357 | 505 | 755 | 1235 | 24271.8 | 640 | 640 | 0 | 100.0 | 8.9 | 13200 |
| httpgres_http1_neon | rows_10 | 1 | 192 | 262 | 375 | 375 | 4670.5 | 40 | 40 | 0 | 100.0 | 0.9 | 13200 |
| httpgres_http1_neon | rows_10 | 4 | 430 | 788 | 941 | 991 | 7930.9 | 160 | 160 | 0 | 100.0 | 3.7 | 13200 |
| httpgres_http1_neon | rows_10 | 16 | 649 | 6374 | 10815 | 13830 | 7918.0 | 640 | 640 | 0 | 100.0 | 13.7 | 13216 |
| httpgres_native_v1 | rows_10 | 1 | 192 | 304 | 439 | 439 | 4727.8 | 40 | 40 | 0 | 100.0 | 1.0 | 13216 |
| httpgres_native_v1 | rows_10 | 4 | 460 | 824 | 1002 | 1126 | 8029.4 | 160 | 160 | 0 | 100.0 | 3.9 | 13216 |
| httpgres_native_v1 | rows_10 | 16 | 817 | 5982 | 9983 | 12745 | 8117.5 | 640 | 640 | 0 | 100.0 | 13.9 | 13232 |
| direct_postgres | rows_100 | 1 | 221 | 242 | 244 | 244 | 3642.1 | 40 | 40 | 0 | 100.0 | 0.8 | 13232 |
| direct_postgres | rows_100 | 4 | 356 | 418 | 454 | 464 | 9215.5 | 160 | 160 | 0 | 100.0 | 3.3 | 13232 |
| direct_postgres | rows_100 | 16 | 821 | 1076 | 1351 | 2034 | 14802.4 | 640 | 640 | 0 | 100.0 | 12.4 | 13232 |
| direct_postgres_prepared | rows_100 | 1 | 116 | 129 | 148 | 148 | 5757.8 | 40 | 40 | 0 | 100.0 | 0.7 | 13232 |
| direct_postgres_prepared | rows_100 | 4 | 174 | 229 | 250 | 292 | 15294.7 | 160 | 160 | 0 | 100.0 | 2.7 | 13232 |
| direct_postgres_prepared | rows_100 | 16 | 412 | 606 | 753 | 983 | 24511.2 | 640 | 640 | 0 | 100.0 | 10.5 | 13232 |
| httpgres_http1_neon | rows_100 | 1 | 215 | 289 | 336 | 336 | 4276.4 | 40 | 40 | 0 | 100.0 | 0.9 | 13232 |
| httpgres_http1_neon | rows_100 | 4 | 469 | 842 | 991 | 1052 | 7533.2 | 160 | 160 | 0 | 100.0 | 3.7 | 13248 |
| httpgres_http1_neon | rows_100 | 16 | 1137 | 6631 | 10493 | 13005 | 6966.9 | 640 | 640 | 0 | 100.0 | 14.3 | 13264 |
| httpgres_native_v1 | rows_100 | 1 | 202 | 254 | 277 | 277 | 4706.9 | 40 | 40 | 0 | 100.0 | 1.0 | 13264 |
| httpgres_native_v1 | rows_100 | 4 | 447 | 739 | 817 | 987 | 8042.3 | 160 | 160 | 0 | 100.0 | 3.8 | 13264 |
| httpgres_native_v1 | rows_100 | 16 | 1117 | 6698 | 16090 | 23666 | 6429.1 | 640 | 640 | 0 | 100.0 | 14.3 | 13280 |
| direct_postgres | rows_1000 | 1 | 332 | 349 | 354 | 354 | 2234.7 | 20 | 20 | 0 | 100.0 | 0.7 | 13280 |
| direct_postgres | rows_1000 | 4 | 569 | 695 | 748 | 852 | 5289.2 | 80 | 80 | 0 | 100.0 | 3.0 | 13280 |
| direct_postgres | rows_1000 | 16 | 1725 | 2456 | 4078 | 9332 | 6618.2 | 320 | 320 | 0 | 100.0 | 11.7 | 13280 |
| direct_postgres_prepared | rows_1000 | 1 | 221 | 242 | 263 | 263 | 2937.1 | 20 | 20 | 0 | 100.0 | 0.7 | 13280 |
| direct_postgres_prepared | rows_1000 | 4 | 379 | 534 | 564 | 604 | 6841.0 | 80 | 80 | 0 | 100.0 | 2.7 | 13280 |
| direct_postgres_prepared | rows_1000 | 16 | 1253 | 1861 | 2821 | 6045 | 8222.7 | 320 | 320 | 0 | 100.0 | 10.5 | 13280 |
| httpgres_http1_neon | rows_1000 | 1 | 355 | 402 | 994 | 994 | 2423.1 | 20 | 20 | 0 | 100.0 | 0.9 | 13296 |
| httpgres_http1_neon | rows_1000 | 4 | 746 | 1118 | 1244 | 1259 | 4750.5 | 80 | 80 | 0 | 100.0 | 3.6 | 13488 |
| httpgres_http1_neon | rows_1000 | 16 | 1071 | 8794 | 13988 | 18950 | 5150.1 | 320 | 320 | 0 | 100.0 | 12.7 | 13520 |
| httpgres_native_v1 | rows_1000 | 1 | 329 | 375 | 381 | 381 | 2801.0 | 20 | 20 | 0 | 100.0 | 0.9 | 13536 |
| httpgres_native_v1 | rows_1000 | 4 | 669 | 933 | 1124 | 1234 | 5333.6 | 80 | 80 | 0 | 100.0 | 3.7 | 13568 |
| httpgres_native_v1 | rows_1000 | 16 | 1208 | 9212 | 12563 | 16493 | 5342.5 | 320 | 320 | 0 | 100.0 | 13.1 | 13584 |
| direct_postgres | wide_rows | 1 | 447 | 644 | 688 | 688 | 1646.3 | 20 | 20 | 0 | 100.0 | 0.8 | 13584 |
| direct_postgres | wide_rows | 4 | 1020 | 1346 | 1587 | 1657 | 3151.9 | 80 | 80 | 0 | 100.0 | 3.2 | 13584 |
| direct_postgres | wide_rows | 16 | 3363 | 4007 | 4447 | 5062 | 3950.6 | 320 | 320 | 0 | 100.0 | 13.2 | 13584 |
| direct_postgres_prepared | wide_rows | 1 | 308 | 815 | 926 | 926 | 1779.2 | 20 | 20 | 0 | 100.0 | 0.8 | 13584 |
| direct_postgres_prepared | wide_rows | 4 | 743 | 909 | 990 | 1072 | 4153.4 | 80 | 80 | 0 | 100.0 | 3.0 | 13584 |
| direct_postgres_prepared | wide_rows | 16 | 2992 | 3255 | 3318 | 3391 | 4437.5 | 320 | 320 | 0 | 100.0 | 12.7 | 13584 |
| httpgres_http1_neon | wide_rows | 1 | 429 | 488 | 643 | 643 | 2041.1 | 20 | 20 | 0 | 100.0 | 0.9 | 13664 |
| httpgres_http1_neon | wide_rows | 4 | 1059 | 1661 | 2031 | 2243 | 3323.2 | 80 | 80 | 0 | 100.0 | 3.7 | 14016 |
| httpgres_http1_neon | wide_rows | 16 | 1665 | 13784 | 25624 | 28064 | 3262.8 | 320 | 320 | 0 | 100.0 | 12.3 | 14224 |
| httpgres_native_v1 | wide_rows | 1 | 440 | 473 | 475 | 475 | 2156.1 | 20 | 20 | 0 | 100.0 | 0.9 | 14224 |
| httpgres_native_v1 | wide_rows | 4 | 1062 | 1531 | 1711 | 2347 | 3303.9 | 80 | 80 | 0 | 100.0 | 3.6 | 14224 |
| httpgres_native_v1 | wide_rows | 16 | 1850 | 16435 | 24707 | 55199 | 2851.3 | 320 | 320 | 0 | 100.0 | 12.3 | 14288 |
| direct_postgres | json_jsonb | 1 | 205 | 227 | 236 | 236 | 3836.3 | 40 | 40 | 0 | 100.0 | 0.8 | 14288 |
| direct_postgres | json_jsonb | 4 | 320 | 403 | 429 | 517 | 10011.4 | 160 | 160 | 0 | 100.0 | 3.2 | 14288 |
| direct_postgres | json_jsonb | 16 | 782 | 1023 | 1170 | 1584 | 15869.7 | 640 | 640 | 0 | 100.0 | 12.4 | 14288 |
| direct_postgres_prepared | json_jsonb | 1 | 95 | 105 | 109 | 109 | 6587.8 | 40 | 40 | 0 | 100.0 | 0.6 | 14288 |
| direct_postgres_prepared | json_jsonb | 4 | 148 | 191 | 212 | 246 | 17032.8 | 160 | 160 | 0 | 100.0 | 2.5 | 14288 |
| direct_postgres_prepared | json_jsonb | 16 | 346 | 516 | 585 | 1275 | 28421.2 | 640 | 640 | 0 | 100.0 | 10.2 | 14288 |
| httpgres_http1_neon | json_jsonb | 1 | 199 | 234 | 403 | 403 | 4767.7 | 40 | 40 | 0 | 100.0 | 0.9 | 14336 |
| httpgres_http1_neon | json_jsonb | 4 | 449 | 758 | 833 | 947 | 7936.5 | 160 | 160 | 0 | 100.0 | 3.7 | 14336 |
| httpgres_http1_neon | json_jsonb | 16 | 736 | 6292 | 10835 | 13904 | 8086.8 | 640 | 640 | 0 | 100.0 | 14.0 | 14352 |
| httpgres_native_v1 | json_jsonb | 1 | 171 | 243 | 374 | 374 | 5252.5 | 40 | 40 | 0 | 100.0 | 1.0 | 14352 |
| httpgres_native_v1 | json_jsonb | 4 | 448 | 742 | 876 | 1001 | 8097.8 | 160 | 160 | 0 | 100.0 | 3.8 | 14352 |
| httpgres_native_v1 | json_jsonb | 16 | 762 | 6366 | 10290 | 13526 | 8040.5 | 640 | 640 | 0 | 100.0 | 13.7 | 14368 |
| direct_postgres | types_mixed | 1 | 207 | 238 | 264 | 264 | 3717.6 | 40 | 40 | 0 | 100.0 | 0.8 | 14368 |
| direct_postgres | types_mixed | 4 | 330 | 424 | 481 | 501 | 9400.2 | 160 | 160 | 0 | 100.0 | 3.2 | 14368 |
| direct_postgres | types_mixed | 16 | 792 | 1220 | 1398 | 1659 | 14742.1 | 640 | 640 | 0 | 100.0 | 12.1 | 14368 |
| direct_postgres_prepared | types_mixed | 1 | 95 | 105 | 114 | 114 | 6623.0 | 40 | 40 | 0 | 100.0 | 0.6 | 14368 |
| direct_postgres_prepared | types_mixed | 4 | 146 | 205 | 235 | 285 | 16044.3 | 160 | 160 | 0 | 100.0 | 2.4 | 14368 |
| direct_postgres_prepared | types_mixed | 16 | 349 | 610 | 804 | 1086 | 25350.8 | 640 | 640 | 0 | 100.0 | 9.3 | 14368 |
| httpgres_http1_neon | types_mixed | 1 | 200 | 252 | 486 | 486 | 4196.6 | 40 | 40 | 0 | 100.0 | 0.9 | 14416 |
| httpgres_http1_neon | types_mixed | 4 | 426 | 760 | 909 | 973 | 7836.8 | 160 | 160 | 0 | 100.0 | 3.8 | 14416 |
| httpgres_http1_neon | types_mixed | 16 | 735 | 5576 | 10796 | 13761 | 8125.4 | 640 | 640 | 0 | 100.0 | 13.6 | 14432 |
| httpgres_native_v1 | types_mixed | 1 | 189 | 234 | 242 | 242 | 5105.0 | 40 | 40 | 0 | 100.0 | 1.0 | 14432 |
| httpgres_native_v1 | types_mixed | 4 | 444 | 891 | 1246 | 1469 | 7523.9 | 160 | 160 | 0 | 100.0 | 3.7 | 14432 |
| httpgres_native_v1 | types_mixed | 16 | 740 | 5940 | 8877 | 11639 | 8103.3 | 640 | 640 | 0 | 100.0 | 13.5 | 14448 |
| direct_postgres | arrays | 1 | 221 | 357 | 399 | 399 | 3405.6 | 40 | 40 | 0 | 100.0 | 0.8 | 14448 |
| direct_postgres | arrays | 4 | 350 | 566 | 670 | 743 | 8313.3 | 160 | 160 | 0 | 100.0 | 3.1 | 14448 |
| direct_postgres | arrays | 16 | 774 | 1156 | 1585 | 2145 | 15457.1 | 640 | 640 | 0 | 100.0 | 12.5 | 14448 |
| direct_postgres_prepared | arrays | 1 | 96 | 106 | 121 | 121 | 6482.1 | 40 | 40 | 0 | 100.0 | 0.6 | 14448 |
| direct_postgres_prepared | arrays | 4 | 144 | 191 | 232 | 277 | 16811.4 | 160 | 160 | 0 | 100.0 | 2.5 | 14448 |
| direct_postgres_prepared | arrays | 16 | 328 | 615 | 851 | 1564 | 25379.3 | 640 | 640 | 0 | 100.0 | 9.1 | 14448 |
| httpgres_http1_neon | arrays | 1 | 192 | 290 | 410 | 410 | 4612.9 | 40 | 40 | 0 | 100.0 | 0.9 | 14464 |
| httpgres_http1_neon | arrays | 4 | 473 | 748 | 806 | 912 | 7712.3 | 160 | 160 | 0 | 100.0 | 3.7 | 14464 |
| httpgres_http1_neon | arrays | 16 | 808 | 6247 | 10368 | 13428 | 8284.0 | 640 | 640 | 0 | 100.0 | 14.2 | 14480 |
| httpgres_native_v1 | arrays | 1 | 177 | 244 | 282 | 282 | 5189.0 | 40 | 40 | 0 | 100.0 | 1.0 | 14480 |
| httpgres_native_v1 | arrays | 4 | 447 | 744 | 878 | 1559 | 7904.1 | 160 | 160 | 0 | 100.0 | 3.8 | 14480 |
| httpgres_native_v1 | arrays | 16 | 789 | 6330 | 10741 | 14198 | 8005.5 | 640 | 640 | 0 | 100.0 | 14.4 | 14496 |
| direct_postgres | insert | 1 | 240 | 289 | 308 | 308 | 3290.4 | 40 | 40 | 0 | 100.0 | 0.8 | 14496 |
| direct_postgres | insert | 4 | 460 | 565 | 637 | 748 | 7285.6 | 160 | 160 | 0 | 100.0 | 3.4 | 14496 |
| direct_postgres | insert | 16 | 1070 | 1393 | 1650 | 1703 | 12143.5 | 640 | 640 | 0 | 100.0 | 13.2 | 14496 |
| direct_postgres_prepared | insert | 1 | 141 | 157 | 167 | 167 | 4938.4 | 40 | 40 | 0 | 100.0 | 0.7 | 14496 |
| direct_postgres_prepared | insert | 4 | 266 | 372 | 442 | 454 | 11016.2 | 160 | 160 | 0 | 100.0 | 3.0 | 14496 |
| direct_postgres_prepared | insert | 16 | 603 | 815 | 1125 | 1455 | 18574.4 | 640 | 640 | 0 | 100.0 | 11.3 | 14496 |
| httpgres_http1_neon | insert | 1 | 251 | 304 | 342 | 342 | 3727.0 | 40 | 40 | 0 | 100.0 | 0.9 | 14496 |
| httpgres_http1_neon | insert | 4 | 625 | 883 | 1053 | 1171 | 5881.7 | 160 | 160 | 0 | 100.0 | 3.7 | 14512 |
| httpgres_http1_neon | insert | 16 | 1229 | 7142 | 10348 | 13383 | 6331.8 | 640 | 640 | 0 | 100.0 | 14.0 | 14512 |
| httpgres_native_v1 | insert | 1 | 239 | 296 | 304 | 304 | 3943.6 | 40 | 40 | 0 | 100.0 | 1.0 | 14512 |
| httpgres_native_v1 | insert | 4 | 623 | 822 | 933 | 999 | 6072.7 | 160 | 160 | 0 | 100.0 | 3.8 | 14528 |
| httpgres_native_v1 | insert | 16 | 1189 | 6546 | 10306 | 13036 | 6637.8 | 640 | 640 | 0 | 100.0 | 14.2 | 14528 |
| direct_postgres | update | 1 | 345 | 373 | 394 | 394 | 2457.5 | 40 | 40 | 0 | 100.0 | 0.9 | 14528 |
| direct_postgres | update | 4 | 612 | 767 | 938 | 1074 | 5512.3 | 160 | 160 | 0 | 100.0 | 3.4 | 14528 |
| direct_postgres | update | 16 | 1991 | 9306 | 14400 | 18594 | 4569.6 | 640 | 640 | 0 | 100.0 | 13.7 | 14528 |
| direct_postgres_prepared | update | 1 | 256 | 277 | 284 | 284 | 3129.2 | 40 | 40 | 0 | 100.0 | 0.8 | 14528 |
| direct_postgres_prepared | update | 4 | 441 | 611 | 692 | 713 | 7284.5 | 160 | 160 | 0 | 100.0 | 3.3 | 14528 |
| direct_postgres_prepared | update | 16 | 1565 | 6772 | 9620 | 12703 | 5649.6 | 640 | 640 | 0 | 100.0 | 13.4 | 14528 |
| httpgres_http1_neon | update | 1 | 336 | 381 | 479 | 479 | 2758.3 | 40 | 40 | 0 | 100.0 | 0.9 | 14544 |
| httpgres_http1_neon | update | 4 | 830 | 1348 | 1450 | 1653 | 4435.4 | 160 | 160 | 0 | 100.0 | 3.8 | 14544 |
| httpgres_http1_neon | update | 16 | 1512 | 10947 | 24337 | 28349 | 4271.4 | 640 | 640 | 0 | 100.0 | 13.0 | 14560 |
| httpgres_native_v1 | update | 1 | 324 | 391 | 417 | 417 | 2915.9 | 40 | 40 | 0 | 100.0 | 1.0 | 14560 |
| httpgres_native_v1 | update | 4 | 827 | 1325 | 1649 | 1888 | 4320.8 | 160 | 160 | 0 | 100.0 | 3.7 | 14560 |
| httpgres_native_v1 | update | 16 | 1643 | 11984 | 20886 | 40122 | 4327.6 | 640 | 640 | 0 | 100.0 | 13.8 | 14576 |
| direct_postgres | insert_returning | 1 | 243 | 274 | 417 | 417 | 3286.5 | 40 | 40 | 0 | 100.0 | 0.8 | 14576 |
| direct_postgres | insert_returning | 4 | 445 | 602 | 635 | 740 | 7178.7 | 160 | 160 | 0 | 100.0 | 3.3 | 14576 |
| direct_postgres | insert_returning | 16 | 1100 | 1523 | 1760 | 2076 | 11637.3 | 640 | 640 | 0 | 100.0 | 13.1 | 14576 |
| direct_postgres_prepared | insert_returning | 1 | 142 | 169 | 323 | 323 | 4819.7 | 40 | 40 | 0 | 100.0 | 0.7 | 14576 |
| direct_postgres_prepared | insert_returning | 4 | 277 | 377 | 411 | 439 | 10604.1 | 160 | 160 | 0 | 100.0 | 2.9 | 14576 |
| direct_postgres_prepared | insert_returning | 16 | 688 | 1114 | 1403 | 1661 | 15902.2 | 640 | 640 | 0 | 100.0 | 11.4 | 14576 |
| httpgres_http1_neon | insert_returning | 1 | 257 | 338 | 428 | 428 | 3581.8 | 40 | 40 | 0 | 100.0 | 0.9 | 14576 |
| httpgres_http1_neon | insert_returning | 4 | 665 | 884 | 973 | 1031 | 5617.8 | 160 | 160 | 0 | 100.0 | 3.8 | 14576 |
| httpgres_http1_neon | insert_returning | 16 | 1256 | 6701 | 11332 | 16117 | 6336.7 | 640 | 640 | 0 | 100.0 | 14.4 | 14592 |
| httpgres_native_v1 | insert_returning | 1 | 245 | 320 | 339 | 339 | 3770.5 | 40 | 40 | 0 | 100.0 | 1.0 | 14592 |
| httpgres_native_v1 | insert_returning | 4 | 636 | 880 | 946 | 1063 | 5998.0 | 160 | 160 | 0 | 100.0 | 3.8 | 14592 |
| httpgres_native_v1 | insert_returning | 16 | 1308 | 7132 | 11527 | 14941 | 6311.5 | 640 | 640 | 0 | 100.0 | 14.2 | 14608 |
| httpgres_http1_neon | batch_5 | 1 | 746 | 1037 | 1064 | 1064 | 1263.5 | 40 | 40 | 0 | 100.0 | 1.0 | 14688 |
| httpgres_http1_neon | batch_5 | 4 | 1377 | 1622 | 1750 | 1938 | 2749.4 | 160 | 160 | 0 | 100.0 | 3.8 | 14688 |
| httpgres_http1_neon | batch_5 | 16 | 2244 | 12993 | 23143 | 33682 | 3274.1 | 640 | 640 | 0 | 100.0 | 13.8 | 14704 |
| httpgres_native_v1 | batch_5 | 1 | 735 | 773 | 783 | 783 | 1318.3 | 40 | 40 | 0 | 100.0 | 1.0 | 14736 |
| httpgres_native_v1 | batch_5 | 4 | 1350 | 1547 | 1659 | 1777 | 2847.5 | 160 | 160 | 0 | 100.0 | 3.9 | 14736 |
| httpgres_native_v1 | batch_5 | 16 | 2403 | 13789 | 23664 | 33372 | 3298.0 | 640 | 640 | 0 | 100.0 | 14.4 | 14752 |
| httpgres_http1_neon | batch_10 | 1 | 1220 | 1255 | 1291 | 1291 | 796.6 | 40 | 40 | 0 | 100.0 | 1.0 | 14800 |
| httpgres_http1_neon | batch_10 | 4 | 2126 | 2598 | 4094 | 4390 | 1742.1 | 160 | 160 | 0 | 100.0 | 3.9 | 14816 |
| httpgres_http1_neon | batch_10 | 16 | 3524 | 20613 | 35238 | 52029 | 2160.5 | 640 | 640 | 0 | 100.0 | 13.8 | 14832 |
| httpgres_native_v1 | batch_10 | 1 | 1210 | 1253 | 1261 | 1261 | 807.1 | 40 | 40 | 0 | 100.0 | 1.0 | 14848 |
| httpgres_native_v1 | batch_10 | 4 | 2132 | 2378 | 2465 | 2802 | 1808.5 | 160 | 160 | 0 | 100.0 | 3.9 | 14864 |
| httpgres_native_v1 | batch_10 | 16 | 3435 | 21599 | 37968 | 46537 | 2206.4 | 640 | 640 | 0 | 100.0 | 13.7 | 14896 |
| httpgres_http1_neon | batch_50 | 1 | 4903 | 5884 | 6056 | 6056 | 185.2 | 20 | 20 | 0 | 100.0 | 0.9 | 15040 |
| httpgres_http1_neon | batch_50 | 4 | 8057 | 8440 | 8734 | 9885 | 463.2 | 80 | 80 | 0 | 100.0 | 3.7 | 15120 |
| httpgres_http1_neon | batch_50 | 16 | 12441 | 75347 | 158326 | 187710 | 591.9 | 320 | 320 | 0 | 100.0 | 12.2 | 15360 |
| httpgres_native_v1 | batch_50 | 1 | 4918 | 5035 | 5134 | 5134 | 193.1 | 20 | 20 | 0 | 100.0 | 0.9 | 15376 |
| httpgres_native_v1 | batch_50 | 4 | 8037 | 8393 | 8474 | 8534 | 471.9 | 80 | 80 | 0 | 100.0 | 3.8 | 15408 |
| httpgres_native_v1 | batch_50 | 16 | 12441 | 67299 | 115378 | 214392 | 575.3 | 320 | 320 | 0 | 100.0 | 11.2 | 15488 |
| httpgres_http1_neon | mixed_rw | 1 | 1605 | 1637 | 1791 | 1791 | 602.7 | 40 | 40 | 0 | 100.0 | 1.0 | 15504 |
| httpgres_http1_neon | mixed_rw | 4 | 2451 | 2800 | 2872 | 3049 | 1562.9 | 160 | 160 | 0 | 100.0 | 3.9 | 15520 |
| httpgres_http1_neon | mixed_rw | 16 | 4040 | 26097 | 48073 | 77264 | 1804.5 | 640 | 640 | 0 | 100.0 | 13.2 | 15536 |
| httpgres_native_v1 | mixed_rw | 1 | 1579 | 1646 | 1831 | 1831 | 612.8 | 40 | 40 | 0 | 100.0 | 1.0 | 15536 |
| httpgres_native_v1 | mixed_rw | 4 | 2462 | 2708 | 2779 | 2840 | 1577.7 | 160 | 160 | 0 | 100.0 | 3.9 | 15536 |
| httpgres_native_v1 | mixed_rw | 16 | 4024 | 24601 | 46783 | 72438 | 1822.3 | 640 | 640 | 0 | 100.0 | 13.3 | 15584 |
| direct_postgres | multi_cred | 1 | 204 | 223 | 257 | 257 | 3838.8 | 40 | 40 | 0 | 100.0 | 0.8 | 15584 |
| direct_postgres | multi_cred | 4 | 329 | 397 | 428 | 431 | 9760.7 | 160 | 160 | 0 | 100.0 | 3.2 | 15584 |
| direct_postgres | multi_cred | 16 | 772 | 1045 | 1303 | 1598 | 16026.8 | 640 | 640 | 0 | 100.0 | 12.6 | 15584 |
| direct_postgres_prepared | multi_cred | 1 | 97 | 108 | 122 | 122 | 6546.0 | 40 | 40 | 0 | 100.0 | 0.6 | 15584 |
| direct_postgres_prepared | multi_cred | 4 | 138 | 190 | 198 | 218 | 17042.0 | 160 | 160 | 0 | 100.0 | 2.4 | 15584 |
| direct_postgres_prepared | multi_cred | 16 | 348 | 522 | 696 | 1093 | 26903.0 | 640 | 640 | 0 | 100.0 | 9.7 | 15584 |
| httpgres_http1_neon | multi_cred | 1 | 196 | 275 | 2179 | 2179 | 3278.6 | 40 | 40 | 0 | 100.0 | 0.8 | 15664 |
| httpgres_http1_neon | multi_cred | 4 | 429 | 734 | 3798 | 5699 | 6608.5 | 160 | 160 | 0 | 100.0 | 3.4 | 15776 |
| httpgres_http1_neon | multi_cred | 16 | 796 | 5893 | 9915 | 11402 | 8202.5 | 640 | 640 | 0 | 100.0 | 14.3 | 15792 |
| httpgres_native_v1 | multi_cred | 1 | 176 | 239 | 259 | 259 | 5391.8 | 40 | 40 | 0 | 100.0 | 1.0 | 15792 |
| httpgres_native_v1 | multi_cred | 4 | 425 | 730 | 821 | 1100 | 8275.0 | 160 | 160 | 0 | 100.0 | 3.7 | 15792 |
| httpgres_native_v1 | multi_cred | 16 | 666 | 6003 | 9760 | 13856 | 8063.6 | 640 | 640 | 0 | 100.0 | 13.2 | 15808 |
| httpgres_http1_neon | response_limit_reject | 1 | 18629 | 18956 | 19774 | 19774 | 49.4 | 20 | 20 | 0 | 100.0 | 0.9 | 41024 |
| httpgres_http1_neon | response_limit_reject | 4 | 41126 | 193477 | 211197 | 236573 | 53.7 | 80 | 80 | 0 | 100.0 | 3.4 | 86688 |
| httpgres_http1_neon | response_limit_reject | 16 | 163903 | 700662 | 1243383 | 1809413 | 52.8 | 320 | 320 | 0 | 100.0 | 13.5 | 100048 |
| httpgres_native_v1 | response_limit_reject | 1 | 19158 | 19475 | 20590 | 20590 | 49.7 | 20 | 20 | 0 | 100.0 | 1.0 | 100048 |
| httpgres_native_v1 | response_limit_reject | 4 | 52949 | 127736 | 133612 | 166228 | 53.3 | 80 | 80 | 0 | 100.0 | 3.6 | 100048 |
| httpgres_native_v1 | response_limit_reject | 16 | 187629 | 728986 | 1180784 | 1703782 | 52.2 | 320 | 320 | 0 | 100.0 | 13.2 | 100048 |
| direct_postgres | pool_saturation | 1 | 208 | 243 | 272 | 272 | 3747.3 | 40 | 40 | 0 | 100.0 | 0.8 | 100048 |
| direct_postgres_prepared | pool_saturation | 1 | 87 | 92 | 114 | 114 | 6955.8 | 40 | 40 | 0 | 100.0 | 0.6 | 100048 |
| httpgres_http1_neon | pool_saturation | 1 | 196 | 248 | 252 | 252 | 4883.5 | 40 | 40 | 0 | 100.0 | 1.0 | 100048 |
| httpgres_native_v1 | pool_saturation | 1 | 182 | 250 | 836 | 836 | 4779.3 | 40 | 40 | 0 | 100.0 | 1.0 | 100048 |

## Skipped

- `batch_5@any: batch not supported on direct_postgres`
- `batch_5@any: batch not supported on direct_postgres_prepared`
- `batch_10@any: batch not supported on direct_postgres`
- `batch_10@any: batch not supported on direct_postgres_prepared`
- `batch_50@any: batch not supported on direct_postgres`
- `batch_50@any: batch not supported on direct_postgres_prepared`
- `mixed_rw@any: batch not supported on direct_postgres`
- `mixed_rw@any: batch not supported on direct_postgres_prepared`
- `response_limit_reject: expect_error only on HTTP transports (skip direct_postgres)`
- `response_limit_reject: expect_error only on HTTP transports (skip direct_postgres_prepared)`

## Honesty notes

- Workers stay alive after request failures; `failed` is request-level.
- QPS uses `success / wall_secs` only.
- Rows with `Samp%` ≪ 100% (iteration mode) or high `failed` are incomplete loads — do not treat as saturated capacity.
