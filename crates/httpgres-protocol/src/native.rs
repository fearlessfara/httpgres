use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::neon::IsolationLevel;
use crate::types::{json_params_to_pg_text, PgTextParam};

/// Native HTTPgres `/v1/query` request.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeQueryRequest {
    pub database: Option<String>,
    pub query: Option<String>,
    #[serde(default)]
    pub params: Vec<Value>,
    /// Atomic batch of queries (takes precedence over `query` when present).
    #[serde(default)]
    pub queries: Option<Vec<NativeBatchItem>>,
    pub isolation_level: Option<String>,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub deferrable: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeBatchItem {
    pub query: String,
    #[serde(default)]
    pub params: Vec<Value>,
}

impl NativeQueryRequest {
    pub fn isolation(&self) -> Option<Result<IsolationLevel, String>> {
        self.isolation_level.as_deref().map(|s| {
            IsolationLevel::parse(s).ok_or_else(|| format!("invalid isolation level: {s}"))
        })
    }
}

impl NativeBatchItem {
    pub fn pg_params(&self) -> Vec<PgTextParam> {
        json_params_to_pg_text(&self.params)
    }
}

impl NativeQueryRequest {
    pub fn pg_params(&self) -> Vec<PgTextParam> {
        json_params_to_pg_text(&self.params)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeQueryResponse {
    pub rows: Vec<Value>,
    pub row_count: Option<i64>,
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<crate::neon::NeonField>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results: Option<Vec<NativeQueryResponse>>,
}
