use std::io::Write;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use httpgres_protocol::{NeonField, NeonQueryResult};
use serde_json::{Number, Value};
use tokio_postgres::types::{FromSql, Kind, Type, WrongType};
use tokio_postgres::{Column, Row};
use uuid::Uuid;

use crate::bounded::{map_bounded_io, map_json_write, BoundedWrite};

/// Wire response shape selected before execute — one final encoding pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseFormat {
    /// Neon `/sql` envelope: fields, rows, command, rowCount, rowAsArray.
    Neon,
    /// Native `/v1/query` envelope: rows (objects), rowCount, command, fields.
    Native,
}

pub fn result_from_rows(
    columns: &[Column],
    rows: &[Row],
    command_tag: &str,
    array_mode: bool,
    raw_text_output: bool,
) -> Result<NeonQueryResult, String> {
    Ok(result_from_rows_encoded(
        columns,
        rows,
        command_tag,
        array_mode,
        raw_text_output,
        usize::MAX,
        true,
        ResponseFormat::Neon,
    )?
    .result)
}

/// Query result plus protocol-specific JSON written in a single pass.
pub struct EncodedQuery {
    pub result: NeonQueryResult,
    pub json: Vec<u8>,
}

/// Encode rows into a Neon JSON document while enforcing `max_response_bytes`
/// against the final buffer length (no separate size-only serialise pass).
pub fn result_from_rows_bounded(
    columns: &[Column],
    rows: &[Row],
    command_tag: &str,
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
) -> Result<NeonQueryResult, String> {
    Ok(result_from_rows_encoded(
        columns,
        rows,
        command_tag,
        array_mode,
        raw_text_output,
        max_response_bytes,
        true,
        ResponseFormat::Neon,
    )?
    .result)
}

/// Single-pass protocol JSON encode + structured result (from an in-memory slice).
#[allow(clippy::too_many_arguments)]
pub fn result_from_rows_encoded(
    columns: &[Column],
    rows: &[Row],
    command_tag: &str,
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    retain_rows: bool,
    format: ResponseFormat,
) -> Result<EncodedQuery, String> {
    let mut enc = FormatRowEncoder::begin(
        columns,
        array_mode,
        raw_text_output,
        max_response_bytes,
        retain_rows,
        format,
    )?;
    for row in rows {
        enc.push_row(row)?;
    }
    // Prefer the provided command tag (includes verb); fall back to counted tag.
    let (command, row_count) = parse_command_tag(command_tag);
    enc.finish_with_command(command, row_count)
}

#[derive(Debug)]
pub enum StreamEncodeError {
    TooLarge,
    Db(tokio_postgres::Error),
    Encode(String),
}

impl From<String> for StreamEncodeError {
    fn from(value: String) -> Self {
        if value == "response too large" {
            Self::TooLarge
        } else {
            Self::Encode(value)
        }
    }
}

/// Encode protocol JSON incrementally from a PostgreSQL row stream (no `Vec<Row>`).
#[allow(clippy::too_many_arguments)]
pub async fn encode_from_row_stream<S>(
    columns: &[Column],
    stream: S,
    query: &str,
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    retain_rows: bool,
    format: ResponseFormat,
) -> Result<EncodedQuery, StreamEncodeError>
where
    S: futures_util::Stream<Item = Result<Row, tokio_postgres::Error>>,
{
    use futures_util::StreamExt;
    use std::pin::pin;

    let mut stream = pin!(stream);
    let mut enc = FormatRowEncoder::begin(
        columns,
        array_mode,
        raw_text_output,
        max_response_bytes,
        retain_rows,
        format,
    )?;
    while let Some(item) = stream.as_mut().next().await {
        let row = item.map_err(StreamEncodeError::Db)?;
        if let Err(e) = enc.push_row(&row) {
            // Drain remaining rows so the connection stays usable for pooling.
            while let Some(next) = stream.as_mut().next().await {
                let _ = next;
            }
            return Err(e.into());
        }
    }
    let n = enc.row_count();
    let tag = command_tag_for_query(query, n);
    let (command, row_count) = parse_command_tag(&tag);
    enc.finish_with_command(command, row_count)
        .map_err(StreamEncodeError::from)
}

pub(crate) fn command_tag_for_query(query: &str, n: u64) -> String {
    let trimmed = query.trim_start().trim_start_matches('(');
    let first = trimmed
        .split_whitespace()
        .next()
        .unwrap_or("SELECT")
        .trim_matches(|c: char| c == '(' || c == ';')
        .to_ascii_uppercase();
    match first.as_str() {
        "SELECT" | "WITH" | "SHOW" | "EXPLAIN" | "VALUES" | "TABLE" => format!("SELECT {n}"),
        "INSERT" => format!("INSERT 0 {n}"),
        "UPDATE" => format!("UPDATE {n}"),
        "DELETE" => format!("DELETE {n}"),
        "MERGE" => format!("MERGE {n}"),
        "MOVE" => format!("MOVE {n}"),
        "FETCH" => format!("FETCH {n}"),
        "COPY" => format!("COPY {n}"),
        other => other.to_string(),
    }
}

/// Precomputed per-column encode plan (avoids re-matching OID/kind each row).
#[derive(Clone)]
struct ColumnEncoder {
    name: String,
    ty: Type,
    kind: ColumnEncodeKind,
}

#[derive(Clone, Copy, Debug)]
enum ColumnEncodeKind {
    Bool,
    Int2,
    Int4,
    Int8,
    Float4,
    Float8,
    Textual,
    Numeric,
    Uuid,
    Json,
    Timestamptz,
    Timestamp,
    Date,
    Bytea,
    /// Arrays / ranges / domains / unknowns — fall back to [`encode_row_value`].
    Other,
}

fn column_encode_kind(ty: &Type) -> ColumnEncodeKind {
    match ty.kind() {
        Kind::Array(_)
        | Kind::Enum(_)
        | Kind::Domain(_)
        | Kind::Range(_)
        | Kind::Multirange(_)
        | Kind::Composite(_) => return ColumnEncodeKind::Other,
        _ => {}
    }
    match ty.oid() {
        16 => ColumnEncodeKind::Bool,
        17 => ColumnEncodeKind::Bytea,
        21 => ColumnEncodeKind::Int2,
        23 => ColumnEncodeKind::Int4,
        20 => ColumnEncodeKind::Int8,
        700 => ColumnEncodeKind::Float4,
        701 => ColumnEncodeKind::Float8,
        25 | 1043 | 19 | 18 | 1042 => ColumnEncodeKind::Textual,
        1700 => ColumnEncodeKind::Numeric,
        2950 => ColumnEncodeKind::Uuid,
        114 | 3802 => ColumnEncodeKind::Json,
        1184 => ColumnEncodeKind::Timestamptz,
        1114 => ColumnEncodeKind::Timestamp,
        1082 => ColumnEncodeKind::Date,
        _ => ColumnEncodeKind::Other,
    }
}

struct FormatRowEncoder {
    fields: Vec<NeonField>,
    columns: Vec<ColumnEncoder>,
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
    retain_rows: bool,
    format: ResponseFormat,
    buf: Vec<u8>,
    out_rows: Vec<Value>,
    rows_seen: u64,
}

impl FormatRowEncoder {
    fn begin(
        columns: &[Column],
        array_mode: bool,
        raw_text_output: bool,
        max_response_bytes: usize,
        retain_rows: bool,
        format: ResponseFormat,
    ) -> Result<Self, String> {
        let fields: Vec<NeonField> = columns
            .iter()
            .map(|c| NeonField {
                name: c.name().to_string(),
                data_type_id: c.type_().oid(),
                table_id: c.table_oid().unwrap_or(0),
                column_id: c.column_id().unwrap_or(0),
                data_type_size: type_size(c.type_()),
                data_type_modifier: c.type_modifier(),
                format: "text".to_string(),
            })
            .collect();
        let col_encoders: Vec<ColumnEncoder> = columns
            .iter()
            .map(|c| {
                let ty = c.type_().clone();
                ColumnEncoder {
                    name: c.name().to_string(),
                    kind: column_encode_kind(&ty),
                    ty,
                }
            })
            .collect();

        let mut buf = Vec::with_capacity(256);
        {
            let mut w = BoundedWrite::new(&mut buf, max_response_bytes);
            match format {
                ResponseFormat::Neon => {
                    w.write_all(br#"{"fields":"#).map_err(map_bounded_io)?;
                    serde_json::to_writer(&mut w, &fields).map_err(map_json_write)?;
                    w.write_all(br#","rows":["#).map_err(map_bounded_io)?;
                }
                ResponseFormat::Native => {
                    // Native envelope leads with rows; fields are written at finish.
                    w.write_all(br#"{"rows":["#).map_err(map_bounded_io)?;
                }
            }
        }

        Ok(Self {
            fields,
            columns: col_encoders,
            // Native wire format always uses object rows.
            array_mode: match format {
                ResponseFormat::Native => false,
                ResponseFormat::Neon => array_mode,
            },
            raw_text_output,
            max_response_bytes,
            retain_rows,
            format,
            buf,
            out_rows: Vec::new(),
            rows_seen: 0,
        })
    }

    fn row_count(&self) -> u64 {
        self.rows_seen
    }

    fn push_row(&mut self, row: &Row) -> Result<(), String> {
        if self.rows_seen > 0 {
            if self.buf.len().saturating_add(1) > self.max_response_bytes {
                return Err("response too large".into());
            }
            self.buf.push(b',');
        }
        if self.retain_rows {
            let col_names: Vec<String> = self.columns.iter().map(|c| c.name.clone()).collect();
            let col_types: Vec<Type> = self.columns.iter().map(|c| c.ty.clone()).collect();
            let encoded = encode_row_with_meta(
                row,
                self.columns.len(),
                &col_names,
                &col_types,
                self.array_mode,
                self.raw_text_output,
            )?;
            {
                let mut w = BoundedWrite::new(&mut self.buf, self.max_response_bytes);
                serde_json::to_writer(&mut w, &encoded).map_err(map_json_write)?;
            }
            self.out_rows.push(encoded);
        } else {
            // Direct PG→JSON into the response buffer (no serde_json::Value row).
            let mut w = BoundedWrite::new(&mut self.buf, self.max_response_bytes);
            write_row_direct(
                &mut w,
                row,
                &self.columns,
                self.array_mode,
                self.raw_text_output,
            )?;
        }
        self.rows_seen = self.rows_seen.saturating_add(1);
        Ok(())
    }

    fn finish_with_command(
        mut self,
        command: String,
        row_count: Option<i64>,
    ) -> Result<EncodedQuery, String> {
        {
            let mut w = BoundedWrite::new(&mut self.buf, self.max_response_bytes);
            match self.format {
                ResponseFormat::Neon => {
                    w.write_all(br#"],"command":"#).map_err(map_bounded_io)?;
                    serde_json::to_writer(&mut w, &command).map_err(map_json_write)?;
                    w.write_all(br#","rowCount":"#).map_err(map_bounded_io)?;
                    match row_count {
                        Some(n) => write!(&mut w, "{n}").map_err(map_bounded_io)?,
                        None => w.write_all(b"null").map_err(map_bounded_io)?,
                    }
                    w.write_all(br#","rowAsArray":"#).map_err(map_bounded_io)?;
                    w.write_all(if self.array_mode { b"true" } else { b"false" })
                        .map_err(map_bounded_io)?;
                    w.write_all(b"}").map_err(map_bounded_io)?;
                }
                ResponseFormat::Native => {
                    w.write_all(br#"],"rowCount":"#).map_err(map_bounded_io)?;
                    match row_count {
                        Some(n) => write!(&mut w, "{n}").map_err(map_bounded_io)?,
                        None => w.write_all(b"null").map_err(map_bounded_io)?,
                    }
                    w.write_all(br#","command":"#).map_err(map_bounded_io)?;
                    serde_json::to_writer(&mut w, &command).map_err(map_json_write)?;
                    w.write_all(br#","fields":"#).map_err(map_bounded_io)?;
                    serde_json::to_writer(&mut w, &self.fields).map_err(map_json_write)?;
                    w.write_all(b"}").map_err(map_bounded_io)?;
                }
            }
        }
        Ok(EncodedQuery {
            result: NeonQueryResult {
                fields: self.fields,
                rows: self.out_rows,
                command,
                row_count,
                row_as_array: self.array_mode,
            },
            json: self.buf,
        })
    }
}

fn write_row_direct(
    w: &mut BoundedWrite<'_>,
    row: &Row,
    columns: &[ColumnEncoder],
    array_mode: bool,
    raw_text_output: bool,
) -> Result<(), String> {
    if array_mode {
        w.write_all(b"[").map_err(map_bounded_io)?;
        for (i, col) in columns.iter().enumerate() {
            if i > 0 {
                w.write_all(b",").map_err(map_bounded_io)?;
            }
            write_cell_direct(w, row, i, col, raw_text_output)?;
        }
        w.write_all(b"]").map_err(map_bounded_io)?;
    } else {
        w.write_all(b"{").map_err(map_bounded_io)?;
        for (i, col) in columns.iter().enumerate() {
            if i > 0 {
                w.write_all(b",").map_err(map_bounded_io)?;
            }
            serde_json::to_writer(&mut *w, &col.name).map_err(|e| e.to_string())?;
            w.write_all(b":").map_err(map_bounded_io)?;
            write_cell_direct(w, row, i, col, raw_text_output)?;
        }
        w.write_all(b"}").map_err(map_bounded_io)?;
    }
    Ok(())
}

fn write_cell_direct(
    w: &mut BoundedWrite<'_>,
    row: &Row,
    idx: usize,
    col: &ColumnEncoder,
    raw_text_output: bool,
) -> Result<(), String> {
    // Hot path: write scalars without building serde_json::Value.
    match col.kind {
        ColumnEncodeKind::Bool => {
            let v: Option<bool> = row.try_get(idx).map_err(|e| e.to_string())?;
            match v {
                None => w.write_all(b"null").map_err(map_bounded_io)?,
                Some(b) if raw_text_output => {
                    serde_json::to_writer(&mut *w, if b { "t" } else { "f" })
                        .map_err(|e| e.to_string())?;
                }
                Some(b) => w
                    .write_all(if b { b"true" } else { b"false" })
                    .map_err(map_bounded_io)?,
            }
        }
        ColumnEncodeKind::Int2 => {
            let v: Option<i16> = row.try_get(idx).map_err(|e| e.to_string())?;
            match v {
                None => w.write_all(b"null").map_err(map_bounded_io)?,
                Some(n) if raw_text_output => {
                    serde_json::to_writer(&mut *w, &itoa_i64(i64::from(n)))
                        .map_err(|e| e.to_string())?;
                }
                Some(n) => write!(w, "{n}").map_err(map_bounded_io)?,
            }
        }
        ColumnEncodeKind::Int4 => {
            let v: Option<i32> = row.try_get(idx).map_err(|e| e.to_string())?;
            match v {
                None => w.write_all(b"null").map_err(map_bounded_io)?,
                Some(n) if raw_text_output => {
                    serde_json::to_writer(&mut *w, &itoa_i64(i64::from(n)))
                        .map_err(|e| e.to_string())?;
                }
                Some(n) => write!(w, "{n}").map_err(map_bounded_io)?,
            }
        }
        ColumnEncodeKind::Int8 => {
            let v: Option<i64> = row.try_get(idx).map_err(|e| e.to_string())?;
            match v {
                None => w.write_all(b"null").map_err(map_bounded_io)?,
                Some(n) => {
                    serde_json::to_writer(&mut *w, &itoa_i64(n)).map_err(|e| e.to_string())?;
                }
            }
        }
        ColumnEncodeKind::Textual | ColumnEncodeKind::Numeric | ColumnEncodeKind::Uuid => {
            // Reuse Value path for escaping correctness on text-like types.
            let val = encode_row_value(row, idx, &col.ty, raw_text_output)?;
            serde_json::to_writer(&mut *w, &val).map_err(|e| e.to_string())?;
        }
        _ => {
            let val = encode_row_value(row, idx, &col.ty, raw_text_output)?;
            serde_json::to_writer(&mut *w, &val).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn encode_row_with_meta(
    row: &Row,
    columns_len: usize,
    col_names: &[String],
    col_types: &[Type],
    array_mode: bool,
    raw_text_output: bool,
) -> Result<Value, String> {
    debug_assert_eq!(columns_len, col_names.len());
    debug_assert_eq!(columns_len, col_types.len());
    if array_mode {
        let mut arr = Vec::with_capacity(columns_len);
        for (i, ty) in col_types.iter().enumerate().take(columns_len) {
            arr.push(encode_row_value(row, i, ty, raw_text_output)?);
        }
        Ok(Value::Array(arr))
    } else {
        let mut map = serde_json::Map::new();
        for (i, (name, ty)) in col_names
            .iter()
            .zip(col_types.iter())
            .enumerate()
            .take(columns_len)
        {
            map.insert(name.clone(), encode_row_value(row, i, ty, raw_text_output)?);
        }
        Ok(Value::Object(map))
    }
}

/// Encode a native `/v1/query` envelope from an existing result without cloning
/// object rows (array-mode results are converted once).
pub fn encode_native_json(result: &NeonQueryResult) -> Result<Vec<u8>, String> {
    use std::io::Write;

    let owned_rows: Option<Vec<Value>> = if result.row_as_array {
        Some(
            result
                .rows
                .iter()
                .map(|row| match row {
                    Value::Array(arr) => {
                        let mut map = serde_json::Map::new();
                        for (i, field) in result.fields.iter().enumerate() {
                            map.insert(
                                field.name.clone(),
                                arr.get(i).cloned().unwrap_or(Value::Null),
                            );
                        }
                        Value::Object(map)
                    }
                    other => other.clone(),
                })
                .collect(),
        )
    } else {
        None
    };
    let rows: &[Value] = match &owned_rows {
        Some(v) => v.as_slice(),
        None => result.rows.as_slice(),
    };

    let mut buf = Vec::with_capacity(64 + rows.len().saturating_mul(32));
    buf.extend_from_slice(br#"{"rows":"#);
    serde_json::to_writer(&mut buf, rows).map_err(|e| e.to_string())?;
    buf.extend_from_slice(br#","rowCount":"#);
    match result.row_count {
        Some(n) => write!(&mut buf, "{n}").map_err(|e| e.to_string())?,
        None => buf.extend_from_slice(b"null"),
    }
    buf.extend_from_slice(br#","command":"#);
    serde_json::to_writer(&mut buf, &result.command).map_err(|e| e.to_string())?;
    buf.extend_from_slice(br#","fields":"#);
    serde_json::to_writer(&mut buf, &result.fields).map_err(|e| e.to_string())?;
    buf.push(b'}');
    Ok(buf)
}

pub fn encode_row_value(
    row: &Row,
    idx: usize,
    ty: &Type,
    raw_text_output: bool,
) -> Result<Value, String> {
    match ty.kind() {
        Kind::Array(inner) => return encode_array(row, idx, inner, raw_text_output),
        Kind::Enum(_) => {
            let v: Option<PgTextBytes> = row.try_get(idx).map_err(|e| e.to_string())?;
            return Ok(match v {
                None => Value::Null,
                Some(t) => Value::String(t.0),
            });
        }
        Kind::Domain(inner) => return encode_row_value(row, idx, inner, raw_text_output),
        Kind::Range(inner) => {
            let v: Option<PgRangeText> = row.try_get(idx).map_err(|e| e.to_string())?;
            return Ok(match v {
                None => Value::Null,
                Some(r) => Value::String(format_range_text(&r, inner)),
            });
        }
        Kind::Multirange(_) | Kind::Composite(_) => {
            let v: Option<PgRawBytes> = row.try_get(idx).map_err(|e| e.to_string())?;
            return Ok(match v {
                None => Value::Null,
                // Best-effort: hex until a dedicated composite/multirange formatter lands.
                Some(b) => Value::String(bytea_to_pg_text(&b.0)),
            });
        }
        _ => {}
    }

    match ty.oid() {
        16 => {
            // bool
            let v: Option<bool> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(b) if raw_text_output => Value::String(if b { "t" } else { "f" }.into()),
                Some(b) => Value::Bool(b),
            })
        }
        17 => {
            // bytea
            let v: Option<Vec<u8>> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(b) => Value::String(bytea_to_pg_text(&b)),
            })
        }
        21 => {
            // int2
            let v: Option<i16> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(n) if raw_text_output => Value::String(itoa_i64(i64::from(n))),
                Some(n) => Value::Number(Number::from(n)),
            })
        }
        23 => {
            // int4
            let v: Option<i32> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(n) if raw_text_output => Value::String(itoa_i64(i64::from(n))),
                Some(n) => Value::Number(Number::from(n)),
            })
        }
        20 => {
            // int8 — JSON number is not lossless for the full i64 range
            let v: Option<i64> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(n) => Value::String(itoa_i64(n)),
            })
        }
        700 => {
            // float4
            let v: Option<f32> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(n) if raw_text_output => Value::String(float32_to_pg_text(n)),
                Some(n) if n.is_finite() => number_from_f64(f64::from(n)),
                Some(n) => Value::String(float32_to_pg_text(n)),
            })
        }
        701 => {
            // float8
            let v: Option<f64> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(n) if raw_text_output => Value::String(float_to_pg_text(n)),
                Some(n) if n.is_finite() => number_from_f64(n),
                Some(n) => Value::String(float_to_pg_text(n)),
            })
        }
        1700 => {
            // numeric — always string for lossless JSON
            let v: Option<PgNumeric> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(n) => Value::String(n.0),
            })
        }
        25 | 1043 | 1042 | 19 | 26 | 2278 => {
            // text, varchar, bpchar, name, oid (as text via string), void
            if ty.oid() == 26 {
                let v: Option<u32> = row.try_get(idx).map_err(|e| e.to_string())?;
                return Ok(match v {
                    None => Value::Null,
                    Some(n) if raw_text_output => Value::String(itoa_u64(u64::from(n))),
                    Some(n) => Value::Number(Number::from(n)),
                });
            }
            let v: Option<String> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(s) => Value::String(s),
            })
        }
        2950 => {
            // uuid
            let v: Option<Uuid> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(u) => Value::String(u.to_string()),
            })
        }
        1082 => {
            // date
            let v: Option<NaiveDate> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(d) => Value::String(d.format("%Y-%m-%d").to_string()),
            })
        }
        1083 => {
            // time
            let v: Option<chrono::NaiveTime> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(t) => Value::String(
                    t.format("%H:%M:%S%.6f")
                        .to_string()
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_string(),
                ),
            })
        }
        1114 => {
            // timestamp (without time zone)
            let v: Option<NaiveDateTime> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(ts) => Value::String(format_timestamp_naive(ts)),
            })
        }
        1184 => {
            // timestamptz
            let v: Option<DateTime<Utc>> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(ts) => Value::String(format_timestamptz(ts)),
            })
        }
        1186 => {
            // interval
            let v: Option<PgInterval> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(i) => Value::String(i.0),
            })
        }
        114 | 3802 => {
            // json / jsonb
            let v: Option<Value> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(j) if raw_text_output => Value::String(j.to_string()),
                Some(j) => j,
            })
        }
        _ => {
            // Prefer text-ish extraction for remaining simple types.
            if let Ok(v) = row.try_get::<_, Option<String>>(idx) {
                return Ok(match v {
                    None => Value::Null,
                    Some(s) if raw_text_output => Value::String(s),
                    Some(s) => Value::String(s),
                });
            }
            if let Ok(v) = row.try_get::<_, Option<PgTextBytes>>(idx) {
                return Ok(match v {
                    None => Value::Null,
                    Some(t) => Value::String(t.0),
                });
            }
            Err(format!(
                "unsupported PostgreSQL type {} (oid {})",
                ty.name(),
                ty.oid()
            ))
        }
    }
}

fn encode_array(
    row: &Row,
    idx: usize,
    inner: &Type,
    raw_text_output: bool,
) -> Result<Value, String> {
    // Always emit JSON arrays of element JSON values (raw text cells when requested).
    match inner.oid() {
        16 => encode_vec_opt::<bool, _>(row, idx, raw_text_output, |b| {
            if raw_text_output {
                Value::String(if b { "t" } else { "f" }.into())
            } else {
                Value::Bool(b)
            }
        }),
        21 => encode_vec_opt::<i16, _>(row, idx, raw_text_output, |n| {
            if raw_text_output {
                Value::String(itoa_i64(i64::from(n)))
            } else {
                Value::Number(Number::from(n))
            }
        }),
        23 => encode_vec_opt::<i32, _>(row, idx, raw_text_output, |n| {
            if raw_text_output {
                Value::String(itoa_i64(i64::from(n)))
            } else {
                Value::Number(Number::from(n))
            }
        }),
        20 => encode_vec_opt::<i64, _>(row, idx, raw_text_output, |n| Value::String(itoa_i64(n))),
        700 => encode_vec_opt::<f32, _>(row, idx, raw_text_output, |n| {
            if raw_text_output || !n.is_finite() {
                Value::String(float32_to_pg_text(n))
            } else {
                number_from_f64(f64::from(n))
            }
        }),
        701 => encode_vec_opt::<f64, _>(row, idx, raw_text_output, |n| {
            if raw_text_output || !n.is_finite() {
                Value::String(float_to_pg_text(n))
            } else {
                number_from_f64(n)
            }
        }),
        25 | 1043 | 1042 | 19 => {
            encode_vec_opt::<String, _>(row, idx, raw_text_output, Value::String)
        }
        2950 => {
            encode_vec_opt::<Uuid, _>(row, idx, raw_text_output, |u| Value::String(u.to_string()))
        }
        1700 => encode_vec_opt::<PgNumeric, _>(row, idx, raw_text_output, |n| Value::String(n.0)),
        _ => {
            let v: Option<PgRawBytes> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(b) => Value::String(bytea_to_pg_text(&b.0)),
            })
        }
    }
}

fn encode_vec_opt<T, F>(
    row: &Row,
    idx: usize,
    _raw_text_output: bool,
    map: F,
) -> Result<Value, String>
where
    T: for<'a> FromSql<'a> + Send + Sync,
    F: Fn(T) -> Value,
{
    let v: Option<Vec<Option<T>>> = row.try_get(idx).map_err(|e| e.to_string())?;
    Ok(match v {
        None => Value::Null,
        Some(items) => Value::Array(
            items
                .into_iter()
                .map(|item| match item {
                    None => Value::Null,
                    Some(x) => map(x),
                })
                .collect(),
        ),
    })
}

#[inline]
fn itoa_i64(n: i64) -> String {
    let mut buf = itoa::Buffer::new();
    buf.format(n).to_string()
}

#[inline]
fn itoa_u64(n: u64) -> String {
    let mut buf = itoa::Buffer::new();
    buf.format(n).to_string()
}

#[inline]
fn number_from_f64(n: f64) -> Value {
    Number::from_f64(n)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

fn bytea_to_pg_text(b: &[u8]) -> String {
    let mut out = String::with_capacity(2 + b.len() * 2);
    out.push_str("\\x");
    for byte in b {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

const HEX: &[u8; 16] = b"0123456789abcdef";

fn float_to_pg_text(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n.is_sign_negative() {
            "-Infinity".into()
        } else {
            "Infinity".into()
        }
    } else {
        let s = n.to_string();
        if !s.contains('.') && !s.contains('e') && !s.contains('E') {
            format!("{s}.0")
        } else {
            s
        }
    }
}

fn float32_to_pg_text(n: f32) -> String {
    float_to_pg_text(f64::from(n))
}

fn format_timestamp_naive(ts: NaiveDateTime) -> String {
    let base = ts.format("%Y-%m-%d %H:%M:%S").to_string();
    let nanos = ts.and_utc().timestamp_subsec_micros();
    if nanos == 0 {
        base
    } else {
        format!("{base}.{nanos:06}")
            .trim_end_matches('0')
            .to_string()
    }
}

fn format_timestamptz(ts: DateTime<Utc>) -> String {
    // Match common Postgres text: "YYYY-MM-DD HH:MM:SS.US+00"
    let base = ts.format("%Y-%m-%d %H:%M:%S").to_string();
    let micros = ts.timestamp_subsec_micros();
    if micros == 0 {
        format!("{base}+00")
    } else {
        let frac = format!("{micros:06}").trim_end_matches('0').to_string();
        format!("{base}.{frac}+00")
    }
}

fn type_size(ty: &Type) -> i16 {
    match ty.oid() {
        16 => 1,
        17 | 25 | 1043 | 1042 | 19 | 114 | 3802 | 1700 | 2950 | 1186 => -1,
        21 => 2,
        23 | 700 | 1082 => 4,
        20 | 701 | 1114 | 1184 => 8,
        1083 => 8,
        _ => match ty.kind() {
            Kind::Array(_) => -1,
            _ => -1,
        },
    }
}

fn parse_command_tag(tag: &str) -> (String, Option<i64>) {
    let mut parts = tag.split(' ');
    let command = parts.next().unwrap_or("").to_string();
    let count = if command == "INSERT" {
        parts.nth(1)
    } else {
        parts.next()
    }
    .and_then(|s| s.parse::<i64>().ok());
    (command, count)
}

/// Enum labels (and other text-shaped binary payloads).
struct PgTextBytes(String);

impl<'a> FromSql<'a> for PgTextBytes {
    fn from_sql(
        _ty: &Type,
        raw: &'a [u8],
    ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        Ok(PgTextBytes(String::from_utf8(raw.to_vec())?))
    }

    fn accepts(ty: &Type) -> bool {
        matches!(ty.kind(), Kind::Enum(_))
            || matches!(
                ty.oid(),
                25 | 1043 | 1042 | 19 | 18 // text-ish + char
            )
    }
}

struct PgRawBytes(Vec<u8>);

impl<'a> FromSql<'a> for PgRawBytes {
    fn from_sql(
        _ty: &Type,
        raw: &'a [u8],
    ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        Ok(PgRawBytes(raw.to_vec()))
    }

    fn accepts(_ty: &Type) -> bool {
        true
    }
}

struct PgRangeText {
    empty: bool,
    lower: Option<(bool, Vec<u8>)>, // inclusive, raw
    upper: Option<(bool, Vec<u8>)>,
}

impl<'a> FromSql<'a> for PgRangeText {
    fn from_sql(
        ty: &Type,
        raw: &'a [u8],
    ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        if !matches!(ty.kind(), Kind::Range(_)) {
            return Err(Box::new(WrongType::new::<PgRangeText>(ty.clone())));
        }
        match postgres_protocol::types::range_from_sql(raw)? {
            postgres_protocol::types::Range::Empty => Ok(PgRangeText {
                empty: true,
                lower: None,
                upper: None,
            }),
            postgres_protocol::types::Range::Nonempty(lower, upper) => Ok(PgRangeText {
                empty: false,
                lower: bound_bytes(lower),
                upper: bound_bytes(upper),
            }),
        }
    }

    fn accepts(ty: &Type) -> bool {
        matches!(ty.kind(), Kind::Range(_))
    }
}

fn bound_bytes(b: postgres_protocol::types::RangeBound<Option<&[u8]>>) -> Option<(bool, Vec<u8>)> {
    match b {
        postgres_protocol::types::RangeBound::Inclusive(Some(v)) => Some((true, v.to_vec())),
        postgres_protocol::types::RangeBound::Exclusive(Some(v)) => Some((false, v.to_vec())),
        postgres_protocol::types::RangeBound::Inclusive(None)
        | postgres_protocol::types::RangeBound::Exclusive(None)
        | postgres_protocol::types::RangeBound::Unbounded => None,
    }
}

fn format_range_text(r: &PgRangeText, inner: &Type) -> String {
    if r.empty {
        return "empty".into();
    }
    let (lower_incl, lower_s) = match &r.lower {
        Some((incl, raw)) => (*incl, format_range_bound(inner, raw)),
        None => (false, String::new()),
    };
    let (upper_incl, upper_s) = match &r.upper {
        Some((incl, raw)) => (*incl, format_range_bound(inner, raw)),
        None => (false, String::new()),
    };
    let left = if r.lower.is_some() {
        if lower_incl {
            '['
        } else {
            '('
        }
    } else {
        '('
    };
    let right = if r.upper.is_some() {
        if upper_incl {
            ']'
        } else {
            ')'
        }
    } else {
        ')'
    };
    format!("{left}{lower_s},{upper_s}{right}")
}

fn format_range_bound(inner: &Type, raw: &[u8]) -> String {
    match inner.oid() {
        21 => i16::from_be_bytes(raw.try_into().unwrap_or([0; 2])).to_string(),
        23 => i32::from_be_bytes(raw.try_into().unwrap_or([0; 4])).to_string(),
        20 => i64::from_be_bytes(raw.try_into().unwrap_or([0; 8])).to_string(),
        1700 => decode_numeric(raw).unwrap_or_else(|_| bytea_to_pg_text(raw)),
        25 | 1043 | 1042 => String::from_utf8_lossy(raw).into_owned(),
        _ => bytea_to_pg_text(raw),
    }
}

/// Lossless NUMERIC → decimal string (Postgres binary numeric).
struct PgNumeric(String);

impl<'a> FromSql<'a> for PgNumeric {
    fn from_sql(
        ty: &Type,
        raw: &'a [u8],
    ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        if *ty != Type::NUMERIC {
            return Err(Box::new(WrongType::new::<PgNumeric>(ty.clone())));
        }
        Ok(PgNumeric(decode_numeric(raw)?))
    }

    fn accepts(ty: &Type) -> bool {
        *ty == Type::NUMERIC
    }
}

fn decode_numeric(mut raw: &[u8]) -> Result<String, Box<dyn std::error::Error + Sync + Send>> {
    if raw.len() < 8 {
        return Err("numeric too short".into());
    }
    let ndigits = i16::from_be_bytes([raw[0], raw[1]]) as usize;
    let weight = i16::from_be_bytes([raw[2], raw[3]]);
    let sign = u16::from_be_bytes([raw[4], raw[5]]);
    let dscale = i16::from_be_bytes([raw[6], raw[7]]) as usize;
    raw = &raw[8..];

    const NUMERIC_POS: u16 = 0x0000;
    const NUMERIC_NEG: u16 = 0x4000;
    const NUMERIC_NAN: u16 = 0xC000;
    const NUMERIC_PINF: u16 = 0xD000;
    const NUMERIC_NINF: u16 = 0xF000;

    match sign {
        NUMERIC_NAN => return Ok("NaN".into()),
        NUMERIC_PINF => return Ok("Infinity".into()),
        NUMERIC_NINF => return Ok("-Infinity".into()),
        NUMERIC_POS | NUMERIC_NEG => {}
        _ => return Err("invalid numeric sign".into()),
    }

    if raw.len() < ndigits * 2 {
        return Err("numeric digits truncated".into());
    }

    let mut digits = Vec::with_capacity(ndigits);
    for i in 0..ndigits {
        let d = i16::from_be_bytes([raw[i * 2], raw[i * 2 + 1]]);
        digits.push(d as i32);
    }

    if digits.is_empty() {
        let mut s = if dscale == 0 {
            "0".to_string()
        } else {
            format!("0.{}", "0".repeat(dscale))
        };
        if sign == NUMERIC_NEG {
            s.insert(0, '-');
        }
        return Ok(s);
    }

    // Each digit is base 10_000.
    let mut int_parts: Vec<String> = Vec::new();
    let mut frac_parts: Vec<String> = Vec::new();
    for (i, dig) in digits.iter().enumerate() {
        let pos = weight - i as i16;
        let chunk = format!("{dig:04}");
        if pos >= 0 {
            int_parts.push(chunk);
        } else {
            frac_parts.push(chunk);
        }
    }

    // Leading integer digits for weight before first digit.
    if weight >= ndigits as i16 {
        for _ in 0..(weight as usize + 1 - ndigits) {
            int_parts.push("0000".into());
        }
    }

    let mut int_str = int_parts.concat();
    int_str = int_str.trim_start_matches('0').to_string();
    if int_str.is_empty() {
        int_str = "0".into();
    }

    let mut frac_str = frac_parts.concat();
    if frac_str.len() < dscale {
        frac_str.push_str(&"0".repeat(dscale - frac_str.len()));
    }
    if frac_str.len() > dscale {
        frac_str.truncate(dscale);
    }

    let mut out = if dscale == 0 {
        int_str
    } else {
        format!("{int_str}.{frac_str}")
    };
    if sign == NUMERIC_NEG {
        out.insert(0, '-');
    }
    Ok(out)
}

/// Postgres interval binary → approximate text (months / days / seconds).
struct PgInterval(String);

impl<'a> FromSql<'a> for PgInterval {
    fn from_sql(
        ty: &Type,
        raw: &'a [u8],
    ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        if *ty != Type::INTERVAL {
            return Err(Box::new(WrongType::new::<PgInterval>(ty.clone())));
        }
        if raw.len() < 16 {
            return Err("interval too short".into());
        }
        let time = i64::from_be_bytes(raw[0..8].try_into()?);
        let day = i32::from_be_bytes(raw[8..12].try_into()?);
        let month = i32::from_be_bytes(raw[12..16].try_into()?);
        Ok(PgInterval(format_interval(month, day, time)))
    }

    fn accepts(ty: &Type) -> bool {
        *ty == Type::INTERVAL
    }
}

fn format_interval(months: i32, days: i32, usecs: i64) -> String {
    let mut parts = Vec::new();
    if months != 0 {
        let y = months / 12;
        let m = months % 12;
        if y != 0 {
            parts.push(format!("{y} year{}", if y.abs() == 1 { "" } else { "s" }));
        }
        if m != 0 {
            parts.push(format!("{m} mon{}", if m.abs() == 1 { "" } else { "s" }));
        }
    }
    if days != 0 {
        parts.push(format!(
            "{days} day{}",
            if days.abs() == 1 { "" } else { "s" }
        ));
    }
    if usecs != 0 || parts.is_empty() {
        let neg = usecs < 0;
        let usecs = usecs.abs();
        let secs = usecs / 1_000_000;
        let micros = usecs % 1_000_000;
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        let secs = secs % 60;
        let mut time = if micros == 0 {
            format!("{hours:02}:{mins:02}:{secs:02}")
        } else {
            format!("{hours:02}:{mins:02}:{secs:02}.{micros:06}")
                .trim_end_matches('0')
                .to_string()
        };
        if neg {
            time.insert(0, '-');
        }
        parts.push(time);
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytea_hex() {
        assert_eq!(bytea_to_pg_text(&[0xde, 0xad]), "\\xdead");
    }

    #[test]
    fn parse_insert_tag() {
        assert_eq!(parse_command_tag("INSERT 0 3"), ("INSERT".into(), Some(3)));
    }

    #[test]
    fn numeric_zero() {
        // ndigits=0, weight=0, sign=POS, dscale=0
        let raw = [
            0u8, 0, // ndigits
            0, 0, // weight
            0, 0, // sign
            0, 0, // dscale
        ];
        assert_eq!(decode_numeric(&raw).unwrap(), "0");
    }
}
