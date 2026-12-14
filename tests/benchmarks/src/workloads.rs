//! Reproducible Phase 0 workloads for HTTPgres performance engineering.
//!
//! SQL and params are fixed strings so runs stay comparable across phases.

use serde_json::{json, Value};

/// How a single request is shaped on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestShape {
    /// Single Neon/native query object.
    Single,
    /// Batch `{ "queries": [...] }` (Neon) / native batch.
    Batch,
}

#[derive(Debug, Clone)]
pub struct Workload {
    pub id: &'static str,
    #[allow(dead_code)]
    pub description: &'static str,
    pub shape: RequestShape,
    /// Neon/native JSON body (query or queries).
    pub body: Value,
    /// Direct Postgres SQL for simple/prepared runners (single only).
    pub pg_sql: Option<&'static str>,
    /// Parameters for direct Postgres (text-encoded via tokio-postgres).
    pub pg_param_count: usize,
    /// Optional setup SQL run once against Postgres before the suite.
    pub setup_sql: Option<&'static str>,
    /// Expect non-success HTTP / query failure (e.g. response limit).
    pub expect_error: bool,
    /// Prefer fewer iterations (large payloads / batches).
    pub heavy: bool,
    /// Use alternate credentials (httpgres_b / db_b) for multi-tenant checks.
    pub alternate_identity: bool,
}

impl Workload {
    pub fn neon_body(&self) -> &Value {
        &self.body
    }

    pub fn iterations_for(&self, default: u32) -> u32 {
        if self.heavy {
            default.min(20).max(5)
        } else {
            default
        }
    }
}

/// Full Phase 0 workload catalogue (order is documentation order).
pub fn all_workloads() -> Vec<Workload> {
    let mut out = vec![
        Workload {
            id: "select_1",
            description: "SELECT 1",
            shape: RequestShape::Single,
            body: json!({"query":"SELECT 1::int AS n","params":[]}),
            pg_sql: Some("SELECT 1::int AS n"),
            pg_param_count: 0,
            setup_sql: None,
            expect_error: false,
            heavy: false,
            alternate_identity: false,
        },
        Workload {
            id: "param_select",
            description: "Parameterised SELECT",
            shape: RequestShape::Single,
            body: json!({"query":"SELECT $1::int AS n, $2::text AS t","params":[42, "hello"]}),
            pg_sql: Some("SELECT $1::int AS n, $2::text AS t"),
            pg_param_count: 2,
            setup_sql: None,
            expect_error: false,
            heavy: false,
            alternate_identity: false,
        },
        Workload {
            id: "prep_cache_hit",
            description: "Repeated identical SQL (statement cache hit path)",
            shape: RequestShape::Single,
            body: json!({"query":"SELECT 7::int AS n","params":[]}),
            pg_sql: Some("SELECT 7::int AS n"),
            pg_param_count: 0,
            setup_sql: None,
            expect_error: false,
            heavy: false,
            alternate_identity: false,
        },
        Workload {
            id: "prep_cache_miss",
            description: "Unique SQL each request (statement cache miss)",
            shape: RequestShape::Single,
            // Marker: harness rewrites query with a unique comment per iteration.
            body: json!({"query":"SELECT 1::int AS n /*__CACHE_MISS__*/","params":[]}),
            pg_sql: Some("SELECT 1::int AS n /*__CACHE_MISS__*/"),
            pg_param_count: 0,
            setup_sql: None,
            expect_error: false,
            heavy: false,
            alternate_identity: false,
        },
    ];

    for n in [10u32, 100, 1000, 10_000] {
        let sql: &'static str = match n {
            10 => "SELECT generate_series(1, 10) AS n",
            100 => "SELECT generate_series(1, 100) AS n",
            1000 => "SELECT generate_series(1, 1000) AS n",
            _ => "SELECT generate_series(1, 10000) AS n",
        };
        let heavy = n >= 1000;
        out.push(Workload {
            id: match n {
                10 => "rows_10",
                100 => "rows_100",
                1000 => "rows_1000",
                _ => "rows_10000",
            },
            description: match n {
                10 => "10-row result",
                100 => "100-row result",
                1000 => "1000-row result",
                _ => "10000-row result",
            },
            shape: RequestShape::Single,
            body: json!({"query": sql, "params": []}),
            pg_sql: Some(sql),
            pg_param_count: 0,
            setup_sql: None,
            expect_error: false,
            heavy,
            alternate_identity: false,
        });
    }

    out.push(Workload {
        id: "wide_rows",
        description: "Wide rows (16 text columns)",
        shape: RequestShape::Single,
        body: json!({
            "query": "SELECT \
                repeat('a', 64) AS c01, repeat('b', 64) AS c02, repeat('c', 64) AS c03, repeat('d', 64) AS c04, \
                repeat('e', 64) AS c05, repeat('f', 64) AS c06, repeat('g', 64) AS c07, repeat('h', 64) AS c08, \
                repeat('i', 64) AS c09, repeat('j', 64) AS c10, repeat('k', 64) AS c11, repeat('l', 64) AS c12, \
                repeat('m', 64) AS c13, repeat('n', 64) AS c14, repeat('o', 64) AS c15, repeat('p', 64) AS c16 \
                FROM generate_series(1, 50)",
            "params": []
        }),
        pg_sql: Some(
            "SELECT \
                repeat('a', 64) AS c01, repeat('b', 64) AS c02, repeat('c', 64) AS c03, repeat('d', 64) AS c04, \
                repeat('e', 64) AS c05, repeat('f', 64) AS c06, repeat('g', 64) AS c07, repeat('h', 64) AS c08, \
                repeat('i', 64) AS c09, repeat('j', 64) AS c10, repeat('k', 64) AS c11, repeat('l', 64) AS c12, \
                repeat('m', 64) AS c13, repeat('n', 64) AS c14, repeat('o', 64) AS c15, repeat('p', 64) AS c16 \
                FROM generate_series(1, 50)",
        ),
        pg_param_count: 0,
        setup_sql: None,
        expect_error: false,
        heavy: true,
        alternate_identity: false,
    });

    out.push(Workload {
        id: "json_jsonb",
        description: "JSON and JSONB columns",
        shape: RequestShape::Single,
        body: json!({
            "query": "SELECT '{\"a\":1,\"b\":[1,2,3]}'::json AS j, '{\"a\":1,\"b\":[1,2,3]}'::jsonb AS jb",
            "params": []
        }),
        pg_sql: Some(
            "SELECT '{\"a\":1,\"b\":[1,2,3]}'::json AS j, '{\"a\":1,\"b\":[1,2,3]}'::jsonb AS jb",
        ),
        pg_param_count: 0,
        setup_sql: None,
        expect_error: false,
        heavy: false,
        alternate_identity: false,
    });

    out.push(Workload {
        id: "types_mixed",
        description: "UUID, timestamps, numeric, bytea",
        shape: RequestShape::Single,
        body: json!({
            "query": "SELECT \
                'a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11'::uuid AS u, \
                '2024-01-02 03:04:05+00'::timestamptz AS ts, \
                '2024-01-02'::date AS d, \
                12345678901234567890.123::numeric AS n, \
                '\\xDEADBEEF'::bytea AS b",
            "params": []
        }),
        pg_sql: Some(
            "SELECT \
                'a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11'::uuid AS u, \
                '2024-01-02 03:04:05+00'::timestamptz AS ts, \
                '2024-01-02'::date AS d, \
                12345678901234567890.123::numeric AS n, \
                '\\xDEADBEEF'::bytea AS b",
        ),
        pg_param_count: 0,
        setup_sql: None,
        expect_error: false,
        heavy: false,
        alternate_identity: false,
    });

    out.push(Workload {
        id: "arrays",
        description: "PostgreSQL arrays",
        shape: RequestShape::Single,
        body: json!({
            "query": "SELECT ARRAY[1,2,3]::int[] AS ints, ARRAY['x','y']::text[] AS texts",
            "params": []
        }),
        pg_sql: Some("SELECT ARRAY[1,2,3]::int[] AS ints, ARRAY['x','y']::text[] AS texts"),
        pg_param_count: 0,
        setup_sql: None,
        expect_error: false,
        heavy: false,
        alternate_identity: false,
    });

    out.push(Workload {
        id: "insert",
        description: "INSERT",
        shape: RequestShape::Single,
        body: json!({
            "query": "INSERT INTO perf_bench_kv(k, v) VALUES ($1, $2)",
            "params": ["ins-key", "ins-val"]
        }),
        pg_sql: Some("INSERT INTO perf_bench_kv(k, v) VALUES ($1, $2)"),
        pg_param_count: 2,
        setup_sql: Some(
            "CREATE TABLE IF NOT EXISTS perf_bench_kv (\
                id bigserial PRIMARY KEY, \
                k text NOT NULL, \
                v text NOT NULL\
             )",
        ),
        expect_error: false,
        heavy: false,
        alternate_identity: false,
    });

    out.push(Workload {
        id: "update",
        description: "UPDATE",
        shape: RequestShape::Single,
        body: json!({
            "query": "UPDATE perf_bench_kv SET v = $1 WHERE k = $2",
            "params": ["upd-val", "seed-key"]
        }),
        pg_sql: Some("UPDATE perf_bench_kv SET v = $1 WHERE k = $2"),
        pg_param_count: 2,
        setup_sql: Some(
            "CREATE TABLE IF NOT EXISTS perf_bench_kv (\
                id bigserial PRIMARY KEY, \
                k text NOT NULL, \
                v text NOT NULL\
             ); \
             DELETE FROM perf_bench_kv WHERE k = 'seed-key'; \
             INSERT INTO perf_bench_kv(k, v) VALUES ('seed-key', 'seed-val')",
        ),
        expect_error: false,
        heavy: false,
        alternate_identity: false,
    });

    out.push(Workload {
        id: "insert_returning",
        description: "INSERT … RETURNING",
        shape: RequestShape::Single,
        body: json!({
            "query": "INSERT INTO perf_bench_kv(k, v) VALUES ($1, $2) RETURNING id, k, v",
            "params": ["ret-key", "ret-val"]
        }),
        pg_sql: Some("INSERT INTO perf_bench_kv(k, v) VALUES ($1, $2) RETURNING id, k, v"),
        pg_param_count: 2,
        setup_sql: Some(
            "CREATE TABLE IF NOT EXISTS perf_bench_kv (\
                id bigserial PRIMARY KEY, \
                k text NOT NULL, \
                v text NOT NULL\
             )",
        ),
        expect_error: false,
        heavy: false,
        alternate_identity: false,
    });

    for n in [5u32, 10, 50, 100] {
        let queries: Vec<Value> = (0..n)
            .map(|i| json!({"query": format!("SELECT {i}::int AS n"), "params": []}))
            .collect();
        out.push(Workload {
            id: match n {
                5 => "batch_5",
                10 => "batch_10",
                50 => "batch_50",
                _ => "batch_100",
            },
            description: match n {
                5 => "Batch of 5 queries",
                10 => "Batch of 10 queries",
                50 => "Batch of 50 queries",
                _ => "Batch of 100 queries",
            },
            shape: RequestShape::Batch,
            body: json!({"queries": queries}),
            pg_sql: None,
            pg_param_count: 0,
            setup_sql: None,
            expect_error: false,
            heavy: n >= 50,
            alternate_identity: false,
        });
    }

    out.push(Workload {
        id: "mixed_rw",
        description: "Mixed read/write batch",
        shape: RequestShape::Batch,
        body: json!({
            "queries": [
                {"query": "INSERT INTO perf_bench_kv(k, v) VALUES ($1, $2)", "params": ["mix-a", "1"]},
                {"query": "SELECT count(*)::int AS c FROM perf_bench_kv", "params": []},
                {"query": "UPDATE perf_bench_kv SET v = $1 WHERE k = $2", "params": ["2", "mix-a"]},
                {"query": "SELECT v FROM perf_bench_kv WHERE k = $1", "params": ["mix-a"]},
                {"query": "DELETE FROM perf_bench_kv WHERE k = $1", "params": ["mix-a"]}
            ]
        }),
        pg_sql: None,
        pg_param_count: 0,
        setup_sql: Some(
            "CREATE TABLE IF NOT EXISTS perf_bench_kv (\
                id bigserial PRIMARY KEY, \
                k text NOT NULL, \
                v text NOT NULL\
             )",
        ),
        expect_error: false,
        heavy: false,
        alternate_identity: false,
    });

    out.push(Workload {
        id: "multi_cred",
        description: "Alternate credentials/database (httpgres_b/db_b)",
        shape: RequestShape::Single,
        body: json!({"query":"SELECT current_user::text AS u, current_database()::text AS d","params":[]}),
        pg_sql: Some("SELECT current_user::text AS u, current_database()::text AS d"),
        pg_param_count: 0,
        setup_sql: None,
        expect_error: false,
        heavy: false,
        alternate_identity: true,
    });

    out.push(Workload {
        id: "response_limit_reject",
        description: "Oversized response rejected by gateway limit",
        shape: RequestShape::Single,
        // ~5 MiB of text vs default 4 MiB max_response_bytes.
        body: json!({
            "query": "SELECT repeat('x', 5 * 1024 * 1024) AS big",
            "params": []
        }),
        pg_sql: Some("SELECT repeat('x', 5 * 1024 * 1024) AS big"),
        pg_param_count: 0,
        setup_sql: None,
        expect_error: true,
        heavy: true,
        alternate_identity: false,
    });

    out.push(Workload {
        id: "pool_saturation",
        description: "SELECT 1 under pool pressure (same as select_1; high concurrency)",
        shape: RequestShape::Single,
        body: json!({"query":"SELECT 1::int AS n","params":[]}),
        pg_sql: Some("SELECT 1::int AS n"),
        pg_param_count: 0,
        setup_sql: None,
        expect_error: false,
        heavy: false,
        alternate_identity: false,
    });

    out
}

pub fn workload_by_id(id: &str) -> Option<Workload> {
    all_workloads().into_iter().find(|w| w.id == id)
}

pub fn parse_workload_list(s: &str) -> anyhow::Result<Vec<Workload>> {
    if s.trim().is_empty() {
        return Ok(all_workloads());
    }
    let mut out = Vec::new();
    for part in s.split(',') {
        let id = part.trim();
        let w = workload_by_id(id).ok_or_else(|| anyhow::anyhow!("unknown workload id: {id}"))?;
        out.push(w);
    }
    Ok(out)
}

/// Suites used by scripts/perf.
pub fn suite_workloads(suite: &str) -> anyhow::Result<Vec<Workload>> {
    let all = all_workloads();
    let pick = |ids: &[&str]| -> anyhow::Result<Vec<Workload>> {
        ids.iter()
            .map(|id| {
                all.iter()
                    .find(|w| w.id == *id)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("missing workload {id}"))
            })
            .collect()
    };
    match suite {
        "smoke" => pick(&["select_1"]),
        "core" => pick(&[
            "select_1",
            "param_select",
            "prep_cache_hit",
            "rows_100",
            "batch_10",
            "types_mixed",
        ]),
        "baseline" => Ok(all),
        "quick-baseline" => pick(&[
            "select_1",
            "param_select",
            "prep_cache_hit",
            "prep_cache_miss",
            "rows_10",
            "rows_100",
            "rows_1000",
            "wide_rows",
            "json_jsonb",
            "types_mixed",
            "arrays",
            "insert",
            "update",
            "insert_returning",
            "batch_5",
            "batch_10",
            "batch_50",
            "mixed_rw",
            "multi_cred",
            "response_limit_reject",
            "pool_saturation",
        ]),
        // Gaps suite: previously missing heavy workloads + high concurrency focus.
        "extended" => pick(&[
            "select_1",
            "param_select",
            "prep_cache_hit",
            "prep_cache_miss",
            "rows_100",
            "rows_1000",
            "rows_10000",
            "batch_10",
            "batch_50",
            "batch_100",
            "types_mixed",
            "pool_saturation",
        ]),
        other => anyhow::bail!(
            "unknown suite: {other} (smoke|core|quick-baseline|extended|baseline)"
        ),
    }
}
