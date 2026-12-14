use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

/// One metric from an optional gateway `Server-Timing` response header.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerTimingEntry {
    pub name: String,
    /// Duration in milliseconds when present (`dur=`).
    pub dur_ms: Option<f64>,
}

/// Optional per-request diagnostics (does not change query return types).
#[derive(Debug, Clone)]
pub struct RequestDiagnostics {
    pub client_duration: Duration,
    pub response_bytes: usize,
    /// `Some(n)` when the request was an atomic batch of `n` statements.
    pub batch_size: Option<usize>,
    /// Raw `Server-Timing` header value when the gateway emitted one.
    pub server_timing: Option<String>,
    pub server_timing_entries: Vec<ServerTimingEntry>,
}

/// Callback invoked after each successful or failed HTTP round-trip completes
/// enough to observe timing (including after HTTP errors with a body).
pub type DiagnosticsHook = Arc<dyn Fn(&RequestDiagnostics) + Send + Sync>;

/// Parse a W3C `Server-Timing` header value into named entries.
pub fn parse_server_timing(header: &str) -> Vec<ServerTimingEntry> {
    let mut out = Vec::new();
    for part in header.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let mut name = String::new();
        let mut dur_ms = None;
        for (i, token) in part.split(';').enumerate() {
            let token = token.trim();
            if i == 0 {
                name = token.to_string();
                continue;
            }
            if let Some(rest) = token.strip_prefix("dur=") {
                if let Ok(v) = rest.parse::<f64>() {
                    dur_ms = Some(v);
                }
            }
        }
        if !name.is_empty() {
            out.push(ServerTimingEntry { name, dur_ms });
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsolationLevel {
    ReadUncommitted,
    ReadCommitted,
    RepeatableRead,
    Serializable,
}

impl IsolationLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadUncommitted => "ReadUncommitted",
            Self::ReadCommitted => "ReadCommitted",
            Self::RepeatableRead => "RepeatableRead",
            Self::Serializable => "Serializable",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct QueryOptions {
    pub array_mode: bool,
    pub timeout: Option<Duration>,
}

#[derive(Debug, Clone, Default)]
pub struct BatchOptions {
    pub isolation_level: Option<IsolationLevel>,
    pub read_only: Option<bool>,
    pub deferrable: Option<bool>,
    pub array_mode: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub name: String,
    #[serde(rename = "dataTypeID")]
    pub data_type_id: u32,
    #[serde(rename = "tableID")]
    pub table_id: Option<u32>,
    #[serde(rename = "columnID")]
    pub column_id: Option<i16>,
    #[serde(rename = "dataTypeSize")]
    pub data_type_size: Option<i16>,
    #[serde(rename = "dataTypeModifier")]
    pub data_type_modifier: Option<i32>,
    pub format: Option<String>,
}

/// Object row keyed by column name.
pub type Row = BTreeMap<String, Value>;

#[derive(Debug, Clone)]
pub struct QueryResult {
    pub fields: Vec<Field>,
    pub rows: Vec<Row>,
    pub array_rows: Option<Vec<Vec<Value>>>,
    pub command: String,
    pub row_count: Option<i64>,
    pub row_as_array: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SingleResponse {
    pub fields: Vec<Field>,
    pub rows: Vec<Value>,
    pub command: String,
    pub row_count: Option<i64>,
    #[serde(default)]
    pub row_as_array: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct BatchResponse {
    pub results: Vec<SingleResponse>,
}

impl SingleResponse {
    pub fn into_result(self, prefer_array: bool) -> QueryResult {
        let mut array_rows = None;
        let rows = if self.row_as_array {
            let arrays: Vec<Vec<Value>> = self
                .rows
                .iter()
                .map(|row| match row {
                    Value::Array(a) => a.clone(),
                    other => vec![other.clone()],
                })
                .collect();
            if prefer_array {
                array_rows = Some(arrays.clone());
            }
            arrays
                .into_iter()
                .map(|arr| {
                    let mut map = BTreeMap::new();
                    for (i, field) in self.fields.iter().enumerate() {
                        map.insert(
                            field.name.clone(),
                            coerce_cell(
                                arr.get(i).cloned().unwrap_or(Value::Null),
                                field.data_type_id,
                            ),
                        );
                    }
                    map
                })
                .collect()
        } else {
            self.rows
                .into_iter()
                .filter_map(|row| {
                    row.as_object().map(|o| {
                        o.iter()
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect::<BTreeMap<_, _>>()
                    })
                })
                .collect()
        };

        QueryResult {
            fields: self.fields,
            rows,
            array_rows,
            command: self.command,
            row_count: self.row_count,
            row_as_array: prefer_array,
        }
    }
}

fn coerce_cell(value: Value, oid: u32) -> Value {
    let Value::String(s) = value else {
        return value;
    };
    match oid {
        16 => Value::Bool(s == "t" || s == "true"),
        20 | 21 | 23 => s
            .parse::<i64>()
            .map(|n| Value::Number(n.into()))
            .unwrap_or(Value::String(s)),
        700 | 701 => s
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .unwrap_or(Value::String(s)),
        114 | 3802 => serde_json::from_str(&s).unwrap_or(Value::String(s)),
        _ => Value::String(s),
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NeonErrorBody {
    pub message: String,
    pub severity: Option<String>,
    pub code: Option<String>,
    pub detail: Option<String>,
    pub hint: Option<String>,
    pub position: Option<String>,
    pub schema: Option<String>,
    pub table: Option<String>,
    pub column: Option<String>,
    pub constraint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DbError {
    pub message: String,
    pub severity: Option<String>,
    pub code: Option<String>,
    pub detail: Option<String>,
    pub hint: Option<String>,
    pub position: Option<String>,
    pub schema: Option<String>,
    pub table: Option<String>,
    pub column: Option<String>,
    pub constraint: Option<String>,
}

impl From<NeonErrorBody> for DbError {
    fn from(b: NeonErrorBody) -> Self {
        Self {
            message: b.message,
            severity: b.severity,
            code: b.code,
            detail: b.detail,
            hint: b.hint,
            position: b.position,
            schema: b.schema,
            table: b.table,
            column: b.column,
            constraint: b.constraint,
        }
    }
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.code {
            Some(code) => write!(f, "{} ({})", self.message, code),
            None => write!(f, "{}", self.message),
        }
    }
}

impl std::error::Error for DbError {}
