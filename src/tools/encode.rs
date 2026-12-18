//! `encode`: hashes and encodings, computed rather than imagined.

use super::{args, Tool};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use serde_json::{json, Value};
use sha2::{Digest, Sha256, Sha512};
use std::fs::File;
use std::io::Read;

pub const TOOL: Tool = Tool {
    name: "encode",
    title: "Hashes and encodings",
    description: "Compute hashes and encodings exactly; never write a hash or base64 string from \
memory. Operations: sha256, sha512 (of `text`, or of a local file at `path`, e.g. to verify a \
download; give `expected` to compare), base64_encode, base64_decode, base64url_encode, hex_encode, \
hex_decode, url_encode, url_decode.",
    schema,
    example,
    run,
};

const OPS: [&str; 10] = [
    "sha256",
    "sha512",
    "base64_encode",
    "base64_decode",
    "base64url_encode",
    "base64url_decode",
    "hex_encode",
    "hex_decode",
    "url_encode",
    "url_decode",
];

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "operation": {"type": "string", "enum": OPS},
            "text": {"type": "string"},
            "path": {"type": "string", "description": "A local file to hash or encode instead of text"},
            "expected": {"type": "string", "description": "A hash to compare the result with"}
        },
        "required": ["operation"]
    })
}

fn example() -> Value {
    json!({"operation": "sha256", "text": "hello", "expected": "2CF24DBA5FB0A30E26E83B2AC5B9E29E1B161E5C1FA7425E73043362938B9824"})
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest_file<D: Digest>(path: &str) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("cannot open '{path}': {e}"))?;
    let mut hasher = D::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("cannot read '{path}': {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    let clean: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':')
        .collect();
    let clean = clean.strip_prefix("0x").unwrap_or(&clean);
    if !clean.len().is_multiple_of(2) || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("not valid hex: it needs an even number of 0-9 a-f characters".into());
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

fn url_encode(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

fn url_decode(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let pair = bytes
                .get(i + 1..i + 3)
                .ok_or("'%' must be followed by two hex digits")?;
            let s =
                std::str::from_utf8(pair).map_err(|_| "'%' must be followed by two hex digits")?;
            out.push(
                u8::from_str_radix(s, 16).map_err(|_| format!("'%{s}' is not a valid escape"))?,
            );
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(out)
}

/// Decoded bytes as text when they are UTF-8, otherwise as hex.
fn bytes_out(b: Vec<u8>) -> Value {
    match String::from_utf8(b) {
        Ok(s) => json!(s),
        Err(e) => json!({"binary_hex": hex(e.as_bytes())}),
    }
}

fn run(a: &Value) -> Result<Value, String> {
    let op = args::req_str(a, "operation")?.trim().to_ascii_lowercase();
    if !OPS.contains(&op.as_str()) {
        return Err(format!(
            "unknown operation '{op}'. Use one of: {}",
            OPS.join(", ")
        ));
    }
    let text = args::opt_str(a, "text");
    let path = args::opt_str(a, "path");
    let result: Value = match (text, path) {
        (None, Some(p)) if op == "sha256" => json!(digest_file::<Sha256>(p)?),
        (None, Some(p)) if op == "sha512" => json!(digest_file::<Sha512>(p)?),
        (None, None) => return Err("give 'text' (or 'path' for a file)".into()),
        _ => {
            let input: Vec<u8> = match (text, path) {
                (Some(t), _) => t.as_bytes().to_vec(),
                (None, Some(p)) => {
                    let meta =
                        std::fs::metadata(p).map_err(|e| format!("cannot read '{p}': {e}"))?;
                    if meta.len() > 20 * 1024 * 1024 {
                        return Err(format!("'{p}' is larger than 20 MB"));
                    }
                    std::fs::read(p).map_err(|e| format!("cannot read '{p}': {e}"))?
                }
                (None, None) => unreachable!(),
            };
            match op.as_str() {
                "sha256" => json!(hex(&Sha256::digest(&input))),
                "sha512" => json!(hex(&Sha512::digest(&input))),
                "base64_encode" => json!(STANDARD.encode(&input)),
                "base64url_encode" => json!(URL_SAFE_NO_PAD.encode(&input)),
                "base64_decode" | "base64url_decode" => {
                    let s: String = String::from_utf8_lossy(&input)
                        .chars()
                        .filter(|c| !c.is_whitespace() && *c != '=')
                        .collect();
                    let decoded = if s.contains('-') || s.contains('_') {
                        URL_SAFE_NO_PAD.decode(s.as_bytes())
                    } else {
                        STANDARD_NO_PAD.decode(s.as_bytes())
                    };
                    bytes_out(decoded.map_err(|e| format!("not valid base64: {e}"))?)
                }
                "hex_encode" => json!(hex(&input)),
                "hex_decode" => bytes_out(unhex(&String::from_utf8_lossy(&input))?),
                "url_encode" => json!(url_encode(&input)),
                _ => bytes_out(url_decode(&input)?),
            }
        }
    };
    let mut out = json!({"operation": op, "result": result});
    if let Some(expected) = args::opt_str(a, "expected") {
        let got = out["result"].as_str().unwrap_or("").to_ascii_lowercase();
        out["matches_expected"] = json!(got == expected.trim().to_ascii_lowercase());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(op: &str, text: &str) -> Value {
        run(&json!({"operation": op, "text": text})).unwrap()["result"].clone()
    }

    #[test]
    fn hashes() {
        assert_eq!(
            r("sha256", "hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(
            r("sha256", ""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert!(r("sha512", "abc")
            .as_str()
            .unwrap()
            .starts_with("ddaf35a193617aba"));
        assert_eq!(run(&super::example()).unwrap()["matches_expected"], true);
    }

    #[test]
    fn file_hash_matches_text_hash() {
        let p = std::env::temp_dir().join(format!("rigor-test-{}.txt", std::process::id()));
        std::fs::write(&p, "hello").unwrap();
        let v = run(&json!({"operation": "sha256", "path": p.to_str().unwrap()})).unwrap();
        std::fs::remove_file(&p).ok();
        assert_eq!(v["result"], r("sha256", "hello"));
    }

    #[test]
    fn encodings() {
        assert_eq!(r("base64_encode", "hello"), "aGVsbG8=");
        assert_eq!(r("base64_decode", "aGVsbG8="), "hello");
        assert_eq!(r("base64_decode", "aGVsbG8"), "hello");
        assert_eq!(r("hex_encode", "hi"), "6869");
        assert_eq!(r("hex_decode", "0x6869"), "hi");
        assert_eq!(r("url_encode", "a b&c/é"), "a%20b%26c%2F%C3%A9");
        assert_eq!(r("url_decode", "a%20b%26c%2F%C3%A9"), "a b&c/é");
        assert_eq!(r("hex_decode", "ff00")["binary_hex"], "ff00");
        assert!(run(&json!({"operation": "base64_decode", "text": "!!!"})).is_err());
    }
}
