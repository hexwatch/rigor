//! `regex`: run a regular expression for real and show what it matches,
//! before anyone relies on it.

use super::{args, Tool};
use regex::{Regex, RegexBuilder};
use serde_json::{json, Map, Value};

pub const TOOL: Tool = Tool {
    name: "regex",
    title: "Test a regular expression",
    description: "Run a regular expression against a text and get every match with its position \
and capture groups, whether the whole text matches, and optionally the text after a replacement \
(use $1 or ${name} for groups). Test a pattern here before giving it to the user. Flags: i (ignore \
case), m (^ and $ match at line breaks), s (. matches newlines), x (ignore whitespace). Syntax is \
Rust/RE2 style: no look-around or backreferences, which guarantees linear-time matching.",
    schema,
    example,
    run,
};

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "pattern": {"type": "string"},
            "text": {"type": "string"},
            "flags": {"type": "string", "description": "Any of i, m, s, x"},
            "replace": {"type": "string", "description": "Replacement; $1 or ${name} insert groups"},
            "max_matches": {"type": "integer", "description": "Matches to list (default 100)"}
        },
        "required": ["pattern", "text"]
    })
}

fn example() -> Value {
    json!({"pattern": r"(?P<user>[\w.+-]+)@(?P<domain>[\w-]+\.[\w.]+)", "text": "Write to a.b@example.com or c@test.org", "replace": "${user} at ${domain}"})
}

fn build(pattern: &str, flags: &str) -> Result<Regex, regex::Error> {
    let mut b = RegexBuilder::new(pattern);
    b.case_insensitive(flags.contains('i'))
        .multi_line(flags.contains('m'))
        .dot_matches_new_line(flags.contains('s'))
        .ignore_whitespace(flags.contains('x'))
        .size_limit(16 << 20);
    b.build()
}

fn run(a: &Value) -> Result<Value, String> {
    let pattern = args::req_str(a, "pattern")?;
    let text = args::req_str(a, "text")?;
    if text.len() > 5 << 20 {
        return Err("text is larger than 5 MB".into());
    }
    let flags = args::opt_str(a, "flags").unwrap_or("");
    if let Some(bad) = flags.chars().find(|c| !"imsxgu ".contains(*c)) {
        return Err(format!("unknown flag '{bad}': use i, m, s or x"));
    }
    let re = match build(pattern, flags) {
        Ok(r) => r,
        Err(e) => return Ok(json!({"valid": false, "error": e.to_string()})),
    };
    let max = args::opt_i64(a, "max_matches")?
        .unwrap_or(100)
        .clamp(1, 10_000) as usize;
    let names: Vec<Option<&str>> = re.capture_names().collect();

    let mut matches = Vec::new();
    let mut total = 0usize;
    for caps in re.captures_iter(text) {
        total += 1;
        if matches.len() >= max {
            continue;
        }
        let Some(m) = caps.get(0) else { continue };
        let groups: Vec<Value> = (1..caps.len())
            .map(|i| caps.get(i).map_or(Value::Null, |g| json!(g.as_str())))
            .collect();
        let mut named = Map::new();
        for (i, name) in names.iter().enumerate() {
            if let Some(name) = name {
                named.insert(
                    name.to_string(),
                    caps.get(i).map_or(Value::Null, |g| json!(g.as_str())),
                );
            }
        }
        let start = text[..m.start()].chars().count();
        let mut entry =
            json!({"match": m.as_str(), "start": start, "end": start + m.as_str().chars().count()});
        if !groups.is_empty() {
            entry["groups"] = Value::Array(groups);
        }
        if !named.is_empty() {
            entry["named"] = Value::Object(named);
        }
        matches.push(entry);
    }

    let full = build(&format!(r"\A(?:{pattern})\z"), flags)
        .map(|r| r.is_match(text))
        .unwrap_or(false);
    let mut out = json!({
        "valid": true,
        "match_count": total,
        "whole_text_matches": full,
        "matches": matches,
        "positions_are": "0-based character indexes, end exclusive",
    });
    if total > max {
        out["note"] = json!(format!(
            "only the first {max} of {total} matches are listed"
        ));
    }
    if let Some(r) = args::opt_str(a, "replace") {
        out["replaced"] = json!(re.replace_all(text, r).to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_groups_and_replace() {
        let v = run(&super::example()).unwrap();
        assert_eq!(v["match_count"], 2);
        assert_eq!(v["matches"][0]["named"]["user"], "a.b");
        assert_eq!(v["matches"][1]["named"]["domain"], "test.org");
        assert_eq!(v["matches"][0]["start"], 9);
        assert_eq!(
            v["replaced"],
            "Write to a.b at example.com or c at test.org"
        );
        assert_eq!(v["whole_text_matches"], false);
    }

    #[test]
    fn flags_and_full_match() {
        let v = run(&json!({"pattern": "^\\d{4}-\\d{2}-\\d{2}$", "text": "2026-12-18"})).unwrap();
        assert_eq!(v["whole_text_matches"], true);
        let v = run(&json!({"pattern": "hello", "text": "HELLO", "flags": "i"})).unwrap();
        assert_eq!(v["match_count"], 1);
        let v = run(&json!({"pattern": "^b", "text": "a\nb", "flags": "m"})).unwrap();
        assert_eq!(v["match_count"], 1);
    }

    #[test]
    fn invalid_patterns_are_reported_not_fatal() {
        let v = run(&json!({"pattern": "(unclosed", "text": "x"})).unwrap();
        assert_eq!(v["valid"], false);
        let v = run(&json!({"pattern": "(?<=a)b", "text": "ab"})).unwrap();
        assert_eq!(v["valid"], false);
        assert!(run(&json!({"pattern": "a", "text": "a", "flags": "q"})).is_err());
    }
}
