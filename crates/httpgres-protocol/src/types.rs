use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A JSON parameter that will be converted to PostgreSQL text-protocol binding.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JsonParam(pub Value);

pub type PgTextParam = Option<String>;

/// Convert Neon/JSON parameter values to PostgreSQL text parameters.
///
/// Mirrors Neon proxy behaviour (`json_to_pg_text`):
/// - null → None
/// - string → raw string (no JSON escaping)
/// - bool/number/object → JSON text
/// - array → Postgres array literal with nesting and escaping
pub fn json_params_to_pg_text(params: &[Value]) -> Vec<PgTextParam> {
    params.iter().map(json_value_to_pg_text).collect()
}

fn json_value_to_pg_text(value: &Value) -> PgTextParam {
    match value {
        Value::Null => None,
        Value::Bool(_) | Value::Number(_) | Value::Object(_) => Some(value.to_string()),
        Value::String(s) => Some(s.clone()),
        Value::Array(_) => json_array_to_pg_array(value),
    }
}

fn json_array_to_pg_array(value: &Value) -> PgTextParam {
    match value {
        Value::Null => None,
        Value::Bool(_) | Value::Number(_) | Value::String(_) => Some(value.to_string()),
        Value::Object(_) => json_array_to_pg_array(&Value::String(value.to_string())),
        Value::Array(arr) => {
            let vals = arr
                .iter()
                .map(json_array_to_pg_array)
                .map(|v| v.unwrap_or_else(|| "NULL".to_string()))
                .collect::<Vec<_>>()
                .join(",");
            Some(format!("{{{vals}}}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn atomic_params() {
        let params = json_params_to_pg_text(&[
            json!(true),
            json!(false),
            json!(42),
            json!("foo\""),
            Value::Null,
        ]);
        assert_eq!(
            params,
            vec![
                Some("true".into()),
                Some("false".into()),
                Some("42".into()),
                Some("foo\"".into()),
                None,
            ]
        );
    }

    #[test]
    fn array_params() {
        let params = json_params_to_pg_text(&[json!([true, false, null, "NULL", 42, "foo"])]);
        assert_eq!(
            params[0].as_deref(),
            Some(r#"{true,false,NULL,"NULL",42,"foo"}"#)
        );
    }
}
