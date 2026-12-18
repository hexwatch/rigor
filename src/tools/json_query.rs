//! `json_query`: validate JSON and pull values out of it by path.

use super::calc::parse_decimal;
use super::table::summarize;
use super::{args, Tool};
use num_rational::BigRational;
use serde_json::{json, Value};

pub const TOOL: Tool = Tool {
    name: "json_query",
    title: "Validate and query JSON",
    description: "Check that JSON is valid (with the exact line and column of any error) and \
extract values by path instead of reading them by eye. Path syntax: $.a.b, $.items[0], \
$.items[-1], $.items[*].price, $['key with spaces'], and $..name to find a key at any depth. \
When every match is a number you also get the exact count, sum, mean, min and max. Without a \
path, returns the type and top-level shape.",
    schema,
    example,
    run,
};

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "json": {"description": "The JSON, as text or as a value"},
            "path": {"type": "string", "description": "e.g. $.orders[*].total"},
            "file": {"type": "string", "description": "Read the JSON from this local file instead"}
        }
    })
}

fn example() -> Value {
    json!({"json": "{\"items\": [{\"name\": \"tea\", \"price\": 1.10}, {\"name\": \"cake\", \"price\": 2.20}]}", "path": "$.items[*].price"})
}

#[derive(Debug)]
enum Seg {
    Key(String),
    Index(i64),
    Wild,
    Deep(String),
}

const MAX_MATCHES: usize = 10_000;

fn run(a: &Value) -> Result<Value, String> {
    let text_owned;
    let root: Value = match (a.get("json"), args::opt_str(a, "file")) {
        (Some(Value::String(s)), _) => {
            text_owned = s.clone();
            match parse(&text_owned) {
                Ok(v) => v,
                Err(bad) => return Ok(bad),
            }
        }
        (Some(v), _) => v.clone(),
        (None, Some(p)) => {
            let meta = std::fs::metadata(p).map_err(|e| format!("cannot read '{p}': {e}"))?;
            if meta.len() > 50 * 1024 * 1024 {
                return Err(format!("'{p}' is larger than 50 MB"));
            }
            text_owned =
                std::fs::read_to_string(p).map_err(|e| format!("cannot read '{p}': {e}"))?;
            match parse(text_owned.trim_start_matches('\u{feff}')) {
                Ok(v) => v,
                Err(bad) => return Ok(bad),
            }
        }
        (None, None) => return Err("give 'json' (text or value) or 'file'".into()),
    };

    let Some(path) = args::opt_str(a, "path").filter(|p| !p.trim().is_empty()) else {
        let mut out = json!({"valid": true, "type": type_name(&root)});
        match &root {
            Value::Object(m) => {
                out["keys"] = json!(m.keys().take(200).collect::<Vec<_>>());
                out["key_count"] = json!(m.len());
            }
            Value::Array(v) => out["length"] = json!(v.len()),
            _ => out["value"] = root.clone(),
        }
        return Ok(out);
    };

    let segs = parse_path(path)?;
    let found = select(&root, &segs);
    let mut out = json!({
        "valid": true,
        "path": path,
        "count": found.len(),
        "matches": found.iter().take(1000).map(|(p, v)| json!({"path": p, "value": v})).collect::<Vec<_>>(),
    });
    if found.len() > 1000 {
        out["note"] = json!(format!("first 1000 of {} matches shown", found.len()));
    }
    let nums: Option<Vec<BigRational>> = found
        .iter()
        .map(|(_, v)| match v {
            Value::Number(n) => parse_decimal(&n.to_string()).ok(),
            _ => None,
        })
        .collect();
    if let Some(nums) = nums.filter(|n| !n.is_empty()) {
        out["numbers"] = Value::Object(summarize(&nums));
    }
    Ok(out)
}

fn parse(text: &str) -> Result<Value, Value> {
    serde_json::from_str::<Value>(text).map_err(
        |e| json!({"valid": false, "error": e.to_string(), "line": e.line(), "column": e.column()}),
    )
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn read_name(c: &[char], i: &mut usize) -> String {
    let start = *i;
    while *i < c.len() && c[*i] != '.' && c[*i] != '[' {
        *i += 1;
    }
    c[start..*i].iter().collect::<String>().trim().to_string()
}

fn parse_path(p: &str) -> Result<Vec<Seg>, String> {
    let c: Vec<char> = p.trim().chars().collect();
    let mut i = 0;
    let mut segs = Vec::new();
    if c.first() == Some(&'$') {
        i = 1;
    }
    while i < c.len() {
        if c[i] == '.' && c.get(i + 1) == Some(&'.') {
            i += 2;
            let name = read_name(&c, &mut i);
            if name.is_empty() {
                return Err("'..' must be followed by a key name".into());
            }
            segs.push(Seg::Deep(name));
        } else if c[i] == '.' {
            i += 1;
            if c.get(i) == Some(&'*') {
                i += 1;
                segs.push(Seg::Wild);
            } else {
                let name = read_name(&c, &mut i);
                if name.is_empty() {
                    return Err(format!("empty key name at position {}", i + 1));
                }
                segs.push(Seg::Key(name));
            }
        } else if c[i] == '[' {
            let close = c[i..]
                .iter()
                .position(|&ch| ch == ']')
                .map(|k| i + k)
                .ok_or("missing ']' in path")?;
            let inner: String = c[i + 1..close].iter().collect();
            let inner = inner.trim();
            let quoted = inner.len() >= 2
                && ((inner.starts_with('\'') && inner.ends_with('\''))
                    || (inner.starts_with('"') && inner.ends_with('"')));
            if inner == "*" {
                segs.push(Seg::Wild);
            } else if quoted {
                segs.push(Seg::Key(inner[1..inner.len() - 1].to_string()));
            } else {
                let n: i64 = inner.parse().map_err(|_| {
                    format!("'[{inner}]' is not an index: use [0], [-1], [*] or ['key']")
                })?;
                segs.push(Seg::Index(n));
            }
            i = close + 1;
        } else if segs.is_empty() && i <= 1 {
            let name = read_name(&c, &mut i);
            if name.is_empty() {
                return Err(format!("unexpected '{}' at position {}", c[i], i + 1));
            }
            segs.push(Seg::Key(name));
        } else {
            return Err(format!(
                "unexpected '{}' at position {} in the path",
                c[i],
                i + 1
            ));
        }
    }
    Ok(segs)
}

fn deep<'a>(p: &str, v: &'a Value, key: &str, out: &mut Vec<(String, &'a Value)>) {
    if out.len() >= MAX_MATCHES {
        return;
    }
    match v {
        Value::Object(m) => {
            for (k, child) in m {
                let cp = format!("{p}.{k}");
                if k == key {
                    out.push((cp.clone(), child));
                }
                deep(&cp, child, key, out);
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                deep(&format!("{p}[{i}]"), child, key, out);
            }
        }
        _ => {}
    }
}

fn select<'a>(root: &'a Value, segs: &[Seg]) -> Vec<(String, &'a Value)> {
    let mut cur: Vec<(String, &'a Value)> = vec![("$".to_string(), root)];
    for seg in segs {
        let mut next: Vec<(String, &'a Value)> = Vec::new();
        for (p, v) in &cur {
            let v: &'a Value = v;
            match seg {
                Seg::Key(k) => {
                    if let Some(x) = v.get(k.as_str()) {
                        next.push((format!("{p}.{k}"), x));
                    }
                }
                Seg::Index(n) => {
                    if let Some(items) = v.as_array() {
                        let len = items.len() as i64;
                        let k = if *n < 0 { len + n } else { *n };
                        if (0..len).contains(&k) {
                            next.push((format!("{p}[{k}]"), &items[k as usize]));
                        }
                    }
                }
                Seg::Wild => match v {
                    Value::Array(items) => {
                        for (k, x) in items.iter().enumerate() {
                            next.push((format!("{p}[{k}]"), x));
                        }
                    }
                    Value::Object(m) => {
                        for (k, x) in m {
                            next.push((format!("{p}.{k}"), x));
                        }
                    }
                    _ => {}
                },
                Seg::Deep(k) => deep(p, v, k, &mut next),
            }
            if next.len() >= MAX_MATCHES {
                break;
            }
        }
        cur = next;
    }
    cur
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_and_sum() {
        let v = run(&super::example()).unwrap();
        assert_eq!(v["count"], 2);
        assert_eq!(v["matches"][1]["path"], "$.items[1].price");
        assert_eq!(v["numbers"]["sum"], "3.3");
    }

    #[test]
    fn paths() {
        let data = json!({"a": {"b": [1, 2, 3], "c d": {"name": "x"}}, "list": [{"name": "y"}]});
        let q = |p: &str| run(&json!({"json": data, "path": p})).unwrap();
        assert_eq!(q("$.a.b[-1]")["matches"][0]["value"], 3);
        assert_eq!(q("a.b[0]")["matches"][0]["value"], 1);
        assert_eq!(q("$.a['c d'].name")["matches"][0]["value"], "x");
        assert_eq!(q("$..name")["count"], 2);
        assert_eq!(q("$.a.*")["count"], 2);
        assert_eq!(q("$.missing")["count"], 0);
        assert!(run(&json!({"json": data, "path": "$.a[x]"})).is_err());
    }

    #[test]
    fn invalid_json_reports_position() {
        let v = run(&json!({"json": "{\n  \"a\": 1,\n  \"b\": \n}"})).unwrap();
        assert_eq!(v["valid"], false);
        assert_eq!(v["line"], 4);
        let v = run(&json!({"json": "[1, 2, 3]"})).unwrap();
        assert_eq!(v["length"], 3);
    }
}
