# Changelog

## 0.1.0 — 2026-12-18

First release.

- Ten tools over the Model Context Protocol (stdio): `calculate`,
  `count_text`, `datetime`, `analyze_table`, `convert_units`, `regex`,
  `diff_text`, `json_query`, `encode` and `random`.
- Exact arithmetic on big fractions; IANA time zones with daylight saving;
  business days with configurable weekends and holidays; exact sums over CSV
  and JSON.
- Command line: `rigor calc`, `rigor count`, `rigor <tool> <json>`,
  `rigor examples`, `rigor schema`.
- Prebuilt binaries for Windows (x64, ARM64), macOS (Apple Silicon, Intel)
  and Linux (x64, ARM64, static).
- Tests on Linux, Windows and macOS for every push, including a protocol test
  against the real binary.
