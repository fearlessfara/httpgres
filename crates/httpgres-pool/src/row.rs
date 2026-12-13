use httpgres_protocol::{NeonField, NeonQueryResult};
use serde_json::{json, Value};
use tokio_postgres::types::Type;
use tokio_postgres::{Column, Row};

pub fn result_from_rows(
    columns: &[Column],
    rows: &[Row],
    command_tag: &str,
    array_mode: bool,
    raw_text_output: bool,
) -> Result<NeonQueryResult, String> {
    result_from_rows_bounded(
        columns,
        rows,
        command_tag,
        array_mode,
        raw_text_output,
        usize::MAX,
    )
}

/// Encode rows while tracking approximate JSON size so oversized results are
/// rejected without buffering an unbounded serde payload first.
pub fn result_from_rows_bounded(
    columns: &[Column],
    rows: &[Row],
    command_tag: &str,
    array_mode: bool,
    raw_text_output: bool,
    max_response_bytes: usize,
) -> Result<NeonQueryResult, String> {
    let fields: Vec<NeonField> = columns
        .iter()
        .map(|c| NeonField {
            name: c.name().to_string(),
            data_type_id: c.type_().oid(),
            table_id: c.table_oid().unwrap_or(0),
            column_id: c.column_id().unwrap_or(0),
            data_type_size: type_size(c.type_()),
            data_type_modifier: -1,
            format: "text".to_string(),
        })
        .collect();

    let mut approx = serde_json::to_vec(&fields).map(|b| b.len()).unwrap_or(0);
    // Envelope overhead for command / rowCount / rowAsArray.
    approx = approx.saturating_add(64);
    if approx > max_response_bytes {
        return Err("response too large".into());
    }

    let mut out_rows = Vec::with_capacity(rows.len());
    for row in rows {
        let encoded = encode_row(row, columns, array_mode, raw_text_output)?;
        let row_bytes = serde_json::to_vec(&encoded).map(|b| b.len()).unwrap_or(0);
        approx = approx.saturating_add(row_bytes).saturating_add(1);
        if approx > max_response_bytes {
            return Err("response too large".into());
        }
        out_rows.push(encoded);
    }

    let (command, row_count) = parse_command_tag(command_tag);
    Ok(NeonQueryResult {
        fields,
        rows: out_rows,
        command,
        row_count,
        row_as_array: array_mode,
    })
}

pub fn encode_row_value(
    row: &Row,
    idx: usize,
    ty: &Type,
    raw_text_output: bool,
) -> Result<Value, String> {
    if row.try_get::<_, Option<bool>>(idx).ok().is_some() && *ty == Type::BOOL {
        let v: Option<bool> = row.try_get(idx).map_err(|e| e.to_string())?;
        return Ok(match v {
            None => Value::Null,
            Some(b) if raw_text_output => Value::String(if b { "t" } else { "f" }.into()),
            Some(b) => Value::Bool(b),
        });
    }

    // Prefer text-ish extraction when possible.
    if let Ok(v) = row.try_get::<_, Option<String>>(idx) {
        return Ok(match v {
            None => Value::Null,
            Some(s) if raw_text_output => Value::String(s),
            Some(s) => pg_text_to_json(&s, ty),
        });
    }

    // Fallbacks for common binary-decoded types when String FromSql fails.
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
        21 | 23 => {
            let v: Option<i32> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(n) if raw_text_output => Value::String(n.to_string()),
                Some(n) => json!(n),
            })
        }
        20 => {
            let v: Option<i64> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(n) => Value::String(n.to_string()),
            })
        }
        700 | 701 => {
            let v: Option<f64> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(n) if raw_text_output => Value::String(float_to_pg_text(n)),
                Some(n) if n.is_finite() => json!(n),
                Some(n) => Value::String(float_to_pg_text(n)),
            })
        }
        114 | 3802 => {
            let v: Option<Value> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(j) if raw_text_output => Value::String(j.to_string()),
                Some(j) => j,
            })
        }
        _ => {
            // Last resort: try bytes / empty
            let v: Option<Vec<u8>> = row.try_get(idx).map_err(|e| e.to_string())?;
            Ok(match v {
                None => Value::Null,
                Some(b) => Value::String(String::from_utf8_lossy(&b).into_owned()),
            })
        }
    }
}

fn encode_row(
    row: &Row,
    columns: &[Column],
    array_mode: bool,
    raw_text_output: bool,
) -> Result<Value, String> {
    if array_mode {
        let mut arr = Vec::with_capacity(columns.len());
        for (i, col) in columns.iter().enumerate() {
            arr.push(encode_row_value(row, i, col.type_(), raw_text_output)?);
        }
        Ok(Value::Array(arr))
    } else {
        let mut map = serde_json::Map::new();
        for (i, col) in columns.iter().enumerate() {
            map.insert(
                col.name().to_string(),
                encode_row_value(row, i, col.type_(), raw_text_output)?,
            );
        }
        Ok(Value::Object(map))
    }
}

fn pg_text_to_json(val: &str, pg_type: &Type) -> Value {
    match pg_type.oid() {
        16 => Value::Bool(val == "t"),
        21 | 23 => val
            .parse::<i32>()
            .map(|n| json!(n))
            .unwrap_or_else(|_| Value::String(val.to_string())),
        700 | 701 => {
            if let Ok(f) = val.parse::<f64>() {
                if f.is_finite() {
                    return json!(f);
                }
            }
            Value::String(val.to_string())
        }
        114 | 3802 => serde_json::from_str(val).unwrap_or(Value::String(val.to_string())),
        _ => Value::String(val.to_string()),
    }
}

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

fn type_size(ty: &Type) -> i16 {
    match ty.oid() {
        16 => 1,
        21 => 2,
        23 => 4,
        20 | 700 | 701 => 8,
        25 | 114 | 3802 => -1,
        _ => -1,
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
