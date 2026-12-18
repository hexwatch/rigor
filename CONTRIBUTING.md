# Contributing

The most useful contribution is a real case: *"my assistant got this wrong,
and it could have been computed."* Open an issue with the question, the wrong
answer, and what the right one is. That's how new tools and options get
chosen.

## Adding or changing a tool

Each tool is one file in `src/tools/` with a `TOOL` constant: a name, a
description written for the model (say when to use it, not only what it
does), a JSON schema, an example, and a `run` function from JSON arguments to
a JSON result. Register it in `src/tools/mod.rs`.

Rules the existing tools follow:

- Exact where possible. If a result is approximate or rounded, say so in the
  output.
- Read-only and offline. No network access, no writing files.
- Errors are short and tell the model how to fix its call.
- Lenient input: accept numbers sent as text and a single string where a list
  is expected.

## Checks

```sh
cargo test             # unit tests + protocol tests against the real binary
cargo run -- examples  # every tool's example
cargo fmt
cargo clippy --all-targets -- -D warnings
```

CI runs the same on Linux, Windows and macOS.
