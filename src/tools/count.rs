//! `count_text`: exact counts of characters, words, lines and substrings.
//!
//! Models see tokens, not letters, so "how many r's in strawberry" is hard
//! for them and trivial here.

use super::{args, Tool};
use serde_json::{json, Value};
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;

pub const TOOL: Tool = Tool {
    name: "count_text",
    title: "Exact text counts",
    description: "Count exactly what is in a text: characters, letters, digits, words, lines, \
bytes, and how many times given letters or substrings occur (with their positions). Use it \
before stating any count, length or position in a text, and to check length limits (tweets, \
titles, SMS). `frequency: true` lists every character by how often it appears.",
    schema,
    example,
    run,
};

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "text": {"type": "string", "description": "The text to count"},
            "find": {"type": "array", "items": {"type": "string"}, "description": "Letters or substrings to count, e.g. [\"r\", \"berry\"]"},
            "case_sensitive": {"type": "boolean", "description": "Treat upper and lower case as different (default false)"},
            "frequency": {"type": "boolean", "description": "Also list each character with its count (default false)"}
        },
        "required": ["text"]
    })
}

fn example() -> Value {
    json!({"text": "Strawberry fields", "find": ["r", "berry"]})
}

const MAX_TEXT: usize = 5 << 20;
const MAX_POSITIONS: usize = 100;

fn run(a: &Value) -> Result<Value, String> {
    let text = args::req_str(a, "text")?;
    if text.len() > MAX_TEXT {
        return Err("text is larger than 5 MB".into());
    }
    let case_sensitive = args::opt_bool(a, "case_sensitive", false);
    let fold = |s: &str| {
        if case_sensitive {
            s.to_string()
        } else {
            s.to_lowercase()
        }
    };

    let mut out = json!({
        "characters": text.chars().count(),
        "characters_excluding_spaces": text.chars().filter(|c| !c.is_whitespace()).count(),
        "graphemes": text.graphemes(true).count(),
        "letters": text.chars().filter(|c| c.is_alphabetic()).count(),
        "digits": text.chars().filter(|c| c.is_numeric()).count(),
        "spaces": text.chars().filter(|c| c.is_whitespace()).count(),
        "words": text.unicode_words().count(),
        "whitespace_separated_tokens": text.split_whitespace().count(),
        "lines": if text.is_empty() { 0 } else { text.lines().count() },
        "bytes_utf8": text.len(),
    });

    let finds = args::str_list(a, "find")?;
    if !finds.is_empty() {
        let hay = fold(text);
        let mut results = Vec::new();
        for f in &finds {
            if f.is_empty() {
                return Err("'find' entries must not be empty".into());
            }
            let needle = fold(f);
            let mut positions = Vec::new();
            for (ci, (bi, _)) in hay.char_indices().enumerate() {
                if hay[bi..].starts_with(needle.as_str()) {
                    positions.push(ci);
                }
            }
            let mut r = json!({
                "find": f,
                "count": hay.matches(needle.as_str()).count(),
                "count_overlapping": positions.len(),
                "positions": positions.iter().take(MAX_POSITIONS).collect::<Vec<_>>(),
            });
            if positions.len() > MAX_POSITIONS {
                r["positions_note"] = json!(format!(
                    "first {MAX_POSITIONS} of {} shown",
                    positions.len()
                ));
            }
            results.push(r);
        }
        out["occurrences"] = Value::Array(results);
        out["positions_are"] = json!("0-based character indexes");
    }

    if args::opt_bool(a, "frequency", false) {
        let mut freq: HashMap<String, usize> = HashMap::new();
        for g in text.graphemes(true) {
            if g.chars().all(char::is_whitespace) {
                continue;
            }
            *freq.entry(fold(g)).or_insert(0) += 1;
        }
        let mut list: Vec<(String, usize)> = freq.into_iter().collect();
        list.sort_by(|x, y| y.1.cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
        out["frequency"] = Value::Array(
            list.into_iter()
                .take(300)
                .map(|(k, n)| json!([k, n]))
                .collect(),
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strawberry() {
        let v = run(&json!({"text": "strawberry", "find": ["r"]})).unwrap();
        assert_eq!(v["characters"], 10);
        assert_eq!(v["occurrences"][0]["count"], 3);
        assert_eq!(v["occurrences"][0]["positions"], json!([2, 7, 8]));
    }

    #[test]
    fn words_lines_and_case() {
        let v = run(&json!({"text": "Hello, world!\nDon't panic.", "find": "o"})).unwrap();
        assert_eq!(v["words"], 4);
        assert_eq!(v["lines"], 2);
        assert_eq!(v["characters"], 26);
        assert_eq!(v["occurrences"][0]["count"], 3);
        let v = run(&json!({"text": "Aa", "find": ["a"], "case_sensitive": true})).unwrap();
        assert_eq!(v["occurrences"][0]["count"], 1);
    }

    #[test]
    fn overlapping_and_unicode() {
        let v = run(&json!({"text": "aaaa", "find": ["aa"]})).unwrap();
        assert_eq!(v["occurrences"][0]["count"], 2);
        assert_eq!(v["occurrences"][0]["count_overlapping"], 3);
        let v = run(&json!({"text": "مرحبا 👋🏽"})).unwrap();
        assert_eq!(v["letters"], 5);
        assert_eq!(v["graphemes"], 7);
        assert_eq!(v["words"], 1);
    }

    #[test]
    fn frequency() {
        let v = run(&json!({"text": "banana", "frequency": true})).unwrap();
        assert_eq!(v["frequency"][0], json!(["a", 3]));
        assert_eq!(v["frequency"][1], json!(["n", 2]));
    }
}
