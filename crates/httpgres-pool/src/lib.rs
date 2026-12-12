//! Identity-isolated connection pools for HTTPgres.
//!
//! Pool keys include a credential identity digest so a wrong password never
//! receives a connection authenticated under a different password for the same
//! username.

mod execute;
mod manager;
mod params;
mod row;

pub use execute::{ExecuteError, QueryExecutor, QueryOutcome};
pub use manager::{PoolConfig, PoolError, PoolManager, PooledClient, UpstreamConfig};
pub use row::{encode_row_value, result_from_rows};
