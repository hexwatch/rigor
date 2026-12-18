//! `random`: real randomness from the operating system. A language model
//! asked to "pick a random number" picks a predictable one.

use super::{args, Tool};
use serde_json::{json, Value};
use std::collections::HashSet;

pub const TOOL: Tool = Tool {
    name: "random",
    title: "Secure random values",
    description:
        "Real random values from the operating system's secure generator: use it whenever \
a random choice matters (a raffle winner, a shuffled order, a password, a test ID). Kinds: \
`integer` (min, max, count, unique), `choice` (pick `count` of `items`), `shuffle` (items), \
`uuid` (version 4), `password` (length, symbols).",
    schema,
    example,
    run,
};

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {"type": "string", "enum": ["integer", "choice", "shuffle", "uuid", "password"]},
            "min": {"type": "integer", "description": "integer: lowest value (default 1)"},
            "max": {"type": "integer", "description": "integer: highest value (default 100)"},
            "count": {"type": "integer", "description": "How many values (default 1, max 1000)"},
            "unique": {"type": "boolean", "description": "integer/choice: no repeats (default true for choice)"},
            "items": {"type": "array", "items": {"type": "string"}},
            "length": {"type": "integer", "description": "password: length (default 20)"},
            "symbols": {"type": "boolean", "description": "password: include symbols (default true)"}
        },
        "required": ["kind"]
    })
}

fn example() -> Value {
    json!({"kind": "choice", "items": ["Ali", "Sara", "Omar", "Lina"], "count": 2})
}

fn bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).expect("the operating system's random number generator failed");
    b
}

/// Uniform in 0..n. The modulo bias is at most n / 2^128, far below anything measurable.
fn below(n: u128) -> u128 {
    u128::from_le_bytes(bytes::<16>()) % n
}

fn shuffle<T>(v: &mut [T]) {
    for i in (1..v.len()).rev() {
        let j = below(i as u128 + 1) as usize;
        v.swap(i, j);
    }
}

fn uuid4() -> String {
    let mut b = bytes::<16>();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

fn password(len: usize, symbols: bool) -> String {
    let mut sets: Vec<&[u8]> = vec![
        &b"abcdefghijklmnopqrstuvwxyz"[..],
        &b"ABCDEFGHIJKLMNOPQRSTUVWXYZ"[..],
        &b"0123456789"[..],
    ];
    if symbols {
        sets.push(&b"!@#$%^&*-_=+?"[..]);
    }
    let all: Vec<u8> = sets.concat();
    loop {
        let pw: Vec<u8> = (0..len)
            .map(|_| all[below(all.len() as u128) as usize])
            .collect();
        if sets.iter().all(|s| pw.iter().any(|c| s.contains(c))) {
            return String::from_utf8(pw).expect("ASCII");
        }
    }
}

fn run(a: &Value) -> Result<Value, String> {
    let kind = args::req_str(a, "kind")?.trim().to_ascii_lowercase();
    let count = args::opt_i64(a, "count")?.unwrap_or(1);
    if !(1..=1000).contains(&count) {
        return Err("'count' must be from 1 to 1000".into());
    }
    let count = count as usize;
    let values: Vec<Value> = match kind.as_str() {
        "integer" | "int" | "number" => {
            let min = args::opt_i64(a, "min")?.unwrap_or(1);
            let max = args::opt_i64(a, "max")?.unwrap_or(100);
            if min > max {
                return Err("'min' must not be greater than 'max'".into());
            }
            let span = (max as i128 - min as i128 + 1) as u128;
            let unique = args::opt_bool(a, "unique", false);
            if unique && (count as u128) > span {
                return Err(format!(
                    "cannot pick {count} different integers from {min} to {max}"
                ));
            }
            let mut seen = HashSet::new();
            let mut out = Vec::with_capacity(count);
            while out.len() < count {
                let v = (min as i128 + below(span) as i128) as i64;
                if !unique || seen.insert(v) {
                    out.push(json!(v));
                }
            }
            out
        }
        "choice" | "pick" | "shuffle" => {
            let mut items = args::str_list(a, "items")?;
            if items.is_empty() {
                return Err("'items' must list at least one item".into());
            }
            if kind == "shuffle" {
                shuffle(&mut items);
                return Ok(
                    json!({"kind": "shuffle", "values": items, "source": "operating system CSPRNG"}),
                );
            }
            if args::opt_bool(a, "unique", true) {
                if count > items.len() {
                    return Err(format!(
                        "cannot pick {count} different items from {}",
                        items.len()
                    ));
                }
                shuffle(&mut items);
                items.into_iter().take(count).map(Value::String).collect()
            } else {
                (0..count)
                    .map(|_| json!(items[below(items.len() as u128) as usize]))
                    .collect()
            }
        }
        "uuid" | "uuid4" => (0..count).map(|_| json!(uuid4())).collect(),
        "password" => {
            let len = args::opt_i64(a, "length")?.unwrap_or(20);
            if !(8..=256).contains(&len) {
                return Err("'length' must be from 8 to 256".into());
            }
            let symbols = args::opt_bool(a, "symbols", true);
            (0..count)
                .map(|_| json!(password(len as usize, symbols)))
                .collect()
        }
        other => {
            return Err(format!(
                "unknown kind '{other}': use integer, choice, shuffle, uuid or password"
            ))
        }
    };
    Ok(json!({"kind": kind, "values": values, "source": "operating system CSPRNG"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_stay_in_range() {
        let v = run(&json!({"kind": "integer", "min": -3, "max": 3, "count": 500})).unwrap();
        let vals: Vec<i64> = v["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect();
        assert!(vals.iter().all(|x| (-3..=3).contains(x)));
        assert_eq!(vals.iter().collect::<HashSet<_>>().len(), 7);
        let v = run(&json!({"kind": "integer", "min": 1, "max": 10, "count": 10, "unique": true}))
            .unwrap();
        let set: HashSet<i64> = v["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect();
        assert_eq!(set.len(), 10);
        assert!(
            run(&json!({"kind": "integer", "min": 1, "max": 3, "count": 4, "unique": true}))
                .is_err()
        );
    }

    #[test]
    fn uuids_and_passwords() {
        let v = run(&json!({"kind": "uuid", "count": 2})).unwrap();
        let u = v["values"][0].as_str().unwrap();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert_ne!(v["values"][0], v["values"][1]);
        let v = run(&json!({"kind": "password", "length": 12})).unwrap();
        let p = v["values"][0].as_str().unwrap();
        assert_eq!(p.len(), 12);
        assert!(p.chars().any(|c| c.is_ascii_digit()));
    }

    #[test]
    fn choice_and_shuffle() {
        let v = run(&super::example()).unwrap();
        assert_eq!(v["values"].as_array().unwrap().len(), 2);
        assert_ne!(v["values"][0], v["values"][1]);
        let v = run(&json!({"kind": "shuffle", "items": ["a", "b", "c"]})).unwrap();
        let mut got: Vec<String> = v["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect();
        got.sort();
        assert_eq!(got, vec!["a", "b", "c"]);
    }
}
