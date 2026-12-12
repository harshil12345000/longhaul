# Codex exec --json fixtures

These are not real captures; they follow the documented event shapes
(`thread.started`, `turn.started`, `item.started` / `item.completed`, `turn.completed{usage}`,
`turn.failed`, `error`). Replace them with a sanitized real capture when one is allowed.

- `builder-ok.jsonl`: one command, one file change, one agent message, usage.
- `usage-limit.jsonl`: an `error` event and a failed turn for a usage limit.
