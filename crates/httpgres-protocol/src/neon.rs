use http::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::types::{json_params_to_pg_text, PgTextParam};

pub mod neon_header_names {
    pub const CONNECTION_STRING: &str = "neon-connection-string";
    pub const RAW_TEXT_OUTPUT: &str = "neon-raw-text-output";
    pub const ARRAY_MODE: &str = "neon-array-mode";
    pub const POOL_OPT_IN: &str = "neon-pool-opt-in";
    pub const BATCH_ISOLATION_LEVEL: &str = "neon-batch-isolation-level";
    pub const BATCH_READ_ONLY: &str = "neon-batch-read-only";
    pub const BATCH_DEFERRABLE: &str = "neon-batch-deferrable";
    pub const REQUEST_ID: &str = "neon-request-id";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsolationLevel {
    ReadUncommitted,
    ReadCommitted,
    RepeatableRead,
    Serializable,
}

impl IsolationLevel {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ReadUncommitted" => Some(Self::ReadUncommitted),
            "ReadCommitted" => Some(Self::ReadCommitted),
            "RepeatableRead" => Some(Self::RepeatableRead),
            "Serializable" => Some(Self::Serializable),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadUncommitted => "ReadUncommitted",
            Self::ReadCommitted => "ReadCommitted",
            Self::RepeatableRead => "RepeatableRead",
            Self::Serializable => "Serializable",
        }
    }

    pub fn sql(self) -> &'static str {
        match self {
            Self::ReadUncommitted => "READ UNCOMMITTED",
            Self::ReadCommitted => "READ COMMITTED",
            Self::RepeatableRead => "REPEATABLE READ",
            Self::Serializable => "SERIALIZABLE",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NeonHeaders {
    pub raw_text_output: bool,
    pub array_mode: bool,
    pub isolation_level: Option<IsolationLevel>,
    pub read_only: bool,
    pub deferrable: bool,
    pub pool_opt_in: bool,
}

impl NeonHeaders {
    pub fn from_header_map(headers: &HeaderMap) -> Result<Self, String> {
        let is_true = |name: &str| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        };

        let isolation_level = match headers.get(neon_header_names::BATCH_ISOLATION_LEVEL) {
            Some(v) => {
                let s = v.to_str().map_err(|_| "invalid isolation level header")?;
                Some(
                    IsolationLevel::parse(s)
                        .ok_or_else(|| format!("invalid isolation level: {s}"))?,
                )
            }
            None => None,
        };

        Ok(Self {
            raw_text_output: is_true(neon_header_names::RAW_TEXT_OUTPUT),
            array_mode: is_true(neon_header_names::ARRAY_MODE),
            isolation_level,
            read_only: is_true(neon_header_names::BATCH_READ_ONLY),
            deferrable: is_true(neon_header_names::BATCH_DEFERRABLE),
            pool_opt_in: is_true(neon_header_names::POOL_OPT_IN),
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NeonQuery {
    pub query: String,
    #[serde(default)]
    pub params: Vec<Value>,
    #[serde(default)]
    pub array_mode: Option<bool>,
}

impl NeonQuery {
    pub fn pg_params(&self) -> Vec<PgTextParam> {
        json_params_to_pg_text(&self.params)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct NeonBatch {
    pub queries: Vec<NeonQuery>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum NeonPayload {
    Single(NeonQuery),
    Batch(NeonBatch),
}

#[derive(Debug, Clone)]
pub struct BatchOptions {
    pub isolation_level: Option<IsolationLevel>,
    pub read_only: bool,
    pub deferrable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NeonField {
    pub name: String,
    #[serde(rename = "dataTypeID")]
    pub data_type_id: u32,
    #[serde(rename = "tableID")]
    pub table_id: u32,
    #[serde(rename = "columnID")]
    pub column_id: i16,
    #[serde(rename = "dataTypeSize")]
    pub data_type_size: i16,
    #[serde(rename = "dataTypeModifier")]
    pub data_type_modifier: i32,
    pub format: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NeonQueryResult {
    pub fields: Vec<NeonField>,
    pub rows: Vec<Value>,
    pub command: String,
    pub row_count: Option<i64>,
    pub row_as_array: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeonBatchResult {
    pub results: Vec<NeonQueryResult>,
}

/// Neon-compatible error body (HTTP 400).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NeonErrorBody {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_position: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#where: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub constraint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routine: Option<String>,
}
