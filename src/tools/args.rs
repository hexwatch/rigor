//! Lenient argument readers. Models sometimes send numbers as text, or a
//! single string where a list is expected; both are accepted.

use serde_json::Value;

pub fn opt_str<'a>(a: &'a Value, key: &str) -> Option<&'a str> {
    a.get(key).and_then(Value::as_str)
}

pub fn req_str<'a>(a: &'a Value, key: &str) -> Result<&'a str, String> {
    opt_str(a, key).ok_or_else(|| format!("missing required text argument '{key}'"))
}

pub fn opt_bool(a: &Value, key: &str, default: bool) -> bool {
    match a.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => {
            matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "yes" | "1")
        }
        _ => default,
    }
}

pub fn opt_i64(a: &Value, key: &str) -> Result<Option<i64>, String> {
    let bad = || format!("'{key}' must be a whole number");
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                return Ok(Some(i));
            }
            match n.as_f64() {
                Some(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => Ok(Some(f as i64)),
                _ => Err(bad()),
            }
        }
        Some(Value::String(s)) => s.trim().parse::<i64>().map(Some).map_err(|_| bad()),
        _ => Err(bad()),
    }
}

/// A list of strings; a single string counts as a list of one.
pub fn str_list(a: &Value, key: &str) -> Result<Vec<String>, String> {
    let bad = || format!("'{key}' must be a list of text values");
    match a.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(s)) => Ok(vec![s.clone()]),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| match v {
                Value::String(s) => Ok(s.clone()),
                Value::Number(n) => Ok(n.to_string()),
                _ => Err(bad()),
            })
            .collect(),
        _ => Err(bad()),
    }
}

/// A JSON value as plain text: strings without quotes, null as empty.
pub fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
