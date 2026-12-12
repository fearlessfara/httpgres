use httpgres_protocol::{
    BatchOptions, IsolationLevel, NeonErrorBody, NeonQuery, NeonQueryResult, PgTextParam,
};
use thiserror::Error;
use tokio_postgres::{types::ToSql, Client, Row, Statement};
use tracing::debug;

use crate::manager::{PoolError, PooledClient};
use crate::params::AnyTextParam;
use crate::row::result_from_rows;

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
            ExecuteError::Pool(PoolError::TooManyPools) => (
                400,
                NeonErrorBody {
                    message: "too many connection pools".into(),
                    code: Some("53300".into()),
                    ..Default::default()
                },
            ),
            ExecuteError::Pool(PoolError::Connect(e)) | ExecuteError::Postgres(e) => {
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
            ExecuteError::Pool(e) => (
                400,
                NeonErrorBody {
                    message: e.to_string(),
                    ..Default::default()
                },
            ),
            ExecuteError::Encode(msg) => (
                500,
                NeonErrorBody {
                    message: msg.clone(),
                    ..Default::default()
                },
            ),
            ExecuteError::Cancelled => (
                400,
                NeonErrorBody {
                    message: "Query cancelled, connection was terminated".into(),
                    code: Some("08P01".into()),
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
        }
    }
}

pub struct QueryOutcome {
    pub result: NeonQueryResult,
}

pub struct QueryExecutor;

impl QueryExecutor {
    pub async fn execute_one(
        client: &mut PooledClient,
        query: &str,
        params: &[PgTextParam],
        array_mode: bool,
        raw_text_output: bool,
        max_response_bytes: usize,
    ) -> Result<NeonQueryResult, ExecuteError> {
        run_query(
            client.client(),
            query,
            params,
            array_mode,
            raw_text_output,
            max_response_bytes,
        )
        .await
    }

    pub async fn execute_batch(
        client: &mut PooledClient,
        queries: &[NeonQuery],
        options: &BatchOptions,
        default_array_mode: bool,
        raw_text_output: bool,
        max_response_bytes: usize,
    ) -> Result<Vec<NeonQueryResult>, ExecuteError> {
        let c = client.client();
        let mut builder = c.build_transaction();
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
        for q in queries {
            let array_mode = q.array_mode.unwrap_or(default_array_mode);
            let params = q.pg_params();
            match run_query_on(
                &tx,
                &q.query,
                &params,
                array_mode,
                raw_text_output,
                max_response_bytes,
            )
            .await
            {
                Ok(r) => results.push(r),
                Err(e) => {
                    if let Err(rb) = tx.rollback().await {
                        debug!(error = %rb, "rollback after batch failure");
                    }
                    return Err(e);
                }
            }
        }
        tx.commit().await?;
        Ok(results)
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

async fn run_query(
    client: &Client,
    query: &str,
    params: &[PgTextParam],
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
) -> Result<NeonQueryResult, ExecuteError> {
    run_query_on(
        client,
        query,
        params,
        array_mode,
        raw_text_output,
        max_response_bytes,
    )
    .await
}

async fn run_query_on<C: GenericQuery>(
    client: &C,
    query: &str,
    params: &[PgTextParam],
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
) -> Result<NeonQueryResult, ExecuteError> {
    let owned: Vec<AnyTextParam> = params.iter().cloned().map(AnyTextParam).collect();
    let param_refs: Vec<&(dyn ToSql + Sync)> =
        owned.iter().map(|p| p as &(dyn ToSql + Sync)).collect();

    let stmt = client.prepare_stmt(query).await?;
    let (rows, command_tag) = if stmt.columns().is_empty() {
        let n = client.execute_stmt(&stmt, &param_refs).await?;
        let tag = command_tag_for(query, n);
        (Vec::new(), tag)
    } else {
        let rows = client.query_stmt(&stmt, &param_refs).await?;
        let tag = command_tag_for(query, rows.len() as u64);
        (rows, tag)
    };

    let result = result_from_rows(
        stmt.columns(),
        &rows,
        &command_tag,
        array_mode,
        raw_text_output,
    )
    .map_err(ExecuteError::Encode)?;

    let approx = serde_json::to_vec(&result).map(|b| b.len()).unwrap_or(0);
    if approx > max_response_bytes {
        return Err(ExecuteError::ResponseTooLarge);
    }
    Ok(result)
}

fn command_tag_for(query: &str, n: u64) -> String {
    let trimmed = query.trim_start();
    let first = trimmed
        .split_whitespace()
        .next()
        .unwrap_or("SELECT")
        .to_ascii_uppercase();
    match first.as_str() {
        "SELECT" | "WITH" | "SHOW" | "EXPLAIN" | "VALUES" | "TABLE" => format!("SELECT {n}"),
        "INSERT" => format!("INSERT 0 {n}"),
        "UPDATE" => format!("UPDATE {n}"),
        "DELETE" => format!("DELETE {n}"),
        other => other.to_string(),
    }
}

/// Minimal trait so we can run against Client or Transaction.
trait GenericQuery {
    async fn prepare_stmt(&self, sql: &str) -> Result<Statement, tokio_postgres::Error>;
    async fn query_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Vec<Row>, tokio_postgres::Error>;
    async fn execute_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<u64, tokio_postgres::Error>;
}

impl GenericQuery for Client {
    async fn prepare_stmt(&self, sql: &str) -> Result<Statement, tokio_postgres::Error> {
        self.prepare(sql).await
    }
    async fn query_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Vec<Row>, tokio_postgres::Error> {
        self.query(stmt, params).await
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
    async fn prepare_stmt(&self, sql: &str) -> Result<Statement, tokio_postgres::Error> {
        self.prepare(sql).await
    }
    async fn query_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Vec<Row>, tokio_postgres::Error> {
        self.query(stmt, params).await
    }
    async fn execute_stmt(
        &self,
        stmt: &Statement,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<u64, tokio_postgres::Error> {
        self.execute(stmt, params).await
    }
}
