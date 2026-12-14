use std::time::Duration;

use httpgres_protocol::{
    BatchOptions, IsolationLevel, NeonErrorBody, NeonQuery, NeonQueryResult, PgTextParam,
};
use thiserror::Error;
use tokio_postgres::{types::ToSql, Client, Statement};
use tracing::debug;

use crate::manager::{PoolError, PooledClient};
use crate::params::AnyTextParam;
use crate::row::{
    command_tag_for_verb, encode_from_row_stream_with_plan, result_from_rows_encoded,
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

impl QueryExecutor {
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
        let encoded = run_query_cached(
            client,
            query,
            params,
            array_mode,
            raw_text_output,
            max_response_bytes,
            false,
            format,
        )
        .await?;
        Ok(QueryResponse {
            result: encoded.result,
            json: encoded.json,
        })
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
        let prepared = prepare_batch_statements(client, queries).await?;
        for cached in &prepared {
            if cached.may_dirty {
                client.mark_dirty();
            }
        }
        client.mark_needs_rollback();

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
        // Build `{"results":[...]}` from per-query protocol JSON fragments.
        // Encode + size-validate the full envelope before commit so transactional
        // batches never commit work that cannot be returned.
        let mut json = Vec::with_capacity(64);
        json.extend_from_slice(br#"{"results":["#);
        for (qi, (q, cached)) in queries.iter().zip(prepared.iter()).enumerate() {
            let array_mode = match format {
                ResponseFormat::Native => false,
                ResponseFormat::Neon => q.array_mode.unwrap_or(default_array_mode),
            };
            let params = q.pg_params();
            let remaining = max_response_bytes.saturating_sub(json.len().saturating_add(2));
            if remaining == 0 {
                if let Err(rb) = tx.rollback().await {
                    debug!(error = %rb, "rollback after batch size limit");
                } else {
                    client.clear_needs_rollback();
                }
                return Err(ExecuteError::ResponseTooLarge);
            }
            match run_prepared_on(
                &tx,
                &cached.stmt,
                cached.plan.as_ref(),
                &params,
                array_mode,
                raw_text_output,
                remaining,
                false,
                format,
            )
            .await
            {
                Ok(encoded) => {
                    if qi > 0 {
                        json.push(b',');
                    }
                    json.extend_from_slice(&encoded.json);
                    if json.len().saturating_add(2) > max_response_bytes {
                        if let Err(rb) = tx.rollback().await {
                            debug!(error = %rb, "rollback after batch size limit");
                        } else {
                            client.clear_needs_rollback();
                        }
                        return Err(ExecuteError::ResponseTooLarge);
                    }
                    results.push(encoded.result);
                }
                Err(e) => {
                    if let Err(rb) = tx.rollback().await {
                        debug!(error = %rb, "rollback after batch failure");
                    } else {
                        client.clear_needs_rollback();
                    }
                    return Err(e);
                }
            }
        }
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
        // Transaction closed cleanly — recycle does not need another ROLLBACK.
        client.clear_needs_rollback();
        Ok(BatchResponse { results, json })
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

#[allow(clippy::too_many_arguments)]
async fn run_query_cached(
    client: &mut PooledClient,
    query: &str,
    params: &[PgTextParam],
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    retain_rows: bool,
    format: ResponseFormat,
) -> Result<crate::row::EncodedQuery, ExecuteError> {
    let cached = client.prepare_cached(query).await?;
    if cached.may_dirty {
        client.mark_dirty();
    }
    run_prepared_on(
        client.client(),
        &cached.stmt,
        cached.plan.as_ref(),
        params,
        array_mode,
        raw_text_output,
        max_response_bytes,
        retain_rows,
        format,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_prepared_on<C: GenericQuery>(
    client: &C,
    stmt: &Statement,
    plan: &RowEncodePlan,
    params: &[PgTextParam],
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    retain_rows: bool,
    format: ResponseFormat,
) -> Result<crate::row::EncodedQuery, ExecuteError> {
    metrics::counter!("httpgres_queries_total").increment(1);
    // Borrow parameter text — no second owned String buffer for Bind.
    let owned: Vec<AnyTextParam<'_>> = params.iter().map(|p| AnyTextParam(p.as_deref())).collect();
    let param_refs: Vec<&(dyn ToSql + Sync)> =
        owned.iter().map(|p| p as &(dyn ToSql + Sync)).collect();

    if stmt.columns().is_empty() {
        let n = client.execute_stmt(stmt, &param_refs).await?;
        let tag = command_tag_for_verb(plan.command_verb.as_ref(), n);
        return result_from_rows_encoded(
            stmt.columns(),
            &[],
            &tag,
            array_mode,
            raw_text_output,
            max_response_bytes,
            retain_rows,
            format,
        )
        .map_err(|e| match e.as_str() {
            "response too large" => ExecuteError::ResponseTooLarge,
            other => ExecuteError::Encode(other.to_string()),
        });
    }

    // Stream rows as they arrive — no intermediate `Vec<Row>`.
    let stream = client.query_raw_stmt(stmt, &param_refs).await?;
    let stream_started = std::time::Instant::now();
    let encoded = encode_from_row_stream_with_plan(
        plan,
        stream,
        array_mode,
        raw_text_output,
        max_response_bytes,
        retain_rows,
        format,
    )
    .await
    .map_err(|e| match e {
        crate::row::StreamEncodeError::TooLarge => ExecuteError::ResponseTooLarge,
        crate::row::StreamEncodeError::Db(err) => ExecuteError::Postgres(err),
        crate::row::StreamEncodeError::Encode(msg) => ExecuteError::Encode(msg),
    })?;
    metrics::histogram!("httpgres_db_stream_duration_seconds")
        .record(stream_started.elapsed().as_secs_f64());
    Ok(encoded)
}

/// Minimal trait so we can run against Client or Transaction.
trait GenericQuery {
    async fn query_raw_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<tokio_postgres::RowStream, tokio_postgres::Error>;
    async fn execute_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<u64, tokio_postgres::Error>;
}

impl GenericQuery for Client {
    async fn query_raw_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<tokio_postgres::RowStream, tokio_postgres::Error> {
        self.query_raw(stmt, params.iter().copied()).await
    }
    async fn execute_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<u64, tokio_postgres::Error> {
        self.execute(stmt, params).await
    }
}

impl GenericQuery for tokio_postgres::Transaction<'_> {
    async fn query_raw_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<tokio_postgres::RowStream, tokio_postgres::Error> {
        self.query_raw(stmt, params.iter().copied()).await
    }
    async fn execute_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<u64, tokio_postgres::Error> {
        self.execute(stmt, params).await
    }
}
