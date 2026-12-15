//! Identity-isolated connection pools for HTTPgres.
//!
//! Pool keys include a credential identity digest so a wrong password never
//! receives a connection authenticated under a different password for the same
//! username.

mod bounded;
mod budget;
mod execute;
mod manager;
mod params;
mod row;
mod session;
mod stages;
pub use stages::{measure_execution, ExecutionStages};
mod stmt_cache;
mod tls;
mod wait;

pub use budget::{BudgetPermit, ConnectionBudget};
pub use execute::{
    BatchResponse, CancelOnDrop, ExecuteError, QueryExecutor, QueryOutcome, QueryResponse,
};
pub use manager::{PoolConfig, PoolError, PoolManager, PooledClient, UpstreamConfig};
pub use row::{
    encode_from_row_stream, encode_from_row_stream_with_plan,
    encode_from_row_stream_with_plan_into, encode_native_json, encode_row_value, result_from_rows,
    result_from_rows_bounded, result_from_rows_encoded, result_from_rows_encoded_into,
    EncodedQuery, ResponseFormat, RowEncodePlan, StreamEncodeError,
};
pub use session::sql_may_dirty_session;
pub use tls::{cancel_with_tls, TlsConfigError, UpstreamSslMode, UpstreamTls};
