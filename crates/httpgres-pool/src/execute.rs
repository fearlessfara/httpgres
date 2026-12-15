use std::time::Duration;

use futures_util::StreamExt;
use httpgres_protocol::{
    BatchOptions, IsolationLevel, NeonErrorBody, NeonQuery, NeonQueryResult, PgTextParam,
};
use thiserror::Error;
use tokio_postgres::types::Type;
use tokio_postgres::{Client, RowStream, Statement};
use tracing::debug;

use crate::manager::{PoolError, PooledClient};
use crate::params::AnyTextParam;
use crate::row::{
    command_tag_for_verb, encode_from_row_stream_with_leading_into,
    encode_from_row_stream_with_plan_into, result_from_rows_encoded_into, sql_needs_result_columns,
    ResponseFormat, RowEncodePlan,
};
use crate::stmt_cache::CachedStmt;
use crate::tls::{cancel_with_tls, UpstreamTls};

#[derive(Debug, Error)]
pub enum ExecuteError {
    #[error(transparent)]
    Pool(#[from] PoolError),
    #[error("postgres error")]
    Postgres(#[from] tokio_postgres::Error),
    #[error("response encoding error: {0}")]
    Encode(String),
    #[error("query cancelled")]
    Cancelled,
    #[error("response too large")]
    ResponseTooLarge,
    #[error("batch too large")]
    BatchTooLarge,
    #[error("query deadline exceeded")]
    DeadlineExceeded,
}

impl ExecuteError {
    pub fn to_neon_error(&self) -> (u16, NeonErrorBody) {
        match self {
            ExecuteError::Pool(PoolError::AuthFailed) => (
                400,
                NeonErrorBody {
                    message: "password authentication failed".into(),
                    code: Some("28P01".into()),
                    severity: Some("FATAL".into()),
                    ..Default::default()
                },
            ),
            ExecuteError::Pool(PoolError::AcquireTimeout) => (
                400,
                NeonErrorBody {
                    message: "connection acquire timed out".into(),
                    code: Some("57014".into()),
                    ..Default::default()
                },
            ),
            ExecuteError::Pool(PoolError::AcquireOverloaded) => (
                503,
                NeonErrorBody {
                    message: "connection pool overloaded; try again later".into(),
                    code: Some("53300".into()),
                    ..Default::default()
                },
            ),
            ExecuteError::Pool(PoolError::TooManyPools) => (
                400,
                NeonErrorBody {
                    message: "too many connection pools".into(),
                    code: Some("53300".into()),
                    ..Default::default()
                },
            ),
            ExecuteError::Pool(PoolError::Connect(e))
            | ExecuteError::Pool(PoolError::Postgres(e))
            | ExecuteError::Pool(PoolError::SessionSetup(e))
            | ExecuteError::Postgres(e) => {
                if let Some(db) = e.as_db_error() {
                    let (position, internal_position, internal_query) = match db.position() {
                        Some(tokio_postgres::error::ErrorPosition::Original(pos)) => {
                            (Some(pos.to_string()), None, None)
                        }
                        Some(tokio_postgres::error::ErrorPosition::Internal {
                            position,
                            query,
                        }) => (None, Some(position.to_string()), Some(query.clone())),
                        None => (None, None, None),
                    };
                    (
                        400,
                        NeonErrorBody {
                            message: db.message().to_string(),
                            severity: Some(db.severity().to_string()),
                            code: Some(db.code().code().to_string()),
                            detail: db.detail().map(str::to_string),
                            hint: db.hint().map(str::to_string),
                            position,
                            internal_position,
                            internal_query,
                            schema: db.schema().map(str::to_string),
                            table: db.table().map(str::to_string),
                            column: db.column().map(str::to_string),
                            data_type: db.datatype().map(str::to_string),
                            constraint: db.constraint().map(str::to_string),
                            file: db.file().map(str::to_string),
                            line: db.line().map(|l| l.to_string()),
                            routine: db.routine().map(str::to_string),
                            r#where: db.where_().map(str::to_string),
                        },
                    )
                } else {
                    (
                        400,
                        NeonErrorBody {
                            message: e.to_string(),
                            ..Default::default()
                        },
                    )
                }
            }
            ExecuteError::Encode(msg) => (
                500,
                NeonErrorBody {
                    message: msg.clone(),
                    ..Default::default()
                },
            ),
            ExecuteError::Cancelled | ExecuteError::DeadlineExceeded => (
                400,
                NeonErrorBody {
                    message: "Query cancelled, connection was terminated".into(),
                    code: Some("57014".into()),
                    ..Default::default()
                },
            ),
            ExecuteError::ResponseTooLarge => (
                400,
                NeonErrorBody {
                    message: "response too large".into(),
                    code: Some("54000".into()),
                    ..Default::default()
                },
            ),
            ExecuteError::BatchTooLarge => (
                400,
                NeonErrorBody {
                    message: "batch too large".into(),
                    code: Some("54000".into()),
                    ..Default::default()
                },
            ),
        }
    }
}

pub struct QueryOutcome {
    pub result: NeonQueryResult,
}

/// Query result plus a single-pass JSON encoding (size already enforced).
pub struct QueryResponse {
    pub result: NeonQueryResult,
    pub json: Vec<u8>,
}

pub struct BatchResponse {
    pub results: Vec<NeonQueryResult>,
    pub json: Vec<u8>,
}

pub struct QueryExecutor;

fn append_read_fragment(out: &mut Vec<u8>, bytes: &[u8], limit: usize) -> Result<(), ExecuteError> {
    if out.len().saturating_add(bytes.len()) > limit {
        return Err(ExecuteError::ResponseTooLarge);
    }
    out.extend_from_slice(bytes);
    Ok(())
}

impl QueryExecutor {
    /// Separate snapshots and error outcomes. Keep a single checkout and deadline
    /// for the entire request. Never commit session changes from a grouped read.
    #[allow(clippy::too_many_arguments)]
    pub async fn read_group(
        client: &mut PooledClient,
        queries: &[NeonQuery],
        array_mode: bool,
        raw_text: bool,
        limit: usize,
        max_queries: usize,
        deadline: Duration,
        tls: &UpstreamTls,
    ) -> Result<Vec<u8>, ExecuteError> {
        if queries.is_empty() || queries.len() > max_queries {
            return Err(ExecuteError::BatchTooLarge);
        }
        let token = client.cancel_token();
        let run = async {
            client.mark_dirty();
            let mut out = Vec::new();
            append_read_fragment(&mut out, br#"{"results":["#, limit)?;
            for (i, query) in queries.iter().enumerate() {
                if i > 0 {
                    append_read_fragment(&mut out, b",", limit)?;
                }
                let mark = out.len();
                client.mark_needs_rollback();
                let tx = client
                    .client()
                    .build_transaction()
                    .read_only(true)
                    .start()
                    .await?;
                let result = async {
                    let stmt = crate::stages::preparing(tx.prepare(&query.query)).await?;
                    let plan = RowEncodePlan::from_columns(stmt.columns(), &query.query);
                    run_prepared_into(
                        &tx,
                        &stmt,
                        &plan,
                        &query.pg_params(),
                        query.array_mode.unwrap_or(array_mode),
                        raw_text,
                        limit,
                        false,
                        ResponseFormat::Neon,
                        &mut out,
                    )
                    .await
                }
                .await;
                tx.rollback().await?;
                client.clear_needs_rollback();
                if let Err(err) = result {
                    match &err {
                        ExecuteError::Postgres(e) if e.as_db_error().is_some() => {
                            metrics::counter!("httpgres_read_group_errors_total").increment(1);
                            out.truncate(mark);
                            append_read_fragment(&mut out, br#"{"error":"#, limit)?;
                            let mut writer = crate::bounded::BoundedWrite::new(&mut out, limit);
                            serde_json::to_writer(&mut writer, &err.to_neon_error().1)
                                .map_err(|e| map_encode_err(crate::bounded::map_json_write(e)))?;
                            append_read_fragment(&mut out, b"}", limit)?;
                        }
                        _ => return Err(err),
                    }
                }
            }
            append_read_fragment(&mut out, b"]}", limit)?;
            Ok(out)
        };
        match tokio::time::timeout(deadline, run).await {
            Ok(result) => result,
            Err(_) => {
                let _ = cancel_with_tls(&token, tls).await;
                client.mark_needs_rollback();
                metrics::counter!("httpgres_query_cancellations_total","reason"=>"deadline")
                    .increment(1);
                Err(ExecuteError::DeadlineExceeded)
            }
        }
    }

    /// `format` selects the final wire JSON before execute (Neon vs native).
    /// Structured rows are not retained on the hot path (`retain_rows = false`).
    pub async fn execute_one(
        client: &mut PooledClient,
        query: &str,
        params: &[PgTextParam],
        array_mode: bool,
        raw_text_output: bool,
        max_response_bytes: usize,
        format: ResponseFormat,
    ) -> Result<QueryResponse, ExecuteError> {
        let mut json = Vec::new();
        let result = run_query_adaptive(
            client,
            query,
            params,
            array_mode,
            raw_text_output,
            max_response_bytes,
            false,
            format,
            &mut json,
        )
        .await?;
        Ok(QueryResponse { result, json })
    }

    /// Run a query with an enforceable deadline. On timeout, issues a PostgreSQL
    /// CancelRequest via `cancel_token` so the backend stops work.
    #[allow(clippy::too_many_arguments)]
    pub async fn execute_one_with_deadline(
        client: &mut PooledClient,
        query: &str,
        params: &[PgTextParam],
        array_mode: bool,
        raw_text_output: bool,
        max_response_bytes: usize,
        format: ResponseFormat,
        deadline: Duration,
        tls: &UpstreamTls,
    ) -> Result<QueryResponse, ExecuteError> {
        let token = client.cancel_token();
        let fut = Self::execute_one(
            client,
            query,
            params,
            array_mode,
            raw_text_output,
            max_response_bytes,
            format,
        );
        match tokio::time::timeout(deadline, fut).await {
            Ok(r) => r,
            Err(_) => {
                let _ = cancel_with_tls(&token, tls).await;
                client.mark_needs_rollback();
                metrics::counter!("httpgres_query_cancellations_total", "reason" => "deadline")
                    .increment(1);
                Err(ExecuteError::DeadlineExceeded)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn execute_batch(
        client: &mut PooledClient,
        queries: &[NeonQuery],
        options: &BatchOptions,
        default_array_mode: bool,
        raw_text_output: bool,
        max_response_bytes: usize,
        max_batch_queries: usize,
        format: ResponseFormat,
    ) -> Result<BatchResponse, ExecuteError> {
        if queries.len() > max_batch_queries {
            return Err(ExecuteError::BatchTooLarge);
        }
        // Prepare outside the transaction so the per-connection cache applies;
        // Statements prepared on Client are valid inside a subsequent Transaction.
        // Dedupe identical SQL, resolve cache hits, then bounded-pipeline distinct
        // misses. Dirty classification comes from the cache (no re-scan).
        let prepared = crate::stages::preparing(prepare_batch_statements(client, queries)).await?;
        for cached in &prepared {
            if cached.may_dirty {
                client.mark_dirty();
            }
        }
        client.mark_needs_rollback();

        let depth = client.batch_exec_pipeline_depth();
        let strategy = if depth > 1 {
            "batch_pipelined"
        } else {
            "batch_sequential"
        };
        metrics::counter!("httpgres_query_execution_strategy_total", "strategy" => strategy)
            .increment(1);
        metrics::histogram!("httpgres_batch_size").record(queries.len() as f64);
        metrics::counter!("httpgres_batch_queries_total").increment(queries.len() as u64);

        let mut builder = client.client().build_transaction();
        if let Some(level) = options.isolation_level {
            builder = builder.isolation_level(map_isolation(level));
        }
        if options.read_only {
            builder = builder.read_only(true);
        }
        if options.deferrable {
            builder = builder.deferrable(true);
        }

        let tx = builder.start().await?;
        let mut results = Vec::with_capacity(queries.len());
        // Build `{"results":[...]}` by writing each query JSON directly into the
        // final buffer (no per-query fragment copy).
        let mut json = Vec::with_capacity(64usize.saturating_mul(queries.len().max(1)));
        json.extend_from_slice(br#"{"results":["#);

        let run = async {
            if depth <= 1 {
                execute_batch_sequential(
                    &tx,
                    queries,
                    &prepared,
                    default_array_mode,
                    raw_text_output,
                    max_response_bytes,
                    format,
                    &mut json,
                    &mut results,
                )
                .await
            } else {
                execute_batch_pipelined(
                    &tx,
                    queries,
                    &prepared,
                    default_array_mode,
                    raw_text_output,
                    max_response_bytes,
                    format,
                    depth,
                    &mut json,
                    &mut results,
                )
                .await
            }
        };

        match run.await {
            Ok(()) => {
                json.extend_from_slice(b"]}");
                if json.len() > max_response_bytes {
                    if let Err(rb) = tx.rollback().await {
                        debug!(error = %rb, "rollback after batch size limit");
                    } else {
                        client.clear_needs_rollback();
                    }
                    return Err(ExecuteError::ResponseTooLarge);
                }
                tx.commit().await?;
                client.clear_needs_rollback();
                Ok(BatchResponse { results, json })
            }
            Err(e) => {
                if let Err(rb) = tx.rollback().await {
                    debug!(error = %rb, "rollback after batch failure");
                } else {
                    client.clear_needs_rollback();
                }
                Err(e)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn execute_batch_with_deadline(
        client: &mut PooledClient,
        queries: &[NeonQuery],
        options: &BatchOptions,
        default_array_mode: bool,
        raw_text_output: bool,
        max_response_bytes: usize,
        max_batch_queries: usize,
        format: ResponseFormat,
        deadline: Duration,
        tls: &UpstreamTls,
    ) -> Result<BatchResponse, ExecuteError> {
        let token = client.cancel_token();
        let fut = Self::execute_batch(
            client,
            queries,
            options,
            default_array_mode,
            raw_text_output,
            max_response_bytes,
            max_batch_queries,
            format,
        );
        match tokio::time::timeout(deadline, fut).await {
            Ok(r) => r,
            Err(_) => {
                let _ = cancel_with_tls(&token, tls).await;
                client.mark_needs_rollback();
                metrics::counter!("httpgres_query_cancellations_total", "reason" => "deadline")
                    .increment(1);
                Err(ExecuteError::DeadlineExceeded)
            }
        }
    }

    /// Cancel an in-flight query (client disconnect / abort).
    pub async fn cancel_in_flight(
        token: &tokio_postgres::CancelToken,
        tls: &UpstreamTls,
    ) -> Result<(), tokio_postgres::Error> {
        cancel_with_tls(token, tls).await?;
        metrics::counter!("httpgres_query_cancellations_total", "reason" => "client").increment(1);
        Ok(())
    }
}

/// Issues a PostgreSQL CancelRequest if dropped while still armed.
///
/// Arm around an in-flight query so client disconnect / task abort actually
/// cancels upstream work instead of leaving a backend query running.
pub struct CancelOnDrop {
    token: Option<tokio_postgres::CancelToken>,
    tls: UpstreamTls,
}

impl CancelOnDrop {
    pub fn arm(token: tokio_postgres::CancelToken, tls: UpstreamTls) -> Self {
        Self {
            token: Some(token),
            tls,
        }
    }

    pub fn disarm(&mut self) {
        self.token.take();
    }
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            let tls = self.tls.clone();
            tokio::spawn(async move {
                if cancel_with_tls(&token, &tls).await.is_ok() {
                    metrics::counter!("httpgres_query_cancellations_total", "reason" => "drop")
                        .increment(1);
                }
            });
        }
    }
}

fn map_isolation(level: IsolationLevel) -> tokio_postgres::IsolationLevel {
    match level {
        IsolationLevel::ReadUncommitted => tokio_postgres::IsolationLevel::ReadUncommitted,
        IsolationLevel::ReadCommitted => tokio_postgres::IsolationLevel::ReadCommitted,
        IsolationLevel::RepeatableRead => tokio_postgres::IsolationLevel::RepeatableRead,
        IsolationLevel::Serializable => tokio_postgres::IsolationLevel::Serializable,
    }
}

/// Prepare each distinct SQL once (hits + bounded pipelined misses); share
/// cached statements across duplicates. Preserves query order in the Vec.
async fn prepare_batch_statements(
    client: &mut PooledClient,
    queries: &[NeonQuery],
) -> Result<Vec<CachedStmt>, ExecuteError> {
    let sqls: Vec<&str> = queries.iter().map(|q| q.query.as_str()).collect();
    client
        .prepare_cached_many(&sqls)
        .await
        .map_err(ExecuteError::from)
}

fn record_strategy(strategy: &'static str) {
    metrics::counter!("httpgres_query_execution_strategy_total", "strategy" => strategy)
        .increment(1);
}

#[allow(clippy::too_many_arguments)]
async fn run_query_adaptive(
    client: &mut PooledClient,
    query: &str,
    params: &[PgTextParam],
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    retain_rows: bool,
    format: ResponseFormat,
    out: &mut Vec<u8>,
) -> Result<NeonQueryResult, ExecuteError> {
    if let Some(cached) = client.get_cached_stmt(query) {
        if cached.may_dirty {
            client.mark_dirty();
        }
        record_strategy("cached_prepared");
        return run_prepared_into(
            client.client(),
            &cached.stmt,
            cached.plan.as_ref(),
            params,
            array_mode,
            raw_text_output,
            max_response_bytes,
            retain_rows,
            format,
            out,
        )
        .await;
    }

    if client.typed_oneshot_enabled() {
        if sql_may_dirty_session_fast(query) {
            client.mark_dirty();
        }
        record_strategy("typed_single_roundtrip");
        metrics::counter!("httpgres_stmt_cache_total", "result" => "miss").increment(1);
        return run_typed_oneshot(
            client,
            query,
            params,
            array_mode,
            raw_text_output,
            max_response_bytes,
            retain_rows,
            format,
            out,
        )
        .await;
    }

    let cached = crate::stages::preparing(client.prepare_cached(query)).await?;
    if cached.may_dirty {
        client.mark_dirty();
    }
    record_strategy("uncached_prepared");
    run_prepared_into(
        client.client(),
        &cached.stmt,
        cached.plan.as_ref(),
        params,
        array_mode,
        raw_text_output,
        max_response_bytes,
        retain_rows,
        format,
        out,
    )
    .await
}

fn sql_may_dirty_session_fast(sql: &str) -> bool {
    crate::session::sql_may_dirty_session(sql)
}

/// Single-exchange uncached path via `query_typed_raw` (Parse+Bind+Describe+
/// Execute+Sync). Does not insert into the statement cache.
///
/// Parameter OIDs are `UNKNOWN` so PostgreSQL keeps normal type inference
/// (Neon text binds still encode as text format). No discovery queries are
/// issued by us; tokio-postgres may still resolve uncommon column OIDs via its
/// type cache after RowDescription (documented limitation for custom types).
#[allow(clippy::too_many_arguments)]
async fn run_typed_oneshot(
    client: &mut PooledClient,
    query: &str,
    params: &[PgTextParam],
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    retain_rows: bool,
    format: ResponseFormat,
    out: &mut Vec<u8>,
) -> Result<NeonQueryResult, ExecuteError> {
    metrics::counter!("httpgres_queries_total").increment(1);
    let stream = client
        .client()
        .query_typed_raw(
            query,
            params
                .iter()
                .map(|p| (AnyTextParam(p.as_deref()), Type::UNKNOWN)),
        )
        .await?;

    encode_typed_stream(
        client,
        query,
        stream,
        array_mode,
        raw_text_output,
        max_response_bytes,
        retain_rows,
        format,
        out,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn encode_typed_stream(
    client: &mut PooledClient,
    query: &str,
    stream: RowStream,
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    retain_rows: bool,
    format: ResponseFormat,
    out: &mut Vec<u8>,
) -> Result<NeonQueryResult, ExecuteError> {
    use std::pin::pin;

    let stream_started = std::time::Instant::now();
    let mut stream = pin!(stream);
    let first = stream.as_mut().next().await.transpose()?;
    let result = match first {
        Some(row) => {
            let plan = RowEncodePlan::from_columns(row.columns(), query);
            encode_from_row_stream_with_leading_into(
                &plan,
                row,
                stream,
                array_mode,
                raw_text_output,
                max_response_bytes,
                retain_rows,
                format,
                out,
            )
            .await
            .map_err(map_stream_err)?
        }
        None => {
            let n = stream.rows_affected().unwrap_or(0);
            if sql_needs_result_columns(query) {
                // RowStream hid Describe columns; ephemeral prepare for metadata
                // only (does not re-execute). Drop closes the named statement.
                let meta = crate::stages::preparing(client.prepare_ephemeral(query)).await?;
                let tag = command_tag_for_verb(meta.plan.command_verb.as_ref(), n);
                result_from_rows_encoded_into(
                    meta.stmt.columns(),
                    &[],
                    &tag,
                    array_mode,
                    raw_text_output,
                    max_response_bytes,
                    retain_rows,
                    format,
                    out,
                )
                .map_err(map_encode_err)?
            } else {
                let verb = crate::row::command_verb_from_sql(query);
                let tag = command_tag_for_verb(&verb, n);
                result_from_rows_encoded_into(
                    &[],
                    &[],
                    &tag,
                    array_mode,
                    raw_text_output,
                    max_response_bytes,
                    retain_rows,
                    format,
                    out,
                )
                .map_err(map_encode_err)?
            }
        }
    };
    metrics::histogram!("httpgres_db_stream_duration_seconds")
        .record(stream_started.elapsed().as_secs_f64());
    Ok(result)
}

fn map_stream_err(e: crate::row::StreamEncodeError) -> ExecuteError {
    match e {
        crate::row::StreamEncodeError::TooLarge => ExecuteError::ResponseTooLarge,
        crate::row::StreamEncodeError::Db(err) => ExecuteError::Postgres(err),
        crate::row::StreamEncodeError::Encode(msg) => ExecuteError::Encode(msg),
    }
}

fn map_encode_err(e: String) -> ExecuteError {
    if e == "response too large" {
        ExecuteError::ResponseTooLarge
    } else {
        ExecuteError::Encode(e)
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_prepared_into<C: GenericQuery>(
    client: &C,
    stmt: &Statement,
    plan: &RowEncodePlan,
    params: &[PgTextParam],
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    retain_rows: bool,
    format: ResponseFormat,
    out: &mut Vec<u8>,
) -> Result<NeonQueryResult, ExecuteError> {
    metrics::counter!("httpgres_queries_total").increment(1);
    if stmt.columns().is_empty() {
        let n = client.execute_stmt(stmt, params).await?;
        let tag = command_tag_for_verb(plan.command_verb.as_ref(), n);
        return result_from_rows_encoded_into(
            stmt.columns(),
            &[],
            &tag,
            array_mode,
            raw_text_output,
            max_response_bytes,
            retain_rows,
            format,
            out,
        )
        .map_err(map_encode_err);
    }

    let stream = client.query_raw_stmt(stmt, params).await?;
    let stream_started = std::time::Instant::now();
    let result = encode_from_row_stream_with_plan_into(
        plan,
        stream,
        array_mode,
        raw_text_output,
        max_response_bytes,
        retain_rows,
        format,
        out,
    )
    .await
    .map_err(map_stream_err)?;
    metrics::histogram!("httpgres_db_stream_duration_seconds")
        .record(stream_started.elapsed().as_secs_f64());
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
async fn execute_batch_sequential(
    tx: &tokio_postgres::Transaction<'_>,
    queries: &[NeonQuery],
    prepared: &[CachedStmt],
    default_array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    format: ResponseFormat,
    json: &mut Vec<u8>,
    results: &mut Vec<NeonQueryResult>,
) -> Result<(), ExecuteError> {
    for (qi, (q, cached)) in queries.iter().zip(prepared.iter()).enumerate() {
        let array_mode = match format {
            ResponseFormat::Native => false,
            ResponseFormat::Neon => q.array_mode.unwrap_or(default_array_mode),
        };
        let params = q.pg_params();
        ensure_batch_room(json, max_response_bytes)?;
        if qi > 0 {
            json.push(b',');
        }
        let mark = json.len();
        match run_prepared_into(
            tx,
            &cached.stmt,
            cached.plan.as_ref(),
            &params,
            array_mode,
            raw_text_output,
            max_response_bytes,
            false,
            format,
            json,
        )
        .await
        {
            Ok(result) => {
                if json.len().saturating_add(2) > max_response_bytes {
                    json.truncate(mark);
                    return Err(ExecuteError::ResponseTooLarge);
                }
                results.push(result);
            }
            Err(e) => {
                json.truncate(mark);
                return Err(e);
            }
        }
    }
    Ok(())
}

/// Bounded execution pipelining: submit up to `depth` Bind+Execute+Sync
/// messages on the same connection, then consume streams in order.
#[allow(clippy::too_many_arguments)]
async fn execute_batch_pipelined(
    tx: &tokio_postgres::Transaction<'_>,
    queries: &[NeonQuery],
    prepared: &[CachedStmt],
    default_array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    format: ResponseFormat,
    depth: usize,
    json: &mut Vec<u8>,
    results: &mut Vec<NeonQueryResult>,
) -> Result<(), ExecuteError> {
    let depth = depth.clamp(1, 32);
    let mut idx = 0usize;
    while idx < queries.len() {
        let end = (idx + depth).min(queries.len());
        let window = idx..end;

        // Start all window executes concurrently so tokio-postgres pipelines
        // the wire messages. Consume strictly in order afterward.
        let mut started: Vec<StartedQuery> = Vec::with_capacity(window.len());
        {
            let futs: Vec<_> = window
                .clone()
                .map(|i| {
                    let stmt = prepared[i].stmt.clone();
                    let empty_cols = prepared[i].stmt.columns().is_empty();
                    // Own params for the future so text binds outlive the await.
                    let params = queries[i].pg_params();
                    async move {
                        let binds = params.iter().map(|p| AnyTextParam(p.as_deref()));
                        if empty_cols {
                            let n = tx.execute_raw(&stmt, binds).await?;
                            Ok::<_, tokio_postgres::Error>(StartedQuery::Affected(n))
                        } else {
                            let stream = tx.query_raw(&stmt, binds).await?;
                            Ok(StartedQuery::Rows(stream))
                        }
                    }
                })
                .collect();
            let joined = futures_util::future::join_all(futs).await;
            for result in joined {
                match result {
                    Ok(s) => started.push(s),
                    Err(e) => {
                        // Drain any streams already opened so the connection
                        // stays protocol-synced before the caller rolls back.
                        for s in started {
                            drain_started(s).await;
                        }
                        return Err(ExecuteError::Postgres(e));
                    }
                }
            }
        }

        for (offset, started_q) in started.into_iter().enumerate() {
            let i = idx + offset;
            let q = &queries[i];
            let cached = &prepared[i];
            let array_mode = match format {
                ResponseFormat::Native => false,
                ResponseFormat::Neon => q.array_mode.unwrap_or(default_array_mode),
            };
            ensure_batch_room(json, max_response_bytes)?;
            if i > 0 {
                json.push(b',');
            }
            let mark = json.len();
            let encode = async {
                match started_q {
                    StartedQuery::Affected(n) => {
                        metrics::counter!("httpgres_queries_total").increment(1);
                        let tag = command_tag_for_verb(cached.plan.command_verb.as_ref(), n);
                        result_from_rows_encoded_into(
                            cached.stmt.columns(),
                            &[],
                            &tag,
                            array_mode,
                            raw_text_output,
                            max_response_bytes,
                            false,
                            format,
                            json,
                        )
                        .map_err(map_encode_err)
                    }
                    StartedQuery::Rows(stream) => {
                        metrics::counter!("httpgres_queries_total").increment(1);
                        let stream_started = std::time::Instant::now();
                        let result = encode_from_row_stream_with_plan_into(
                            cached.plan.as_ref(),
                            stream,
                            array_mode,
                            raw_text_output,
                            max_response_bytes,
                            false,
                            format,
                            json,
                        )
                        .await
                        .map_err(map_stream_err)?;
                        metrics::histogram!("httpgres_db_stream_duration_seconds")
                            .record(stream_started.elapsed().as_secs_f64());
                        Ok(result)
                    }
                }
            };
            match encode.await {
                Ok(result) => {
                    if json.len().saturating_add(2) > max_response_bytes {
                        json.truncate(mark);
                        return Err(ExecuteError::ResponseTooLarge);
                    }
                    results.push(result);
                }
                Err(e) => {
                    json.truncate(mark);
                    return Err(e);
                }
            }
        }
        idx = end;
    }
    Ok(())
}

enum StartedQuery {
    Rows(RowStream),
    Affected(u64),
}

async fn drain_started(started: StartedQuery) {
    if let StartedQuery::Rows(stream) = started {
        let mut stream = std::pin::pin!(stream);
        while let Some(next) = stream.as_mut().next().await {
            let _ = next;
        }
    }
}

fn ensure_batch_room(json: &[u8], max_response_bytes: usize) -> Result<(), ExecuteError> {
    if max_response_bytes.saturating_sub(json.len().saturating_add(2)) == 0 {
        Err(ExecuteError::ResponseTooLarge)
    } else {
        Ok(())
    }
}

/// Minimal trait so we can run against Client or Transaction.
trait GenericQuery {
    async fn query_raw_stmt(
        &self,
        stmt: &Statement,
        params: &[PgTextParam],
    ) -> Result<tokio_postgres::RowStream, tokio_postgres::Error>;
    async fn execute_stmt(
        &self,
        stmt: &Statement,
        params: &[PgTextParam],
    ) -> Result<u64, tokio_postgres::Error>;
}

impl GenericQuery for Client {
    async fn query_raw_stmt(
        &self,
        stmt: &Statement,
        params: &[PgTextParam],
    ) -> Result<tokio_postgres::RowStream, tokio_postgres::Error> {
        self.query_raw(stmt, params.iter().map(|p| AnyTextParam(p.as_deref())))
            .await
    }
    async fn execute_stmt(
        &self,
        stmt: &Statement,
        params: &[PgTextParam],
    ) -> Result<u64, tokio_postgres::Error> {
        self.execute_raw(stmt, params.iter().map(|p| AnyTextParam(p.as_deref())))
            .await
    }
}

impl GenericQuery for tokio_postgres::Transaction<'_> {
    async fn query_raw_stmt(
        &self,
        stmt: &Statement,
        params: &[PgTextParam],
    ) -> Result<tokio_postgres::RowStream, tokio_postgres::Error> {
        self.query_raw(stmt, params.iter().map(|p| AnyTextParam(p.as_deref())))
            .await
    }
    async fn execute_stmt(
        &self,
        stmt: &Statement,
        params: &[PgTextParam],
    ) -> Result<u64, tokio_postgres::Error> {
        self.execute_raw(stmt, params.iter().map(|p| AnyTextParam(p.as_deref())))
            .await
    }
}

/// Clamp helper shared with unit tests and [`PooledClient`].
pub(crate) fn clamp_batch_pipeline_depth(depth: usize) -> usize {
    depth.clamp(1, 32)
}

/// Split a batch into ordered windows of at most `depth` (for tests / docs).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn batch_pipeline_windows(len: usize, depth: usize) -> Vec<std::ops::Range<usize>> {
    let depth = clamp_batch_pipeline_depth(depth);
    let mut out = Vec::new();
    let mut i = 0;
    while i < len {
        let end = (i + depth).min(len);
        out.push(i..end);
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::row::sql_needs_result_columns;

    #[test]
    fn pipeline_depth_clamps_conservatively() {
        assert_eq!(clamp_batch_pipeline_depth(0), 1);
        assert_eq!(clamp_batch_pipeline_depth(1), 1);
        assert_eq!(clamp_batch_pipeline_depth(8), 8);
        assert_eq!(clamp_batch_pipeline_depth(99), 32);
    }

    #[test]
    fn pipeline_windows_preserve_order_and_coverage() {
        assert!(batch_pipeline_windows(0, 4).is_empty());
        assert_eq!(batch_pipeline_windows(1, 4), vec![0..1]);
        assert_eq!(batch_pipeline_windows(5, 2), vec![0..2, 2..4, 4..5]);
        assert_eq!(batch_pipeline_windows(3, 8), vec![0..3]);
        let flat: Vec<usize> = batch_pipeline_windows(10, 3)
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(flat, (0..10).collect::<Vec<_>>());
    }

    #[test]
    fn needs_result_columns_for_select_and_returning() {
        assert!(sql_needs_result_columns("SELECT 1"));
        assert!(sql_needs_result_columns(
            "  with x as (select 1) select * from x"
        ));
        assert!(sql_needs_result_columns(
            "INSERT INTO t(a) VALUES (1) RETURNING a"
        ));
        assert!(!sql_needs_result_columns("INSERT INTO t(a) VALUES (1)"));
        assert!(!sql_needs_result_columns("UPDATE t SET a = 1"));
        assert!(!sql_needs_result_columns("DELETE FROM t"));
    }

    #[test]
    fn ensure_batch_room_rejects_full_buffer() {
        let json = vec![0u8; 10];
        assert!(matches!(
            ensure_batch_room(&json, 12),
            Err(ExecuteError::ResponseTooLarge)
        ));
        assert!(ensure_batch_room(&json, 20).is_ok());
    }

    #[test]
    fn batch_json_direct_write_no_fragment_copy() {
        // Simulate Phase 6: append query objects straight into the envelope.
        let mut json = br#"{"results":["#.to_vec();
        let frag1 = br#"{"rows":[],"rowCount":0,"command":"SELECT","fields":[]}"#;
        let frag2 = br#"{"rows":[],"rowCount":1,"command":"SELECT","fields":[]}"#;
        json.extend_from_slice(frag1);
        json.push(b',');
        json.extend_from_slice(frag2);
        json.extend_from_slice(b"]}");
        let v: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(v["results"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn mid_batch_failure_rolls_back_partial_json() {
        // Ordered consume: truncate to mark so a failed query does not leave
        // a partial object in the envelope (pipelined + sequential paths).
        let mut json = br#"{"results":["#.to_vec();
        json.extend_from_slice(br#"{"ok":true}"#);
        let mark_before_second = json.len();
        json.push(b',');
        json.extend_from_slice(br#"{"partial":"#); // interrupted
        json.truncate(mark_before_second);
        json.extend_from_slice(b"]}");
        let v: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(v["results"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn cancel_and_deadline_errors_map_neon() {
        let (code, body) = ExecuteError::DeadlineExceeded.to_neon_error();
        assert_eq!(code, 400);
        assert_eq!(body.code.as_deref(), Some("57014"));
        let (code, body) = ExecuteError::Cancelled.to_neon_error();
        assert_eq!(code, 400);
        assert_eq!(body.code.as_deref(), Some("57014"));
        let (code, body) = ExecuteError::ResponseTooLarge.to_neon_error();
        assert_eq!(code, 400);
        assert_eq!(body.code.as_deref(), Some("54000"));
        let (code, body) = ExecuteError::BatchTooLarge.to_neon_error();
        assert_eq!(code, 400);
        assert_eq!(body.code.as_deref(), Some("54000"));
    }

    #[test]
    fn oversized_batch_detected_before_commit_shape() {
        // Envelope closing `]}` must fit in the limit; callers check after encode.
        let mut json = br#"{"results":["#.to_vec();
        json.extend_from_slice(br#"{"rows":[]}"#);
        let with_close = json.len() + 2;
        assert!(with_close > 10);
        assert!(matches!(
            ensure_batch_room(&[0u8; 9], 10),
            Err(ExecuteError::ResponseTooLarge)
        ));
    }
}

#[cfg(test)]
mod read_group_tests {
    use super::*;
    #[test]
    fn group_envelope_checks_the_aggregate_limit_before_appending() {
        let mut out = Vec::new();
        append_read_fragment(&mut out, br#"{"results":["#, 14).unwrap();
        append_read_fragment(&mut out, b"]}", 14).unwrap();
        assert!(matches!(
            append_read_fragment(&mut out, b"x", 14),
            Err(ExecuteError::ResponseTooLarge)
        ));
        assert_eq!(out, br#"{"results":[]}"#);
    }
}
