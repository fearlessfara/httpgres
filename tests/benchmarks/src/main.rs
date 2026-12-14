//! Reproducible multi-transport / multi-workload benchmarks for HTTPgres.
//!
//! Measures real wall-clock samples only. Never invents numbers.

mod aggregate;
mod resources;
mod stats;
mod workloads;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aggregate::{aggregate, classify_http_err, classify_status, AggregateInput};
use anyhow::{bail, Context, Result};
use base64::Engine;
use clap::Parser;
use httpgres_bridge::{Bridge, BridgeConfig};
use resources::{discover_gateway_pid, merge_delta, sample_gateway};
use stats::{RunResult, WorkerOutcome};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_postgres::types::ToSql;
use tokio_postgres::NoTls;
use workloads::{parse_workload_list, suite_workloads, RequestShape, Workload};

#[derive(Debug, Parser)]
#[command(
    name = "httpgres-bench",
    about = "HTTPgres transport/workload benchmarks"
)]
struct Args {
    #[arg(
        long,
        env = "HTTPGRES_BENCH_GATEWAY",
        default_value = "http://127.0.0.1:8080"
    )]
    gateway: String,

    #[arg(long, env = "HTTPGRES_BENCH_PG_HOST", default_value = "127.0.0.1")]
    pg_host: String,

    #[arg(long, env = "HTTPGRES_BENCH_PG_PORT", default_value_t = 5432)]
    pg_port: u16,

    #[arg(
        long,
        env = "HTTPGRES_BENCH_PGBOUNCER_HOST",
        default_value = "127.0.0.1"
    )]
    pgbouncer_host: String,

    #[arg(long, env = "HTTPGRES_BENCH_PGBOUNCER_PORT", default_value_t = 6432)]
    pgbouncer_port: u16,

    #[arg(long, env = "HTTPGRES_BENCH_USER", default_value = "httpgres_a")]
    user: String,

    #[arg(long, env = "HTTPGRES_BENCH_PASSWORD", default_value = "password_a")]
    password: String,

    #[arg(long, env = "HTTPGRES_BENCH_DB", default_value = "db_a")]
    database: String,

    #[arg(long, env = "HTTPGRES_BENCH_USER_B", default_value = "httpgres_b")]
    user_b: String,

    #[arg(long, env = "HTTPGRES_BENCH_PASSWORD_B", default_value = "password_b")]
    password_b: String,

    #[arg(long, env = "HTTPGRES_BENCH_DB_B", default_value = "db_b")]
    database_b: String,

    /// Comma-separated concurrency levels.
    #[arg(long, default_value = "1,4,16,32,64,128,256")]
    concurrency: String,

    /// Warm iterations per worker (after one warmup query). Heavy workloads clamp lower.
    /// Ignored as a stop condition when `--duration-secs` > 0 (still logged as the
    /// configured default).
    #[arg(long, default_value_t = 100)]
    iterations: u32,

    /// Sustained measurement window in seconds per (workload, transport, concurrency).
    /// When > 0, each worker loops until the wall clock expires instead of a fixed
    /// iteration count (preferred for high-c honesty; 30–60s recommended).
    #[arg(long, default_value_t = 0)]
    duration_secs: u64,

    #[arg(long, default_value_t = false)]
    fail_fast: bool,

    /// Legacy smoke: concurrency=1, iterations=20, workload=select_1.
    #[arg(long, default_value_t = false)]
    smoke: bool,

    /// Suite: smoke|core|quick-baseline|baseline (overrides --workloads when set).
    #[arg(long, default_value = "")]
    suite: String,

    /// Comma-separated workload ids (empty = all, unless --suite set).
    #[arg(long, default_value = "")]
    workloads: String,

    /// Comma-separated transport ids (empty = all available).
    #[arg(long, default_value = "")]
    transports: String,

    #[arg(long)]
    json_out: Option<String>,

    #[arg(long)]
    md_out: Option<String>,
}

#[derive(Clone)]
struct BenchEnv {
    gateway: String,
    pg_host: String,
    pg_port: u16,
    pgbouncer_host: String,
    pgbouncer_port: u16,
    user: String,
    password: String,
    database: String,
    user_b: String,
    password_b: String,
    database_b: String,
    conn_uri: String,
    conn_uri_b: String,
    gateway_pid: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    DirectPostgres,
    DirectPostgresPrepared,
    PgBouncer,
    Http1Neon,
    Http2Neon,
    NativeV1,
    OfficialClient,
    WebsocketBridge,
}

impl Transport {
    fn id(self) -> &'static str {
        match self {
            Self::DirectPostgres => "direct_postgres",
            Self::DirectPostgresPrepared => "direct_postgres_prepared",
            Self::PgBouncer => "pgbouncer",
            Self::Http1Neon => "httpgres_http1_neon",
            Self::Http2Neon => "httpgres_http2_neon",
            Self::NativeV1 => "httpgres_native_v1",
            Self::OfficialClient => "httpgres_official_client",
            Self::WebsocketBridge => "httpgres_websocket_bridge",
        }
    }

    fn supports_batch(self) -> bool {
        matches!(
            self,
            Self::Http1Neon | Self::Http2Neon | Self::NativeV1 | Self::OfficialClient
        )
    }

    fn supports_expect_error(self) -> bool {
        matches!(
            self,
            Self::Http1Neon | Self::Http2Neon | Self::NativeV1 | Self::OfficialClient
        )
    }

    fn parse_list(s: &str) -> Result<Vec<Transport>> {
        if s.trim().is_empty() {
            return Ok(vec![
                Self::DirectPostgres,
                Self::DirectPostgresPrepared,
                Self::PgBouncer,
                Self::Http1Neon,
                Self::Http2Neon,
                Self::NativeV1,
                Self::OfficialClient,
                Self::WebsocketBridge,
            ]);
        }
        let mut out = Vec::new();
        for part in s.split(',') {
            let id = part.trim();
            let t = match id {
                "direct_postgres" => Self::DirectPostgres,
                "direct_postgres_prepared" | "prepared" => Self::DirectPostgresPrepared,
                "pgbouncer" => Self::PgBouncer,
                "httpgres_http1_neon" | "http1" | "neon" => Self::Http1Neon,
                "httpgres_http2_neon" | "http2" => Self::Http2Neon,
                "httpgres_native_v1" | "native_v1" => Self::NativeV1,
                "httpgres_official_client" | "official" => Self::OfficialClient,
                "httpgres_websocket_bridge" | "websocket" | "ws" => Self::WebsocketBridge,
                other => bail!("unknown transport id: {other}"),
            };
            out.push(t);
        }
        Ok(out)
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = Args::parse();
    if args.smoke {
        args.concurrency = "1".into();
        args.iterations = 20;
        if args.suite.is_empty() && args.workloads.is_empty() {
            args.suite = "smoke".into();
        }
    }

    let concurrencies: Vec<u32> = args
        .concurrency
        .split(',')
        .map(|s| s.trim().parse::<u32>())
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("parse --concurrency")?;

    let workloads = if !args.suite.is_empty() {
        suite_workloads(&args.suite)?
    } else {
        parse_workload_list(&args.workloads)?
    };

    let env = BenchEnv {
        gateway: args.gateway.trim_end_matches('/').to_string(),
        pg_host: args.pg_host.clone(),
        pg_port: args.pg_port,
        pgbouncer_host: args.pgbouncer_host.clone(),
        pgbouncer_port: args.pgbouncer_port,
        user: args.user.clone(),
        password: args.password.clone(),
        database: args.database.clone(),
        user_b: args.user_b.clone(),
        password_b: args.password_b.clone(),
        database_b: args.database_b.clone(),
        conn_uri: format!(
            "postgresql://{}:{}@{}:{}/{}",
            args.user, args.password, args.pg_host, args.pg_port, args.database
        ),
        conn_uri_b: format!(
            "postgresql://{}:{}@{}:{}/{}",
            args.user_b, args.password_b, args.pg_host, args.pg_port, args.database_b
        ),
        gateway_pid: discover_gateway_pid(&args.gateway),
    };

    setup_workloads(&env, &workloads).await?;

    let transports = Transport::parse_list(&args.transports)?;
    let mut results: Vec<RunResult> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();

    println!("HTTPgres bench");
    println!("  gateway={}", env.gateway);
    println!("  postgres={}:{}", env.pg_host, env.pg_port);
    println!("  pgbouncer={}:{}", env.pgbouncer_host, env.pgbouncer_port);
    println!("  gateway_pid={:?}", env.gateway_pid);
    println!("  iterations/worker(default)={}", args.iterations);
    println!("  duration_secs={}", args.duration_secs);
    println!("  concurrency={:?}", concurrencies);
    println!(
        "  workloads={}",
        workloads.iter().map(|w| w.id).collect::<Vec<_>>().join(",")
    );
    println!();

    for workload in &workloads {
        for transport in &transports {
            if workload.shape == RequestShape::Batch && !transport.supports_batch() {
                skipped.push(format!(
                    "{}@{}: batch not supported on {}",
                    workload.id,
                    "any",
                    transport.id()
                ));
                continue;
            }
            if workload.expect_error && !transport.supports_expect_error() {
                skipped.push(format!(
                    "{}: expect_error only on HTTP transports (skip {})",
                    workload.id,
                    transport.id()
                ));
                continue;
            }
            // pool_saturation only meaningful at high concurrency — still run requested levels.
            // WS bridge: single-query simple path only (no params/batch).
            if *transport == Transport::WebsocketBridge
                && (workload.shape == RequestShape::Batch
                    || workload.pg_param_count > 0
                    || workload.expect_error
                    || workload.id == "prep_cache_miss")
            {
                skipped.push(format!(
                    "{}: websocket bridge suite limited to simple queries",
                    workload.id
                ));
                continue;
            }

            let conc_list: Vec<u32> = if workload.id == "pool_saturation" {
                concurrencies.iter().copied().filter(|c| *c >= 32).collect()
            } else if workload.heavy {
                concurrencies.iter().copied().filter(|c| *c <= 32).collect()
            } else {
                concurrencies.clone()
            };
            let conc_list = if conc_list.is_empty() {
                vec![1]
            } else {
                conc_list
            };

            for &conc in &conc_list {
                let iters = workload.iterations_for(args.iterations);
                match run_one(
                    &env,
                    *transport,
                    workload,
                    conc,
                    iters,
                    args.duration_secs,
                )
                .await
                {
                    Ok(r) => {
                        print_result(&r);
                        results.push(r);
                    }
                    Err(e) => {
                        let msg = format!("{} / {}@{}: {e:#}", workload.id, transport.id(), conc);
                        if args.fail_fast {
                            return Err(e).with_context(|| {
                                format!("{} / {} @ concurrency {conc}", workload.id, transport.id())
                            });
                        }
                        eprintln!("SKIP {msg}");
                        skipped.push(msg);
                    }
                }
            }
        }
    }

    if let Some(path) = &args.json_out {
        let payload = serde_json::json!({
            "generated_at_utc": chrono_like_now(),
            "host": host_meta(),
            "config": {
                "gateway": env.gateway,
                "pg": format!("{}:{}", env.pg_host, env.pg_port),
                "pgbouncer": format!("{}:{}", env.pgbouncer_host, env.pgbouncer_port),
                "iterations_per_worker_default": args.iterations,
                "duration_secs": args.duration_secs,
                "concurrency": concurrencies,
                "suite": args.suite,
                "workloads": workloads.iter().map(|w| w.id).collect::<Vec<_>>(),
            },
            "results": results,
            "skipped": skipped,
        });
        std::fs::write(path, serde_json::to_string_pretty(&payload)?)
            .with_context(|| format!("write {path}"))?;
        println!("wrote JSON {}", path);
    }

    if let Some(path) = &args.md_out {
        let md = render_markdown(
            &results,
            &skipped,
            &env,
            args.iterations,
            args.duration_secs,
            &concurrencies,
        );
        std::fs::write(path, md).with_context(|| format!("write {path}"))?;
        println!("wrote Markdown {}", path);
    }

    Ok(())
}

async fn setup_workloads(env: &BenchEnv, workloads: &[Workload]) -> Result<()> {
    let mut setups: Vec<&str> = Vec::new();
    for w in workloads {
        if let Some(sql) = w.setup_sql {
            if !setups.contains(&sql) {
                setups.push(sql);
            }
        }
    }
    if setups.is_empty() {
        return Ok(());
    }
    let conn_str = format!(
        "host={} port={} user={} password={} dbname={} connect_timeout=5 sslmode=disable",
        env.pg_host, env.pg_port, env.user, env.password, env.database
    );
    let (client, connection) = tokio_postgres::connect(&conn_str, NoTls).await?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    for sql in setups {
        client
            .batch_execute(sql)
            .await
            .with_context(|| format!("setup SQL failed: {sql}"))?;
    }
    // Mirror table on db_b for multi_cred write paths if needed later.
    Ok(())
}

fn chrono_like_now() -> String {
    use std::time::SystemTime;
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

fn host_meta() -> serde_json::Value {
    serde_json::json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
    })
}

fn print_result(r: &RunResult) {
    let pct = r
        .sample_completion_pct
        .map(|p| format!("{p:.0}%"))
        .unwrap_or_else(|| "-".into());
    println!(
        "{:<28} {:<22} c={:<4} p50={:>7}µs p95={:>7}µs p99={:>7}µs p999={:>7}µs qps={:>8.1} ok={}/{}/{} fail={} samp%={} err={}",
        r.transport,
        r.workload,
        r.concurrency,
        r.warm.p50_us,
        r.warm.p95_us,
        r.warm.p99_us,
        r.warm.p999_us,
        r.qps,
        r.success,
        r.completed,
        r.attempted,
        r.failed,
        pct,
        r.errors,
    );
    if r.failed > 0 {
        if let Some(n) = r.notes.iter().find(|n| {
            n.starts_with("client:")
                || n.starts_with("gateway:")
                || n.starts_with("worker setup")
                || n.starts_with("pg:")
        }) {
            println!("    note: {n}");
        }
    }
}

fn measurement_deadline(duration_secs: u64) -> Option<Instant> {
    if duration_secs > 0 {
        Some(Instant::now() + Duration::from_secs(duration_secs))
    } else {
        None
    }
}

fn should_continue(deadline: Option<Instant>, iter: u32, iterations: u32) -> bool {
    if let Some(d) = deadline {
        Instant::now() < d
    } else {
        iter < iterations
    }
}

async fn run_one(
    env: &BenchEnv,
    transport: Transport,
    workload: &Workload,
    concurrency: u32,
    iterations: u32,
    duration_secs: u64,
) -> Result<RunResult> {
    let before = sample_gateway(env.gateway_pid);
    let mut result = match transport {
        Transport::DirectPostgres => {
            run_pg(
                env,
                env.pg_host.as_str(),
                env.pg_port,
                transport,
                workload,
                concurrency,
                iterations,
                duration_secs,
                false,
            )
            .await
        }
        Transport::DirectPostgresPrepared => {
            run_pg(
                env,
                env.pg_host.as_str(),
                env.pg_port,
                transport,
                workload,
                concurrency,
                iterations,
                duration_secs,
                true,
            )
            .await
        }
        Transport::PgBouncer => {
            if env.pgbouncer_port == 0 || env.pgbouncer_host.is_empty() {
                bail!("pgbouncer disabled");
            }
            run_pg(
                env,
                env.pgbouncer_host.as_str(),
                env.pgbouncer_port,
                transport,
                workload,
                concurrency,
                iterations,
                duration_secs,
                false,
            )
            .await
        }
        Transport::Http1Neon => {
            run_http(
                env,
                false,
                transport,
                workload,
                concurrency,
                iterations,
                duration_secs,
            )
            .await
        }
        Transport::Http2Neon => {
            run_http(
                env,
                true,
                transport,
                workload,
                concurrency,
                iterations,
                duration_secs,
            )
            .await
        }
        Transport::NativeV1 => {
            run_native_v1(
                env,
                transport,
                workload,
                concurrency,
                iterations,
                duration_secs,
            )
            .await
        }
        Transport::OfficialClient => {
            run_official_client(
                env,
                transport,
                workload,
                concurrency,
                iterations,
                duration_secs,
            )
            .await
        }
        Transport::WebsocketBridge => {
            run_websocket_bridge(
                env,
                transport,
                workload,
                concurrency,
                iterations,
                duration_secs,
            )
            .await
        }
    }?;
    let after = sample_gateway(env.gateway_pid);
    result.resources = merge_delta(before, after, result.warm.samples);
    Ok(result)
}

fn identity_for<'a>(
    env: &'a BenchEnv,
    workload: &Workload,
) -> (&'a str, &'a str, &'a str, &'a str) {
    if workload.alternate_identity {
        (
            env.user_b.as_str(),
            env.password_b.as_str(),
            env.database_b.as_str(),
            env.conn_uri_b.as_str(),
        )
    } else {
        (
            env.user.as_str(),
            env.password.as_str(),
            env.database.as_str(),
            env.conn_uri.as_str(),
        )
    }
}

fn rewrite_cache_miss(sql: &str, n: u64) -> String {
    if sql.contains("__CACHE_MISS__") {
        sql.replace("__CACHE_MISS__", &format!("miss-{n}"))
    } else {
        sql.to_string()
    }
}

fn rewrite_body_cache_miss(body: &serde_json::Value, n: u64) -> serde_json::Value {
    let mut body = body.clone();
    if let Some(q) = body
        .get_mut("query")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
    {
        body["query"] = serde_json::Value::String(rewrite_cache_miss(&q, n));
    }
    body
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
async fn run_pg(
    env: &BenchEnv,
    host: &str,
    port: u16,
    transport: Transport,
    workload: &Workload,
    concurrency: u32,
    iterations: u32,
    duration_secs: u64,
    prepared: bool,
) -> Result<RunResult> {
    let (user, password, database, _) = identity_for(env, workload);
    let sql = workload
        .pg_sql
        .ok_or_else(|| anyhow::anyhow!("workload {} has no pg_sql", workload.id))?;
    let conn_str = format!(
        "host={host} port={port} user={user} password={password} dbname={database} connect_timeout=5 sslmode=disable"
    );

    let init_start = Instant::now();
    let (probe, connection) = tokio_postgres::connect(&conn_str, NoTls)
        .await
        .with_context(|| format!("connect {host}:{port}"))?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let init_us = init_start.elapsed().as_micros() as u64;

    let first_start = Instant::now();
    let first_sql = rewrite_cache_miss(sql, 0);
    if prepared {
        let stmt = probe.prepare(&first_sql).await?;
        exec_pg_once(
            &probe,
            Some(&stmt),
            &first_sql,
            workload.pg_param_count,
            &workload.body,
        )
        .await?;
    } else {
        exec_pg_once(
            &probe,
            None,
            &first_sql,
            workload.pg_param_count,
            &workload.body,
        )
        .await?;
    }
    let first_us = first_start.elapsed().as_micros() as u64;
    drop(probe);

    let wall = Instant::now();
    let sem = Arc::new(Semaphore::new(concurrency as usize));
    let mut handles = Vec::new();
    let counter = Arc::new(AtomicU64::new(1));
    let deadline = measurement_deadline(duration_secs);

    for _ in 0..concurrency {
        let permit = sem.clone().acquire_owned().await?;
        let conn_str = conn_str.clone();
        let sql = sql.to_string();
        let param_count = workload.pg_param_count;
        let body = workload.body.clone();
        let counter = Arc::clone(&counter);
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let (client, connection) = match tokio_postgres::connect(&conn_str, NoTls).await {
                Ok(v) => v,
                Err(e) => return Err(format!("pg: connect {e}")),
            };
            tokio::spawn(async move {
                let _ = connection.await;
            });

            let warm_sql = rewrite_cache_miss(&sql, 0);
            if prepared {
                let stmt = match client.prepare(&warm_sql).await {
                    Ok(s) => s,
                    Err(e) => return Err(format!("pg: prepare warmup {e}")),
                };
                if let Err(e) =
                    exec_pg_once(&client, Some(&stmt), &warm_sql, param_count, &body).await
                {
                    return Err(format!("pg: warmup {e:#}"));
                }
            } else if let Err(e) =
                exec_pg_once(&client, None, &warm_sql, param_count, &body).await
            {
                return Err(format!("pg: warmup {e:#}"));
            }

            let mut outcome = WorkerOutcome::default();
            let mut stmt = if prepared && !sql.contains("__CACHE_MISS__") {
                match client.prepare(&sql).await {
                    Ok(s) => Some(s),
                    Err(e) => {
                        outcome.push_failure(format!("pg: prepare {e}"));
                        None
                    }
                }
            } else {
                None
            };

            let mut iter = 0u32;
            while should_continue(deadline, iter, iterations) {
                iter = iter.saturating_add(1);
                let n = counter.fetch_add(1, Ordering::Relaxed);
                let q = rewrite_cache_miss(&sql, n);
                if prepared && sql.contains("__CACHE_MISS__") {
                    match client.prepare(&q).await {
                        Ok(s) => stmt = Some(s),
                        Err(e) => {
                            outcome.push_failure(format!("pg: prepare miss {e}"));
                            continue;
                        }
                    }
                }
                let t0 = Instant::now();
                match exec_pg_once(&client, stmt.as_ref(), &q, param_count, &body).await {
                    Ok(()) => outcome.push_success(t0.elapsed().as_nanos() as u64),
                    Err(e) => outcome.push_failure(format!("pg: query {e:#}")),
                }
            }
            Ok(outcome)
        }));
    }

    let mut workers = Vec::with_capacity(handles.len());
    for h in handles {
        match h.await {
            Ok(Ok(o)) => workers.push(Ok(o)),
            Ok(Err(e)) => workers.push(Err(e)),
            Err(e) => workers.push(Err(format!("join: {e}"))),
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    Ok(aggregate(AggregateInput {
        transport: transport.id(),
        workload: workload.id,
        concurrency,
        iterations_per_worker: iterations,
        duration_secs,
        init_time_us: Some(init_us),
        first_query_us: Some(first_us),
        wall_secs,
        expect_error: workload.expect_error,
        resources: sample_gateway(env.gateway_pid),
        base_notes: vec![format!(
            "libpq/tokio-postgres via {host}:{port} prepared={prepared}"
        )],
        workers,
    }))
}

#[derive(Debug)]
enum OwnedParam {
    Null,
    Bool(bool),
    I32(i32),
    I64(i64),
    F64(f64),
    Text(String),
}

impl OwnedParam {
    fn from_json(v: &serde_json::Value) -> Self {
        match v {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(b) => Self::Bool(*b),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    if i >= i32::MIN as i64 && i <= i32::MAX as i64 {
                        Self::I32(i as i32)
                    } else {
                        Self::I64(i)
                    }
                } else if let Some(f) = n.as_f64() {
                    Self::F64(f)
                } else {
                    Self::Text(n.to_string())
                }
            }
            serde_json::Value::String(s) => Self::Text(s.clone()),
            other => Self::Text(other.to_string()),
        }
    }
}

impl ToSql for OwnedParam {
    fn to_sql(
        &self,
        ty: &tokio_postgres::types::Type,
        out: &mut bytes::BytesMut,
    ) -> std::result::Result<tokio_postgres::types::IsNull, Box<dyn std::error::Error + Sync + Send>>
    {
        match self {
            Self::Null => Ok(tokio_postgres::types::IsNull::Yes),
            Self::Bool(v) => v.to_sql(ty, out),
            Self::I32(v) => v.to_sql(ty, out),
            Self::I64(v) => v.to_sql(ty, out),
            Self::F64(v) => v.to_sql(ty, out),
            Self::Text(v) => v.to_sql(ty, out),
        }
    }

    fn accepts(ty: &tokio_postgres::types::Type) -> bool {
        matches!(
            *ty,
            tokio_postgres::types::Type::BOOL
                | tokio_postgres::types::Type::INT2
                | tokio_postgres::types::Type::INT4
                | tokio_postgres::types::Type::INT8
                | tokio_postgres::types::Type::FLOAT4
                | tokio_postgres::types::Type::FLOAT8
                | tokio_postgres::types::Type::TEXT
                | tokio_postgres::types::Type::VARCHAR
                | tokio_postgres::types::Type::BPCHAR
                | tokio_postgres::types::Type::NAME
                | tokio_postgres::types::Type::UNKNOWN
        ) || <String as ToSql>::accepts(ty)
    }

    tokio_postgres::types::to_sql_checked!();
}

async fn exec_pg_once(
    client: &tokio_postgres::Client,
    stmt: Option<&tokio_postgres::Statement>,
    sql: &str,
    param_count: usize,
    body: &serde_json::Value,
) -> Result<()> {
    let params = body_params(body, param_count);
    let refs: Vec<&(dyn ToSql + Sync)> = params.iter().map(|p| p as &(dyn ToSql + Sync)).collect();
    if let Some(stmt) = stmt {
        let _ = client.query(stmt, &refs).await?;
    } else {
        let _ = client.query(sql, &refs).await?;
    }
    Ok(())
}

fn body_params(body: &serde_json::Value, count: usize) -> Vec<OwnedParam> {
    let Some(arr) = body.get("params").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter().take(count).map(OwnedParam::from_json).collect()
}

async fn run_http(
    env: &BenchEnv,
    http2: bool,
    transport: Transport,
    workload: &Workload,
    concurrency: u32,
    iterations: u32,
    duration_secs: u64,
) -> Result<RunResult> {
    let (_, _, _, conn_uri) = identity_for(env, workload);
    let mut builder = reqwest::Client::builder().pool_max_idle_per_host(concurrency as usize);
    if http2 {
        builder = builder.http2_prior_knowledge();
    } else {
        builder = builder.http1_only();
    }
    let client = builder.build()?;
    let url = format!("{}/sql", env.gateway);
    let body = workload.neon_body().clone();
    let cache_miss = workload.id == "prep_cache_miss";

    let init_us = 0u64;
    let first_body = if cache_miss {
        rewrite_body_cache_miss(&body, 0)
    } else {
        body.clone()
    };
    let first_start = Instant::now();
    let res = client
        .post(&url)
        .header("Neon-Connection-String", conn_uri)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&first_body)
        .send()
        .await
        .context("first HTTP query")?;
    let first_ok = res.status().is_success();
    let _ = res.bytes().await?;
    let first_us = first_start.elapsed().as_micros() as u64;
    if workload.expect_error {
        if first_ok {
            bail!(
                "expected error for {} but first request succeeded",
                workload.id
            );
        }
    } else if !first_ok {
        bail!("first HTTP failed for {}", workload.id);
    }

    let notes = vec![if http2 {
        "reqwest http2_prior_knowledge → POST /sql".into()
    } else {
        "reqwest http1_only → POST /sql (Neon-compatible)".into()
    }];

    let wall = Instant::now();
    let sem = Arc::new(Semaphore::new(concurrency as usize));
    let mut handles = Vec::new();
    let client = Arc::new(client);
    let url = Arc::new(url);
    let conn_uri = Arc::new(conn_uri.to_string());
    let body = Arc::new(body);
    let expect_error = workload.expect_error;
    let counter = Arc::new(AtomicU64::new(1));
    let deadline = measurement_deadline(duration_secs);

    for _ in 0..concurrency {
        let permit = sem.clone().acquire_owned().await?;
        let client = Arc::clone(&client);
        let url = Arc::clone(&url);
        let conn_uri = Arc::clone(&conn_uri);
        let body = Arc::clone(&body);
        let counter = Arc::clone(&counter);
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let warm_body = if cache_miss {
                rewrite_body_cache_miss(body.as_ref(), 0)
            } else {
                body.as_ref().clone()
            };
            let warm = match client
                .post(url.as_str())
                .header("Neon-Connection-String", conn_uri.as_str())
                .header("Neon-Raw-Text-Output", "true")
                .header("Neon-Array-Mode", "true")
                .json(&warm_body)
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => return Err(classify_http_err(&e)),
            };
            let warm_ok = warm.status().is_success();
            let warm_code = warm.status().as_u16();
            if let Err(e) = warm.bytes().await {
                return Err(classify_http_err(&e));
            }
            if expect_error {
                if warm_ok {
                    return Err("warmup unexpectedly succeeded".into());
                }
            } else if !warm_ok {
                return Err(classify_status(warm_code));
            }

            let mut outcome = WorkerOutcome::default();
            let mut iter = 0u32;
            while should_continue(deadline, iter, iterations) {
                iter = iter.saturating_add(1);
                let n = counter.fetch_add(1, Ordering::Relaxed);
                let req_body = if cache_miss {
                    rewrite_body_cache_miss(body.as_ref(), n)
                } else {
                    body.as_ref().clone()
                };
                let t0 = Instant::now();
                let res = match client
                    .post(url.as_str())
                    .header("Neon-Connection-String", conn_uri.as_str())
                    .header("Neon-Raw-Text-Output", "true")
                    .header("Neon-Array-Mode", "true")
                    .json(&req_body)
                    .send()
                    .await
                {
                    Ok(r) => r,
                    Err(e) => {
                        outcome.push_failure(classify_http_err(&e));
                        continue;
                    }
                };
                let code = res.status().as_u16();
                let ok = res.status().is_success();
                if let Err(e) = res.bytes().await {
                    outcome.push_failure(classify_http_err(&e));
                    continue;
                }
                let latency = t0.elapsed().as_nanos() as u64;
                if expect_error {
                    if ok {
                        outcome.push_failure("expected error");
                    } else {
                        outcome.push_success(latency);
                    }
                } else if ok {
                    outcome.push_success(latency);
                } else {
                    outcome.push_failure(classify_status(code));
                }
            }
            Ok(outcome)
        }));
    }

    let mut workers = Vec::with_capacity(handles.len());
    for h in handles {
        match h.await {
            Ok(Ok(o)) => workers.push(Ok(o)),
            Ok(Err(e)) => workers.push(Err(e)),
            Err(e) => workers.push(Err(format!("join: {e}"))),
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    Ok(aggregate(AggregateInput {
        transport: transport.id(),
        workload: workload.id,
        concurrency,
        iterations_per_worker: iterations,
        duration_secs,
        init_time_us: Some(init_us),
        first_query_us: Some(first_us),
        wall_secs,
        expect_error: workload.expect_error,
        resources: sample_gateway(env.gateway_pid),
        base_notes: notes,
        workers,
    }))
}

async fn run_native_v1(
    env: &BenchEnv,
    transport: Transport,
    workload: &Workload,
    concurrency: u32,
    iterations: u32,
    duration_secs: u64,
) -> Result<RunResult> {
    let (user, password, database, _) = identity_for(env, workload);
    let client = reqwest::Client::builder()
        .http1_only()
        .pool_max_idle_per_host(concurrency as usize)
        .build()?;
    let url = format!("{}/v1/query", env.gateway);
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
    let auth = format!("Basic {basic}");
    let body = workload.neon_body().clone();
    let cache_miss = workload.id == "prep_cache_miss";

    let first_body = if cache_miss {
        rewrite_body_cache_miss(&body, 0)
    } else {
        body.clone()
    };
    let first_start = Instant::now();
    let res = client
        .post(&url)
        .header("Authorization", &auth)
        .header("X-HTTPgres-Database", database)
        .json(&first_body)
        .send()
        .await
        .context("native /v1/query")?;
    let first_ok = res.status().is_success();
    let _ = res.bytes().await?;
    let first_us = first_start.elapsed().as_micros() as u64;
    if workload.expect_error {
        if first_ok {
            bail!("expected native error for {}", workload.id);
        }
    } else if !first_ok {
        bail!("native first failed for {}", workload.id);
    }

    let wall = Instant::now();
    let sem = Arc::new(Semaphore::new(concurrency as usize));
    let mut handles = Vec::new();
    let client = Arc::new(client);
    let url = Arc::new(url);
    let auth = Arc::new(auth);
    let db = Arc::new(database.to_string());
    let body = Arc::new(body);
    let expect_error = workload.expect_error;
    let counter = Arc::new(AtomicU64::new(1));
    let deadline = measurement_deadline(duration_secs);
    let notes = vec!["POST /v1/query with Basic auth".into()];

    for _ in 0..concurrency {
        let permit = sem.clone().acquire_owned().await?;
        let client = Arc::clone(&client);
        let url = Arc::clone(&url);
        let auth = Arc::clone(&auth);
        let db = Arc::clone(&db);
        let body = Arc::clone(&body);
        let counter = Arc::clone(&counter);
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let warm_body = if cache_miss {
                rewrite_body_cache_miss(body.as_ref(), 0)
            } else {
                body.as_ref().clone()
            };
            let warm = match client
                .post(url.as_str())
                .header("Authorization", auth.as_str())
                .header("X-HTTPgres-Database", db.as_str())
                .json(&warm_body)
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => return Err(classify_http_err(&e)),
            };
            let warm_ok = warm.status().is_success();
            let warm_code = warm.status().as_u16();
            if let Err(e) = warm.bytes().await {
                return Err(classify_http_err(&e));
            }
            if expect_error {
                if warm_ok {
                    return Err("warmup unexpectedly succeeded".into());
                }
            } else if !warm_ok {
                return Err(classify_status(warm_code));
            }
            let mut outcome = WorkerOutcome::default();
            let mut iter = 0u32;
            while should_continue(deadline, iter, iterations) {
                iter = iter.saturating_add(1);
                let n = counter.fetch_add(1, Ordering::Relaxed);
                let req_body = if cache_miss {
                    rewrite_body_cache_miss(body.as_ref(), n)
                } else {
                    body.as_ref().clone()
                };
                let t0 = Instant::now();
                let res = match client
                    .post(url.as_str())
                    .header("Authorization", auth.as_str())
                    .header("X-HTTPgres-Database", db.as_str())
                    .json(&req_body)
                    .send()
                    .await
                {
                    Ok(r) => r,
                    Err(e) => {
                        outcome.push_failure(classify_http_err(&e));
                        continue;
                    }
                };
                let code = res.status().as_u16();
                let ok = res.status().is_success();
                if let Err(e) = res.bytes().await {
                    outcome.push_failure(classify_http_err(&e));
                    continue;
                }
                let latency = t0.elapsed().as_nanos() as u64;
                if expect_error {
                    if ok {
                        outcome.push_failure("expected error");
                    } else {
                        outcome.push_success(latency);
                    }
                } else if ok {
                    outcome.push_success(latency);
                } else {
                    outcome.push_failure(classify_status(code));
                }
            }
            Ok(outcome)
        }));
    }

    let mut workers = Vec::with_capacity(handles.len());
    for h in handles {
        match h.await {
            Ok(Ok(o)) => workers.push(Ok(o)),
            Ok(Err(e)) => workers.push(Err(e)),
            Err(e) => workers.push(Err(format!("join: {e}"))),
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    Ok(aggregate(AggregateInput {
        transport: transport.id(),
        workload: workload.id,
        concurrency,
        iterations_per_worker: iterations,
        duration_secs,
        init_time_us: Some(0),
        first_query_us: Some(first_us),
        wall_secs,
        expect_error: workload.expect_error,
        resources: sample_gateway(env.gateway_pid),
        base_notes: notes,
        workers,
    }))
}

async fn run_official_client(
    env: &BenchEnv,
    transport: Transport,
    workload: &Workload,
    concurrency: u32,
    iterations: u32,
    duration_secs: u64,
) -> Result<RunResult> {
    if workload.shape == RequestShape::Batch {
        return run_official_batch(env, transport, workload, concurrency, iterations, duration_secs)
            .await;
    }
    if workload.expect_error {
        return run_http(
            env,
            false,
            transport,
            workload,
            concurrency,
            iterations,
            duration_secs,
        )
        .await;
    }

    let (_, _, _, conn_uri) = identity_for(env, workload);
    let init_start = Instant::now();
    let client = httpgres_client::Client::builder(conn_uri.to_string())
        .endpoint(&env.gateway)
        .build()
        .await
        .context("official client build")?;
    let init_us = init_start.elapsed().as_micros() as u64;

    let sql = workload
        .body
        .get("query")
        .and_then(|v| v.as_str())
        .unwrap_or("SELECT 1");
    let params = workload
        .body
        .get("params")
        .cloned()
        .unwrap_or(json_empty_arr());
    let param_slice = params.as_array().cloned().unwrap_or_default();

    let first_start = Instant::now();
    let _ = client
        .query(sql, &param_slice)
        .await
        .context("official first query")?;
    let first_us = first_start.elapsed().as_micros() as u64;

    let wall = Instant::now();
    let sem = Arc::new(Semaphore::new(concurrency as usize));
    let mut handles = Vec::new();
    let gateway = env.gateway.clone();
    let conn_uri = conn_uri.to_string();
    let sql = sql.to_string();
    let cache_miss = workload.id == "prep_cache_miss";
    let counter = Arc::new(AtomicU64::new(1));
    let deadline = measurement_deadline(duration_secs);

    for _ in 0..concurrency {
        let permit = sem.clone().acquire_owned().await?;
        let gateway = gateway.clone();
        let conn_uri = conn_uri.clone();
        let sql = sql.clone();
        let param_slice = param_slice.clone();
        let counter = Arc::clone(&counter);
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let client = match httpgres_client::Client::builder(conn_uri)
                .endpoint(gateway)
                .build()
                .await
            {
                Ok(c) => c,
                Err(e) => return Err(format!("client: build {e:#}")),
            };
            if let Err(e) = client.query(&sql, &param_slice).await {
                return Err(format!("client: warmup {e:#}"));
            }
            let mut outcome = WorkerOutcome::default();
            let mut iter = 0u32;
            while should_continue(deadline, iter, iterations) {
                iter = iter.saturating_add(1);
                let n = counter.fetch_add(1, Ordering::Relaxed);
                let q = rewrite_cache_miss(&sql, n);
                let t0 = Instant::now();
                match client
                    .query(if cache_miss { &q } else { &sql }, &param_slice)
                    .await
                {
                    Ok(_) => outcome.push_success(t0.elapsed().as_nanos() as u64),
                    Err(e) => outcome.push_failure(format!("client: query {e:#}")),
                }
            }
            Ok(outcome)
        }));
    }

    let mut workers = Vec::with_capacity(handles.len());
    for h in handles {
        match h.await {
            Ok(Ok(o)) => workers.push(Ok(o)),
            Ok(Err(e)) => workers.push(Err(e)),
            Err(e) => workers.push(Err(format!("join: {e}"))),
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    Ok(aggregate(AggregateInput {
        transport: transport.id(),
        workload: workload.id,
        concurrency,
        iterations_per_worker: iterations,
        duration_secs,
        init_time_us: Some(init_us),
        first_query_us: Some(first_us),
        wall_secs,
        expect_error: false,
        resources: sample_gateway(env.gateway_pid),
        base_notes: vec!["httpgres-client crate → Neon-compatible POST /sql".into()],
        workers,
    }))
}

async fn run_official_batch(
    env: &BenchEnv,
    transport: Transport,
    workload: &Workload,
    concurrency: u32,
    iterations: u32,
    duration_secs: u64,
) -> Result<RunResult> {
    let mut r = run_http(
        env,
        false,
        Transport::Http1Neon,
        workload,
        concurrency,
        iterations,
        duration_secs,
    )
    .await?;
    r.transport = transport.id().into();
    r.notes.insert(
        0,
        "batch via Neon POST /sql (official client batch parity path)".into(),
    );
    Ok(r)
}

fn json_empty_arr() -> serde_json::Value {
    serde_json::json!([])
}

async fn run_websocket_bridge(
    env: &BenchEnv,
    transport: Transport,
    workload: &Workload,
    concurrency: u32,
    iterations: u32,
    duration_secs: u64,
) -> Result<RunResult> {
    let (user, password, database, _) = identity_for(env, workload);
    let sql = workload
        .pg_sql
        .ok_or_else(|| anyhow::anyhow!("ws workload needs pg_sql"))?;

    let base = url::Url::parse(&env.gateway).context("parse gateway URL")?;
    let host = base.host_str().unwrap_or("127.0.0.1");
    let port = base.port_or_known_default().unwrap_or(80);
    let ws_endpoint = format!("ws://{host}:{port}/v2");

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let bridge_addr = listener.local_addr()?;
    let bridge = Bridge::new(BridgeConfig {
        listen_addr: bridge_addr,
        endpoint: ws_endpoint,
        max_sessions: (concurrency as usize).saturating_mul(2).max(8),
        idle_timeout: Duration::from_secs(60),
        connect_timeout: Duration::from_secs(5),
    })?;
    tokio::spawn(async move {
        let _ = bridge.run_on(listener).await;
    });
    tokio::time::sleep(Duration::from_millis(50)).await;

    let conn_str = format!(
        "host={} port={} user={user} password={password} dbname={database} connect_timeout=5 sslmode=disable",
        bridge_addr.ip(),
        bridge_addr.port(),
    );

    let init_start = Instant::now();
    let (probe, connection) = tokio_postgres::connect(&conn_str, NoTls).await?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let init_us = init_start.elapsed().as_micros() as u64;
    let first_start = Instant::now();
    let _ = probe.simple_query(sql).await?;
    let first_us = first_start.elapsed().as_micros() as u64;
    drop(probe);

    let wall = Instant::now();
    let sem = Arc::new(Semaphore::new(concurrency as usize));
    let mut handles = Vec::new();
    let deadline = measurement_deadline(duration_secs);
    for _ in 0..concurrency {
        let permit = sem.clone().acquire_owned().await?;
        let conn_str = conn_str.clone();
        let sql = sql.to_string();
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let (client, connection) = match tokio_postgres::connect(&conn_str, NoTls).await {
                Ok(v) => v,
                Err(e) => return Err(format!("pg: ws connect {e}")),
            };
            tokio::spawn(async move {
                let _ = connection.await;
            });
            if let Err(e) = client.simple_query(&sql).await {
                return Err(format!("pg: ws warmup {e}"));
            }
            let mut outcome = WorkerOutcome::default();
            let mut iter = 0u32;
            while should_continue(deadline, iter, iterations) {
                iter = iter.saturating_add(1);
                let t0 = Instant::now();
                match client.simple_query(&sql).await {
                    Ok(_) => outcome.push_success(t0.elapsed().as_nanos() as u64),
                    Err(e) => outcome.push_failure(format!("pg: ws query {e}")),
                }
            }
            Ok(outcome)
        }));
    }

    let mut workers = Vec::with_capacity(handles.len());
    for h in handles {
        match h.await {
            Ok(Ok(o)) => workers.push(Ok(o)),
            Ok(Err(e)) => workers.push(Err(e)),
            Err(e) => workers.push(Err(format!("join: {e}"))),
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    Ok(aggregate(AggregateInput {
        transport: transport.id(),
        workload: workload.id,
        concurrency,
        iterations_per_worker: iterations,
        duration_secs,
        init_time_us: Some(init_us),
        first_query_us: Some(first_us),
        wall_secs,
        expect_error: false,
        resources: sample_gateway(env.gateway_pid),
        base_notes: vec!["tokio-postgres simple_query via local TCP bridge → WS /v2".into()],
        workers,
    }))
}

fn render_markdown(
    results: &[RunResult],
    skipped: &[String],
    env: &BenchEnv,
    iterations: u32,
    duration_secs: u64,
    concurrencies: &[u32],
) -> String {
    let mut md = String::new();
    md.push_str("# HTTPgres performance results\n\n");
    md.push_str("**Real measurements only — never fabricated.**\n\n");
    md.push_str(&format!("- Gateway: `{}`\n", env.gateway));
    md.push_str(&format!("- Postgres: `{}:{}`\n", env.pg_host, env.pg_port));
    md.push_str(&format!(
        "- PgBouncer: `{}:{}`\n",
        env.pgbouncer_host, env.pgbouncer_port
    ));
    md.push_str(&format!("- Default iterations/worker: `{iterations}`\n"));
    md.push_str(&format!("- Duration secs (0=iteration mode): `{duration_secs}`\n"));
    md.push_str(&format!("- Concurrency: `{concurrencies:?}`\n"));
    md.push_str(&format!("- Generated (unix): `{}`\n\n", chrono_like_now()));
    md.push_str("| Transport | Workload | Conc | p50 µs | p95 µs | p99 µs | p99.9 µs | QPS | Attempted | Success | Failed | Samp% | Sustained c | RSS kB |\n");
    md.push_str("|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for r in results {
        let rss = r
            .resources
            .as_ref()
            .and_then(|x| x.peak_rss_kb.or(x.gateway_rss_kb))
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into());
        let samp = r
            .sample_completion_pct
            .map(|p| format!("{p:.1}"))
            .unwrap_or_else(|| "-".into());
        let sust = r
            .sustained_concurrency
            .map(|c| format!("{c:.1}"))
            .unwrap_or_else(|| "-".into());
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {:.1} | {} | {} | {} | {} | {} | {} |\n",
            r.transport,
            r.workload,
            r.concurrency,
            r.warm.p50_us,
            r.warm.p95_us,
            r.warm.p99_us,
            r.warm.p999_us,
            r.qps,
            r.attempted,
            r.success,
            r.failed,
            samp,
            sust,
            rss,
        ));
    }
    if !skipped.is_empty() {
        md.push_str("\n## Skipped\n\n");
        for s in skipped {
            md.push_str(&format!("- `{s}`\n"));
        }
    }
    md.push_str("\n## Honesty notes\n\n");
    md.push_str("- Workers stay alive after request failures; `failed` is request-level.\n");
    md.push_str("- QPS uses `success / wall_secs` only.\n");
    md.push_str("- Rows with `Samp%` ≪ 100% (iteration mode) or high `failed` are incomplete loads — do not treat as saturated capacity.\n");
    md
}
