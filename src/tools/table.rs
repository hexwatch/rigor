//! `analyze_table`: exact statistics, filters and group-bys over CSV or JSON data.
//!
//! Sums and means use exact decimal arithmetic, so a column of prices adds
//! up to the cent.

use super::calc::{parse_decimal, to_decimal};
use super::{args, Tool};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::Zero;
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub const TOOL: Tool = Tool {
    name: "analyze_table",
    title: "Exact table statistics",
    description: "Exact numbers from tabular data: row counts, and per column the sum, mean, \
median, min, max, distinct values and most common values. Optional `filters`, `group_by` (with \
`value_column` totals per group, largest first), and `return_rows` with `sort_by`. Give the data \
as `csv` text, a `json` array of objects, or a `path` to a local .csv/.json file (up to 50 MB). \
Use it instead of adding up or counting rows yourself. Numbers like 1,234.50 and $12 are read \
as numbers; text comparisons ignore case.",
    schema,
    example,
    run,
};

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "csv": {"type": "string", "description": "CSV text (delimiter detected: , ; tab |)"},
            "json": {"description": "An array of objects, or a JSON string of one"},
            "path": {"type": "string", "description": "A local .csv or .json file"},
            "delimiter": {"type": "string", "description": "Force the CSV delimiter, e.g. \";\" or \"tab\""},
            "has_header": {"type": "boolean", "description": "First CSV row holds column names (default true)"},
            "columns": {"type": "array", "items": {"type": "string"}, "description": "Only report these columns"},
            "filters": {
                "type": "array",
                "description": "Keep rows matching all filters",
                "items": {
                    "type": "object",
                    "properties": {
                        "column": {"type": "string"},
                        "op": {"type": "string", "enum": ["=", "!=", ">", ">=", "<", "<=", "contains", "not_contains", "starts_with", "ends_with", "empty", "not_empty"]},
                        "value": {}
                    },
                    "required": ["column"]
                }
            },
            "group_by": {"type": "string", "description": "Column to group rows by"},
            "value_column": {"type": "string", "description": "Numeric column to total per group"},
            "max_groups": {"type": "integer", "description": "Groups to return (default 50)"},
            "return_rows": {"type": "integer", "description": "Also return up to this many rows (max 1000)"},
            "sort_by": {"type": "string", "description": "Column to sort returned rows by"},
            "descending": {"type": "boolean"}
        }
    })
}

fn example() -> Value {
    json!({
        "csv": "city,sales\nRiyadh,120.50\nJeddah,99.95\nRiyadh,80\nDammam,\"1,000.10\"",
        "group_by": "city",
        "value_column": "sales"
    })
}

const MAX_BYTES: u64 = 50 * 1024 * 1024;

struct Table {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
}

fn run(a: &Value) -> Result<Value, String> {
    let all = load(a)?;
    let keep = filter_rows(&all, a)?;
    let t = Table {
        headers: all.headers.clone(),
        rows: keep.iter().map(|&i| all.rows[i].clone()).collect(),
    };

    let mut out = json!({"rows": t.rows.len(), "columns": t.headers.len()});
    if t.rows.len() != all.rows.len() {
        out["rows_before_filters"] = json!(all.rows.len());
    }
    let wanted: Vec<usize> = {
        let names = args::str_list(a, "columns")?;
        if names.is_empty() {
            (0..t.headers.len().min(100)).collect()
        } else {
            names
                .iter()
                .map(|n| column(&t, n))
                .collect::<Result<_, _>>()?
        }
    };
    out["column_stats"] = Value::Array(wanted.iter().map(|&c| column_stats(&t, c)).collect());

    if let Some(g) = args::opt_str(a, "group_by") {
        let gcol = column(&t, g)?;
        let vcol = match args::opt_str(a, "value_column") {
            Some(v) => Some(column(&t, v)?),
            None => None,
        };
        let limit = args::opt_i64(a, "max_groups")?.unwrap_or(50).clamp(1, 1000) as usize;
        out["grouped"] = group(&t, gcol, vcol, limit);
    }

    let n = args::opt_i64(a, "return_rows")?.unwrap_or(0).clamp(0, 1000) as usize;
    if n > 0 {
        let mut idx: Vec<usize> = (0..t.rows.len()).collect();
        if let Some(sb) = args::opt_str(a, "sort_by") {
            let c = column(&t, sb)?;
            let desc = args::opt_bool(a, "descending", false);
            idx.sort_by(|&x, &y| {
                let o = cmp_cells(&t.rows[x][c], &t.rows[y][c]);
                if desc {
                    o.reverse()
                } else {
                    o
                }
            });
        }
        let rows: Vec<Value> = idx
            .iter()
            .take(n)
            .map(|&i| {
                Value::Object(
                    t.headers
                        .iter()
                        .cloned()
                        .zip(t.rows[i].iter().map(|s| Value::String(s.clone())))
                        .collect(),
                )
            })
            .collect();
        out["returned_rows"] = Value::Array(rows);
    }
    Ok(out)
}

// ---------------------------------------------------------------- loading

fn load(a: &Value) -> Result<Table, String> {
    let has_header = args::opt_bool(a, "has_header", true);
    if let Some(j) = a.get("json") {
        let v = match j {
            Value::String(s) => serde_json::from_str::<Value>(s)
                .map_err(|e| format!("'json' is not valid JSON: {e}"))?,
            other => other.clone(),
        };
        return from_json(&v, has_header);
    }
    if let Some(t) = args::opt_str(a, "csv") {
        return from_csv(t.trim_start_matches('\u{feff}'), a, has_header);
    }
    if let Some(p) = args::opt_str(a, "path") {
        let meta = std::fs::metadata(p).map_err(|e| format!("cannot read '{p}': {e}"))?;
        if meta.len() > MAX_BYTES {
            return Err(format!("'{p}' is larger than 50 MB"));
        }
        let bytes = std::fs::read(p).map_err(|e| format!("cannot read '{p}': {e}"))?;
        let text = String::from_utf8_lossy(&bytes);
        let text = text.trim_start_matches('\u{feff}');
        if p.to_ascii_lowercase().ends_with(".json") {
            let v: Value =
                serde_json::from_str(text).map_err(|e| format!("'{p}' is not valid JSON: {e}"))?;
            return from_json(&v, has_header);
        }
        return from_csv(text, a, has_header);
    }
    Err("give the data as 'csv' (text), 'json' (an array of objects) or 'path' (a .csv or .json file)".into())
}

fn sniff(text: &str) -> u8 {
    let first = text.lines().next().unwrap_or("");
    // last maximum wins, so ',' is preferred on ties
    b"|\t;,"
        .iter()
        .copied()
        .max_by_key(|d| first.bytes().filter(|b| b == d).count())
        .filter(|d| first.as_bytes().contains(d))
        .unwrap_or(b',')
}

fn from_csv(text: &str, a: &Value, has_header: bool) -> Result<Table, String> {
    let delim = match args::opt_str(a, "delimiter") {
        Some(d) => {
            let d = if d == "\\t" || d.eq_ignore_ascii_case("tab") {
                "\t"
            } else {
                d
            };
            match d.as_bytes() {
                [b] => *b,
                _ => return Err("delimiter must be a single character".into()),
            }
        }
        None => sniff(text),
    };
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(delim)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| format!("CSV error: {e}"))?;
        rows.push(rec.iter().map(str::to_string).collect::<Vec<_>>());
    }
    Ok(build(rows, has_header))
}

fn build(mut rows: Vec<Vec<String>>, has_header: bool) -> Table {
    rows.retain(|r| !r.iter().all(|c| c.trim().is_empty()));
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let headers: Vec<String> = if has_header && !rows.is_empty() {
        let h = rows.remove(0);
        (0..width)
            .map(|i| match h.get(i).map(|s| s.trim()) {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => format!("column{}", i + 1),
            })
            .collect()
    } else {
        (1..=width).map(|i| format!("column{i}")).collect()
    };
    for r in rows.iter_mut() {
        r.resize(width, String::new());
    }
    Table { headers, rows }
}

fn from_json(v: &Value, has_header: bool) -> Result<Table, String> {
    let bad = "JSON data must be an array of objects (or of arrays)";
    let items = v.as_array().ok_or(bad)?;
    if items.iter().all(Value::is_object) {
        let mut headers: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for it in items {
            if let Some(obj) = it.as_object() {
                for k in obj.keys() {
                    if seen.insert(k.clone()) {
                        headers.push(k.clone());
                    }
                }
            }
        }
        let rows = items
            .iter()
            .map(|it| {
                headers
                    .iter()
                    .map(|h| it.get(h.as_str()).map(args::value_text).unwrap_or_default())
                    .collect()
            })
            .collect();
        return Ok(Table { headers, rows });
    }
    if items.iter().all(Value::is_array) {
        let rows = items
            .iter()
            .map(|r| {
                r.as_array()
                    .map(|c| c.iter().map(args::value_text).collect())
                    .unwrap_or_default()
            })
            .collect();
        return Ok(build(rows, has_header));
    }
    Err(bad.into())
}

fn column(t: &Table, name: &str) -> Result<usize, String> {
    let name_t = name.trim();
    t.headers
        .iter()
        .position(|h| h == name_t)
        .or_else(|| {
            t.headers
                .iter()
                .position(|h| h.eq_ignore_ascii_case(name_t))
        })
        .ok_or_else(|| {
            format!(
                "no column named '{name}'. Columns: {}",
                t.headers.join(", ")
            )
        })
}

// ---------------------------------------------------------------- numbers

/// Read a cell as an exact number: "12", "-3.5", "1,234.50", "$12", "€9.99", "2e3".
pub fn parse_number(s: &str) -> Option<BigRational> {
    let mut t = s.trim();
    let neg = t.starts_with('-');
    if neg {
        t = t[1..].trim_start();
    }
    for sym in ['$', '€', '£', '¥'] {
        if let Some(rest) = t.strip_prefix(sym) {
            t = rest.trim_start();
        }
    }
    if t.is_empty() || t.starts_with('-') || t.starts_with('+') && neg {
        return None;
    }
    let cleaned = if looks_grouped(t) {
        t.replace(',', "")
    } else {
        t.to_string()
    };
    let r = parse_decimal(&cleaned).ok()?;
    Some(if neg { -r } else { r })
}

fn looks_grouped(t: &str) -> bool {
    let int = t.split('.').next().unwrap_or("");
    let parts: Vec<&str> = int.split(',').collect();
    parts.len() > 1
        && !parts[0].is_empty()
        && parts[0].len() <= 3
        && parts[0].chars().all(|c| c.is_ascii_digit())
        && parts[1..]
            .iter()
            .all(|p| p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))
}

fn fmt(r: &BigRational) -> String {
    to_decimal(r, 10)
}

/// count, sum, mean, median, min and max of exact numbers (non-empty input).
pub fn summarize(nums: &[BigRational]) -> Map<String, Value> {
    let mut sorted = nums.to_vec();
    sorted.sort();
    let sum = nums.iter().fold(BigRational::zero(), |acc, x| acc + x);
    let count = BigRational::from_integer(BigInt::from(nums.len()));
    let mid = sorted.len() / 2;
    let median = if sorted.len() % 2 == 1 {
        sorted[mid].clone()
    } else {
        (&sorted[mid - 1] + &sorted[mid]) / BigRational::from_integer(BigInt::from(2u32))
    };
    let mut m = Map::new();
    m.insert("count".into(), json!(nums.len()));
    m.insert("sum".into(), json!(fmt(&sum)));
    m.insert("mean".into(), json!(fmt(&(&sum / &count))));
    m.insert("median".into(), json!(fmt(&median)));
    m.insert("min".into(), json!(fmt(&sorted[0])));
    m.insert("max".into(), json!(fmt(&sorted[sorted.len() - 1])));
    m
}

fn column_stats(t: &Table, ci: usize) -> Value {
    let filled: Vec<&str> = t
        .rows
        .iter()
        .map(|r| r[ci].as_str())
        .filter(|v| !v.trim().is_empty())
        .collect();
    let nums: Vec<BigRational> = filled.iter().filter_map(|v| parse_number(v)).collect();
    let distinct: HashSet<&str> = filled.iter().map(|v| v.trim()).collect();
    let mut col = json!({
        "name": t.headers[ci],
        "filled": filled.len(),
        "empty": t.rows.len() - filled.len(),
        "distinct": distinct.len(),
    });
    if !nums.is_empty() && nums.len() * 10 >= filled.len() * 9 {
        col["type"] = json!("number");
        if nums.len() < filled.len() {
            col["non_numeric_values"] = json!(filled.len() - nums.len());
        }
        for (k, v) in summarize(&nums) {
            col[k.as_str()] = v;
        }
    } else {
        col["type"] = json!("text");
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for v in &filled {
            *counts.entry(v.trim()).or_insert(0) += 1;
        }
        let mut top: Vec<(&str, usize)> = counts.into_iter().collect();
        top.sort_by(|x, y| y.1.cmp(&x.1).then_with(|| x.0.cmp(y.0)));
        col["most_common"] = Value::Array(
            top.into_iter()
                .take(5)
                .map(|(v, n)| json!({"value": v, "count": n}))
                .collect(),
        );
    }
    col
}

fn cmp_cells(a: &str, b: &str) -> Ordering {
    match (parse_number(a), parse_number(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.trim().to_lowercase().cmp(&b.trim().to_lowercase()),
    }
}

// ---------------------------------------------------------------- filters and groups

const OPS: [&str; 13] = [
    "=",
    "==",
    "!=",
    ">",
    ">=",
    "<",
    "<=",
    "contains",
    "not_contains",
    "starts_with",
    "ends_with",
    "empty",
    "not_empty",
];

fn filter_rows(t: &Table, a: &Value) -> Result<Vec<usize>, String> {
    let filters: Vec<Value> = match a.get("filters") {
        None | Some(Value::Null) => return Ok((0..t.rows.len()).collect()),
        Some(Value::Array(f)) => f.clone(),
        Some(obj @ Value::Object(_)) => vec![obj.clone()],
        _ => return Err("'filters' must be a list of {column, op, value}".into()),
    };
    let mut compiled = Vec::new();
    for f in &filters {
        let col = column(t, args::req_str(f, "column")?)?;
        let op = args::opt_str(f, "op")
            .unwrap_or("=")
            .trim()
            .to_ascii_lowercase();
        if !OPS.contains(&op.as_str()) {
            return Err(format!(
                "unknown filter op '{op}'. Use one of: {}",
                OPS.join(" ")
            ));
        }
        let value = f.get("value").map(args::value_text).unwrap_or_default();
        let num = parse_number(&value);
        compiled.push((col, op, value, num));
    }
    Ok((0..t.rows.len())
        .filter(|&i| {
            compiled
                .iter()
                .all(|(c, op, v, vn)| cell_matches(&t.rows[i][*c], op, v, vn.as_ref()))
        })
        .collect())
}

fn cell_matches(cell: &str, op: &str, v: &str, vn: Option<&BigRational>) -> bool {
    let (c, v) = (cell.trim(), v.trim());
    let num_ord = match (parse_number(c), vn) {
        (Some(x), Some(y)) => Some(x.cmp(y)),
        _ => None,
    };
    let (cl, vl) = (c.to_lowercase(), v.to_lowercase());
    let ord = num_ord.unwrap_or_else(|| cl.cmp(&vl));
    match op {
        "=" | "==" => ord == Ordering::Equal,
        "!=" => ord != Ordering::Equal,
        ">" => ord == Ordering::Greater,
        ">=" => ord != Ordering::Less,
        "<" => ord == Ordering::Less,
        "<=" => ord != Ordering::Greater,
        "contains" => cl.contains(&vl),
        "not_contains" => !cl.contains(&vl),
        "starts_with" => cl.starts_with(&vl),
        "ends_with" => cl.ends_with(&vl),
        "empty" => c.is_empty(),
        "not_empty" => !c.is_empty(),
        _ => false,
    }
}

fn group(t: &Table, gcol: usize, vcol: Option<usize>, limit: usize) -> Value {
    let mut order: Vec<String> = Vec::new();
    let mut members: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, row) in t.rows.iter().enumerate() {
        let key = row[gcol].trim().to_string();
        members
            .entry(key.clone())
            .or_insert_with(|| {
                order.push(key);
                Vec::new()
            })
            .push(i);
    }
    let mut groups: Vec<(BigRational, Value)> = order
        .iter()
        .map(|k| {
            let rows = &members[k];
            let mut g = json!({"group": k, "rows": rows.len()});
            let mut key = BigRational::from_integer(BigInt::from(rows.len()));
            if let Some(v) = vcol {
                let nums: Vec<BigRational> = rows
                    .iter()
                    .filter_map(|&i| parse_number(&t.rows[i][v]))
                    .collect();
                if !nums.is_empty() {
                    key = nums.iter().fold(BigRational::zero(), |acc, x| acc + x);
                    for (kk, vv) in summarize(&nums) {
                        if kk != "count" {
                            g[kk.as_str()] = vv;
                        }
                    }
                } else {
                    key = BigRational::zero();
                }
            }
            (key, g)
        })
        .collect();
    groups.sort_by(|a, b| b.0.cmp(&a.0));
    let total = groups.len();
    json!({
        "by": t.headers[gcol],
        "sorted_by": if vcol.is_some() { "sum, largest first" } else { "rows, most first" },
        "group_count": total,
        "groups": groups.into_iter().take(limit).map(|(_, g)| g).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_are_exact() {
        let v = run(&json!({"csv": "item,price\na,0.10\nb,0.20\nc,\"1,234.50\"\nd,"})).unwrap();
        assert_eq!(v["rows"], 4);
        let price = &v["column_stats"][1];
        assert_eq!(price["type"], "number");
        assert_eq!(price["sum"], "1234.8");
        assert_eq!(price["count"], 3);
        assert_eq!(price["empty"], 1);
        assert_eq!(price["median"], "0.2");
    }

    #[test]
    fn group_by_with_totals() {
        let v = run(&super::example()).unwrap();
        let g = &v["grouped"]["groups"];
        assert_eq!(g[0]["group"], "Dammam");
        assert_eq!(g[0]["sum"], "1000.1");
        assert_eq!(g[1]["group"], "Riyadh");
        assert_eq!(g[1]["rows"], 2);
        assert_eq!(g[1]["sum"], "200.5");
        assert_eq!(g[1]["mean"], "100.25");
    }

    #[test]
    fn filters_sorting_and_json() {
        let data = json!([{"name": "Ali", "age": 31}, {"name": "sara", "age": 24}, {"name": "Omar", "age": 40}]);
        let v = run(&json!({"json": data, "filters": [{"column": "age", "op": ">=", "value": 30}], "return_rows": 5, "sort_by": "age", "descending": true})).unwrap();
        assert_eq!(v["rows"], 2);
        assert_eq!(v["returned_rows"][0]["name"], "Omar");
        let v =
            run(&json!({"json": data, "filters": [{"column": "NAME", "value": "SARA"}]})).unwrap();
        assert_eq!(v["rows"], 1);
    }

    #[test]
    fn delimiters_and_errors() {
        let v = run(&json!({"csv": "a;b\n1;2\n3;4"})).unwrap();
        assert_eq!(v["column_stats"][1]["sum"], "6");
        assert!(run(&json!({"csv": "a,b\n1,2", "group_by": "c"}))
            .unwrap_err()
            .contains("Columns: a, b"));
        assert!(run(&json!({})).is_err());
    }

    #[test]
    fn numbers() {
        assert_eq!(
            parse_number("$1,200.5").map(|r| fmt(&r)),
            Some("1200.5".into())
        );
        assert_eq!(parse_number("-€3").map(|r| fmt(&r)), Some("-3".into()));
        assert!(parse_number("2026-12-18").is_none());
        assert!(parse_number("12,5").is_none());
        assert!(parse_number("abc").is_none());
    }
}
