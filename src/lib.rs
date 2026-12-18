//! Rigor: exact tools for AI assistants, served over the Model Context Protocol.
//!
//! Language models predict text. They are good at that and unreliable at
//! arithmetic, counting, calendars and data. Rigor gives them tools that
//! compute the answer instead.

pub mod mcp;
pub mod tools;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
