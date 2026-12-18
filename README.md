<h1 align="center">Rigor</h1>

<p align="center"><b>Exact answers for the things AI models guess at.</b><br>
Math, counting, dates and time zones, tables, units, regex, diffs, JSON, hashes and randomness,<br>
in one small offline MCP server for Claude, Codex, Cursor, VS Code and other AI apps.</p>

<p align="center">
<a href="https://github.com/hexwatch/rigor/actions/workflows/ci.yml"><img src="https://github.com/hexwatch/rigor/actions/workflows/ci.yml/badge.svg" alt="ci"></a>
<a href="https://github.com/hexwatch/rigor/releases/latest"><img src="https://img.shields.io/github/v/release/hexwatch/rigor?color=38e8b0" alt="release"></a>
<img src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-0b111c" alt="platforms">
<img src="https://img.shields.io/badge/network-none-38e8b0" alt="no network">
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-0b111c" alt="MIT"></a>
</p>

Language models predict text. That makes them great at language and
unreliable at anything that has to be *exactly* right: adding a column of
prices, counting the letters in a word, working out what weekday a date falls
on, converting time zones around a daylight-saving change, or writing a regex
that actually matches. They answer confidently either way.

Rigor gives the model tools that compute those answers instead of predicting
them. Connect it once and your assistant can call it whenever precision
matters, and quote a result it can trust.

```text
you:   What's 0.1 + 0.2, and how many r's are in "strawberry"?
model: (calls calculate)  → 0.3, exact
       (calls count_text) → 3, at positions 2, 7 and 8
```

## The tools

| Tool | What it does exactly |
|---|---|
| `calculate` | Arithmetic on fractions of any size: `0.1 + 0.2 = 0.3`, `2^200`, `50!`, `choose(52, 5)`, `round(2.675, 2) = 2.68`. Says when a result can only be approximate (`sqrt(2)`). |
| `count_text` | Characters, letters, words, lines, bytes, and every occurrence of a letter or phrase with its position. |
| `datetime` | The real current time in any zone, conversions between IANA time zones with daylight saving, adding months/days/business days, differences between dates, weekday and ISO week. Configurable weekends (Saturday/Sunday or Friday/Saturday) and holidays. |
| `analyze_table` | Sum, mean, median, min, max and counts of CSV or JSON data, with filters, group-by totals and sorting. Sums are exact to the cent. |
| `convert_units` | Length, mass, time, temperature, data (kB vs KiB), speed, area, volume, energy, power, pressure, with exact factors. |
| `regex` | Runs a pattern for real: every match, position and group, whether the whole text matches, and the result of a replacement. |
| `diff_text` | What changed between two texts: a git-style diff, or word/character changes marked inline. |
| `json_query` | Validates JSON (exact line and column of errors) and extracts values by path, with exact totals of numbers. |
| `encode` | SHA-256/512 of text or files (verify a download), base64, hex and URL encoding. |
| `random` | Real randomness from the OS: integers, picks, shuffles, UUIDs, passwords. |

Every tool is read-only. Rigor never touches the network, needs no API key,
and only reads a local file when you give it a path.

## Install

**Download** the binary for your system from the
[latest release](https://github.com/hexwatch/rigor/releases/latest)
(Windows, macOS Intel/Apple Silicon, Linux x64/ARM64), unpack it, and note
the full path to `rigor` (`rigor.exe` on Windows).

**Or build it** with Rust installed:

```sh
cargo install --git https://github.com/hexwatch/rigor
```

Check that it works:

```sh
rigor calc "0.1 + 0.2"
rigor examples        # runs every tool once
```

## Set it up

Replace `/path/to/rigor` with the real path (on Windows, something like
`C:\\Tools\\rigor\\rigor.exe` inside JSON).

**Claude Code**

```sh
claude mcp add rigor --scope user -- /path/to/rigor
```

**Claude Desktop**: Settings → Developer → Edit Config
(`claude_desktop_config.json`), then restart Claude:

```json
{
  "mcpServers": {
    "rigor": { "command": "/path/to/rigor" }
  }
}
```

**OpenAI Codex CLI**: `~/.codex/config.toml`

```toml
[mcp_servers.rigor]
command = "/path/to/rigor"
```

**Cursor** (`~/.cursor/mcp.json`), **Windsurf**
(`~/.codeium/windsurf/mcp_config.json`) and **Gemini CLI**
(`~/.gemini/settings.json`) use the same `mcpServers` block as Claude Desktop.

**VS Code** (Copilot agent mode): `.vscode/mcp.json`

```json
{
  "servers": {
    "rigor": { "type": "stdio", "command": "/path/to/rigor" }
  }
}
```

ChatGPT and Grok currently connect only to remote (HTTPS) MCP servers; an
HTTP mode is on the roadmap.

### Nudge your assistant to use it

Models use a tool more reliably when told when to. Add this to `CLAUDE.md`,
`AGENTS.md`, or your custom instructions:

```markdown
When an answer depends on arithmetic, counting, dates or times, time zones,
unit conversion, totals over data, a regex, a hash or randomness, use the
Rigor tools instead of working it out yourself, and quote their result.
```

## Command line

Rigor is also a handy calculator in a terminal:

```sh
rigor calc "1.15 * 240 - 3/8"
rigor count "How many words is this sentence?"
rigor datetime '{"operation": "diff", "start": "today", "end": "2027-01-01", "tz": "Asia/Riyadh"}'
echo '{"value": 26.2, "from": "mi", "to": "km"}' | rigor units -
rigor tools
```

## How it's built

- One static binary, about 3 MB, written in Rust. Starts in milliseconds.
- Numbers are exact fractions of big integers (`num-rational`), so decimal
  money math has no floating-point drift. Time zones come from the IANA
  database (`chrono-tz`); regexes use the linear-time `regex` crate.
- Speaks the Model Context Protocol over stdio (versions 2024-11-05 through
  2025-06-18).
- Every push runs the test suite on Linux, Windows and macOS. That includes
  a protocol test that starts the real binary and talks to it the way an AI
  app does, and a run of every tool's example.

## Roadmap

- [ ] `rigor serve --http` for apps that only support remote MCP (ChatGPT, Grok)
- [ ] Statistics: standard deviation, percentiles, correlation
- [ ] Number formatting and spelling out amounts in words (English, Arabic)
- [ ] Prayer times and Hijri calendar conversion
- [ ] Packages for winget, Homebrew and crates.io

## Contributing

Issues and pull requests are welcome, especially "the model got this wrong
and Rigor could have computed it". See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT, see [LICENSE](LICENSE).
