# Claude Code stream-json fixtures

Real captures from `claude -p --output-format stream-json --verbose` (Claude Code 2.1.334, model haiku, 2026-12-11), sanitized:
hook events and the long MCP tool list are removed; local paths, folder ids, session, message, request, tool and event ids are replaced with obviously fake values (`00000000-0000-4000-8000-...`, `msg_000...`, `toolu_000...`). Numbers are real except the rate limit utilization.

- `pong-streamed.jsonl`: partial messages on (`--include-partial-messages`), one text turn.
- `pong-lean.jsonl`: lean episode flags, no partial messages.
- `tool-read-streamed.jsonl`: one tool call (Read) with input_json_delta partials, the user tool_result message, then the final text.

Lean episode flags used: `--strict-mcp-config --disable-slash-commands --setting-sources project --tools "Read,Bash" --permission-mode dontAsk --no-session-persistence`.
A trivial prompt cost 82,673 cache-creation tokens with a full personal setup and about 7.4k with these flags (measured).
