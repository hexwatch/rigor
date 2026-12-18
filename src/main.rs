use rigor::{mcp, tools, VERSION};
use serde_json::{json, Value};
use std::io::{IsTerminal, Read};
use std::process::ExitCode;

const HELP: &str = "\
rigor: exact tools for AI assistants (a Model Context Protocol server)

USAGE
  rigor                      run as an MCP server on stdin/stdout (what AI apps start)
  rigor tools                list the tools
  rigor calc <expression>    e.g.  rigor calc \"0.1 + 0.2\"   rigor calc \"2^128\"
  rigor count <text>         count characters, words and letters
  rigor <tool> <json | ->    run any tool with JSON arguments; '-' reads them from stdin
  rigor examples             run every tool once with an example
  rigor schema               print the tool list as an MCP client sees it
  rigor --version

ADD IT TO AN AI APP
  Claude Code:  claude mcp add rigor -- <full path to rigor>
  Others (Claude Desktop, Codex, Cursor, VS Code, Gemini CLI, Windsurf):
                https://github.com/hexwatch/rigor#set-it-up
";

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let first = argv.first().map(String::as_str);
    match first {
        None | Some("serve") | Some("mcp") => {
            if std::io::stdin().is_terminal() {
                eprintln!("rigor {VERSION}: MCP server waiting for a client on stdin (Ctrl+C to quit, `rigor help` for commands)");
            }
            match mcp::serve() {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("rigor: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("-V") | Some("--version") | Some("version") => {
            println!("rigor {VERSION}");
            ExitCode::SUCCESS
        }
        Some("-h") | Some("--help") | Some("help") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("tools") => {
            for t in tools::all() {
                println!("{:<14} {}", t.name, t.title);
            }
            ExitCode::SUCCESS
        }
        Some("schema") => {
            let list = json!({ "tools": mcp::tool_list() });
            println!(
                "{}",
                serde_json::to_string_pretty(&list).unwrap_or_default()
            );
            ExitCode::SUCCESS
        }
        Some("examples") => {
            let mut ok = true;
            for t in tools::all() {
                let a = (t.example)();
                println!("$ rigor {} '{}'", t.name, a);
                match tools::call(t.name, &a) {
                    Ok(v) => println!("{}\n", serde_json::to_string_pretty(&v).unwrap_or_default()),
                    Err(e) => {
                        ok = false;
                        println!("error: {e}\n");
                    }
                }
            }
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("calc") | Some("calculate") if argv.len() > 1 && !looks_like_json(&argv[1]) => {
            run_tool("calculate", json!({ "expression": argv[1..].join(" ") }))
        }
        Some("count") | Some("count_text") if argv.len() > 1 && !looks_like_json(&argv[1]) => {
            run_tool("count_text", json!({ "text": argv[1..].join(" ") }))
        }
        Some(name) => {
            let name = match name {
                "calc" => "calculate",
                "count" => "count_text",
                "date" | "time" => "datetime",
                "table" => "analyze_table",
                "units" | "convert" => "convert_units",
                "diff" => "diff_text",
                "json" => "json_query",
                other => other,
            };
            if tools::find(name).is_none() {
                eprintln!("rigor: unknown command '{name}'\n\n{HELP}");
                return ExitCode::from(2);
            }
            let raw = match argv.get(1).map(String::as_str) {
                None => "{}".to_string(),
                Some("-") => {
                    let mut s = String::new();
                    if let Err(e) = std::io::stdin().read_to_string(&mut s) {
                        eprintln!("rigor: cannot read stdin: {e}");
                        return ExitCode::FAILURE;
                    }
                    s
                }
                Some(s) => s.to_string(),
            };
            match serde_json::from_str::<Value>(&raw) {
                Ok(a) => run_tool(name, a),
                Err(e) => {
                    eprintln!("rigor: the arguments must be JSON ({e})");
                    ExitCode::from(2)
                }
            }
        }
    }
}

fn looks_like_json(s: &str) -> bool {
    s.trim_start().starts_with('{')
}

fn run_tool(name: &str, a: Value) -> ExitCode {
    match tools::call(name, &a) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
