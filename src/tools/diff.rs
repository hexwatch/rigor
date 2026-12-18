//! `diff_text`: exactly what changed between two texts.

use super::{args, Tool};
use serde_json::{json, Value};
use similar::{ChangeTag, TextDiff};

pub const TOOL: Tool = Tool {
    name: "diff_text",
    title: "Compare two texts",
    description: "Show exactly what changed between two texts, instead of eyeballing them. Mode \
`lines` (default) returns a unified diff like git; `words` and `chars` return the text with \
removals marked [-like this-] and additions {+like this+}. Also returns counts and a similarity \
ratio from 0 to 1.",
    schema,
    example,
    run,
};

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "old": {"type": "string"},
            "new": {"type": "string"},
            "mode": {"type": "string", "enum": ["lines", "words", "chars"]},
            "context": {"type": "integer", "description": "Unchanged lines around each change (lines mode, default 3)"},
            "old_name": {"type": "string"},
            "new_name": {"type": "string"}
        },
        "required": ["old", "new"]
    })
}

fn example() -> Value {
    json!({"old": "The quick brown fox jumps.", "new": "The quick red fox jumped.", "mode": "words"})
}

fn run(a: &Value) -> Result<Value, String> {
    let old = args::req_str(a, "old")?;
    let new = args::req_str(a, "new")?;
    if old.len() + new.len() > 8 << 20 {
        return Err("texts are larger than 8 MB together".into());
    }
    let mode = match args::opt_str(a, "mode")
        .unwrap_or("lines")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "lines" | "line" => "lines",
        "words" | "word" => "words",
        "chars" | "char" | "characters" => "chars",
        other => return Err(format!("unknown mode '{other}': use lines, words or chars")),
    };
    let diff = match mode {
        "lines" => TextDiff::from_lines(old, new),
        "words" => TextDiff::from_words(old, new),
        _ => TextDiff::from_chars(old, new),
    };

    let (mut same, mut removed, mut added) = (0usize, 0usize, 0usize);
    let mut inline = String::new();
    let mut current: Option<ChangeTag> = None;
    for ch in diff.iter_all_changes() {
        let tag = ch.tag();
        let value = ch.value();
        if mode != "words" || !value.trim().is_empty() {
            match tag {
                ChangeTag::Equal => same += 1,
                ChangeTag::Delete => removed += 1,
                ChangeTag::Insert => added += 1,
            }
        }
        if current != Some(tag) {
            close(&mut inline, current);
            match tag {
                ChangeTag::Delete => inline.push_str("[-"),
                ChangeTag::Insert => inline.push_str("{+"),
                ChangeTag::Equal => {}
            }
            current = Some(tag);
        }
        inline.push_str(value);
    }
    close(&mut inline, current);

    let ratio = (f64::from(diff.ratio()) * 10_000.0).round() / 10_000.0;
    let mut out = json!({
        "identical": old == new,
        "mode": mode,
        "similarity": ratio,
        "unchanged": same,
        "removed": removed,
        "added": added,
        "counted_in": mode,
    });
    if mode == "lines" {
        let context = args::opt_i64(a, "context")?.unwrap_or(3).clamp(0, 1000) as usize;
        let on = args::opt_str(a, "old_name").unwrap_or("old");
        let nn = args::opt_str(a, "new_name").unwrap_or("new");
        out["unified_diff"] = json!(diff
            .unified_diff()
            .context_radius(context)
            .header(on, nn)
            .to_string());
    } else {
        out["marked"] = json!(inline);
    }
    Ok(out)
}

fn close(s: &mut String, tag: Option<ChangeTag>) {
    match tag {
        Some(ChangeTag::Delete) => s.push_str("-]"),
        Some(ChangeTag::Insert) => s.push_str("+}"),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        let v = run(
            &json!({"old": "the quick brown fox", "new": "the quick red fox", "mode": "words"}),
        )
        .unwrap();
        let m = v["marked"].as_str().unwrap();
        assert!(m.contains("[-brown-]"), "{m}");
        assert!(m.contains("{+red+}"), "{m}");
        assert_eq!(v["removed"], 1);
        assert_eq!(v["added"], 1);
        assert_eq!(v["identical"], false);
    }

    #[test]
    fn lines_unified() {
        let v = run(&json!({"old": "a\nb\nc\n", "new": "a\nB\nc\n"})).unwrap();
        let u = v["unified_diff"].as_str().unwrap();
        assert!(u.contains("-b\n"), "{u}");
        assert!(u.contains("+B\n"), "{u}");
        assert!(u.contains("--- old"), "{u}");
        let v = run(&json!({"old": "same", "new": "same"})).unwrap();
        assert_eq!(v["identical"], true);
        assert_eq!(v["similarity"], 1.0);
    }

    #[test]
    fn chars() {
        let v = run(&json!({"old": "colour", "new": "color", "mode": "chars"})).unwrap();
        assert_eq!(v["marked"], "colo[-u-]r");
    }
}
