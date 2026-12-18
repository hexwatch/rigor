//! The tools Rigor offers. Each one is a plain function from JSON arguments to
//! a JSON result, so it can be tested without any protocol around it.

pub mod args;
pub mod calc;
pub mod count;
pub mod datetime;
pub mod diff;
pub mod encode;
pub mod json_query;
pub mod random;
pub mod regex_tool;
pub mod table;
pub mod units;

use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// JSON Schema of the arguments.
    pub schema: fn() -> Value,
    /// Arguments that must always work; used by the tests and `rigor examples`.
    pub example: fn() -> Value,
    pub run: fn(&Value) -> Result<Value, String>,
}

pub fn all() -> Vec<Tool> {
    vec![
        calc::TOOL,
        count::TOOL,
        datetime::TOOL,
        table::TOOL,
        units::TOOL,
        regex_tool::TOOL,
        diff::TOOL,
        json_query::TOOL,
        encode::TOOL,
        random::TOOL,
    ]
}

pub fn find(name: &str) -> Option<Tool> {
    all().into_iter().find(|t| t.name == name)
}

/// Run a tool. A bug in a tool becomes an error message, never a crash of the server.
pub fn call(name: &str, args: &Value) -> Result<Value, String> {
    let tool = find(name).ok_or_else(|| format!("unknown tool '{name}'"))?;
    let args = match args {
        Value::Null => json!({}),
        Value::Object(_) => args.clone(),
        _ => return Err("arguments must be a JSON object".into()),
    };
    match catch_unwind(AssertUnwindSafe(|| (tool.run)(&args))) {
        Ok(result) => result,
        Err(_) => Err(format!(
            "{name} failed unexpectedly; please report this at https://github.com/hexwatch/rigor/issues with the arguments you used"
        )),
    }
}
