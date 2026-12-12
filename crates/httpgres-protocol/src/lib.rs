//! Shared protocol types for HTTPgres native and Neon-compatible HTTP SQL.

mod auth;
mod native;
mod neon;
mod types;

pub use auth::{parse_basic_auth, parse_connection_string, CredentialIdentity, ParsedCredentials};
pub use native::{NativeQueryRequest, NativeQueryResponse};
pub use neon::{
    neon_header_names, BatchOptions, IsolationLevel, NeonBatchResult, NeonErrorBody, NeonField,
    NeonHeaders, NeonPayload, NeonQuery, NeonQueryResult,
};
pub use types::{json_params_to_pg_text, JsonParam, PgTextParam};
