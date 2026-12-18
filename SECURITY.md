# Security

Rigor runs on your machine with your permissions, started by an AI app.
What it can and can't do:

- **No network.** It opens no connections, so nothing an AI sends it leaves
  your machine through Rigor.
- **No writes.** It never creates, changes or deletes files.
- **Reads only files you name.** `analyze_table`, `json_query` and `encode`
  read a local file only when a call gives its `path`, up to a size limit.
  Your AI app shows each tool call, so you can see which file is read.
- **Bounded work.** Inputs, exact results, regex size, recursion depth and
  loop counts are capped, so a bad call returns an error instead of hanging
  or exhausting memory. A panic inside a tool is caught and returned as an
  error; the server keeps running.

Please report vulnerabilities privately through GitHub's
[security advisories](https://github.com/hexwatch/rigor/security/advisories/new)
rather than a public issue.
