import { test } from "node:test";
import assert from "node:assert/strict";
import type { AssistantItem, ToolCall } from "./chat.logic.ts";
import { initialChat, reduceAll, userSent } from "./chat.logic.ts";
import {
  imageRefs, toolImages, messageImages, imagesByItem, resolvePath, localUrls, normalizeLocalUrl, toolPreviews, messagePreviews,
  turnPreviews, newPreviews, fileUrl, previewLabel,
} from "./output.logic.ts";
import { VERBS, phaseOf, pickVerb, rotates, turnLog, elapsedWords, liveFrom, verbDelay } from "./working.logic.ts";

const paths = (t: string) => imageRefs(t).map((r) => (r.kind === "local" ? r.path : `remote:${r.url}`));
const tool = (name: string, input: unknown, result: string | null = "ok", isError = false): ToolCall => ({
  id: "t", name, inputJson: "", input, done: true, result, isError, startedAt: 0, endedAt: result === null ? null : 1,
});

// ------------------------------------------------------------------------------------------------ images

test("image paths: Windows, POSIX, relative, quoted, inline code", () => {
  assert.deepEqual(paths("Saved C:\\dev\\site\\shots\\home.png and C:/dev/site/shots/mobile.jpg."), ["C:\\dev\\site\\shots\\home.png", "C:/dev/site/shots/mobile.jpg"]);
  assert.deepEqual(paths("See /tmp/out/chart.svg, then ./docs/logo.webp"), ["/tmp/out/chart.svg", "./docs/logo.webp"]);
  assert.deepEqual(paths("The screenshot is in `screenshots/hero.avif`"), ["screenshots/hero.avif"]);
  assert.deepEqual(paths('Wrote "shots/with space.png" and \'a b/c.gif\''), ["shots/with space.png", "a b/c.gif"]);
  assert.deepEqual(paths("public/og-image.JPEG is ready"), ["public/og-image.JPEG"]);
});

test("image paths: no false hits, deduped, fences skipped", () => {
  assert.deepEqual(paths("Nothing here, just png and a file.pngx and image.png2"), []);
  assert.deepEqual(paths("shots/a.png then ./shots/a.png and SHOTS/A.PNG"), ["shots/a.png"]);
  assert.deepEqual(paths("```ts\nimport logo from './logo.svg';\n```\nDone."), []);
  assert.deepEqual(paths("Visit https://example.com/cat.png for more"), []);
  assert.equal(imageRefs(Array.from({ length: 10 }, (_, i) => `s/${i}.png`).join(" ")).length, 6);
});

test("markdown images: local, file URL, remote asks first", () => {
  assert.deepEqual(imageRefs("![Home page](shots/home.png)"), [{ kind: "local", path: "shots/home.png", alt: "Home page" }]);
  assert.deepEqual(imageRefs("![x](file:///C:/dev/a%20b.png)"), [{ kind: "local", path: "C:/dev/a b.png", alt: "x" }]);
  assert.deepEqual(imageRefs('![Logo](https://cdn.example.com/logo.png "the logo")'), [{ kind: "remote", url: "https://cdn.example.com/logo.png", alt: "Logo" }]);
  assert.deepEqual(imageRefs("![data](data:image/png;base64,AAAA)"), []);
});

test("tool images: Write or Read of an image, paths in command output, nothing while running or on error", () => {
  assert.deepEqual(toolImages(tool("Write", { file_path: "C:/p/out.svg" })), [{ kind: "local", path: "C:/p/out.svg", alt: "out.svg" }]);
  assert.deepEqual(toolImages(tool("Read", { file_path: "/p/shot.png" })), [{ kind: "local", path: "/p/shot.png", alt: "shot.png" }]);
  assert.deepEqual(toolImages(tool("Bash", { command: "node shot.mjs" }, "Saved screenshots/home.png (1280x800)")).map((r) => r.kind === "local" && r.path), ["screenshots/home.png"]);
  assert.deepEqual(toolImages(tool("Bash", { command: "x" }, null)), []);
  assert.deepEqual(toolImages(tool("Write", { file_path: "a.png" }, "fail", true)), []);
  assert.deepEqual(toolImages(tool("Edit", { file_path: "a.png" })), []);
});

test("message images are placed after the part that named them, once", () => {
  const item: AssistantItem = {
    kind: "assistant", key: "k", messageId: "m", streaming: false, model: "",
    parts: [{ kind: "tool", tool: tool("Bash", {}, "Saved shots/a.png") }, { kind: "text", text: "Here it is: ![Home](shots/a.png) and shots/b.png" }],
  };
  assert.deepEqual(messageImages(item).map((p) => [p.after, p.ref.kind === "local" && p.ref.path]), [[0, "shots/a.png"], [1, "shots/b.png"]]);
  // The text still streaming is not scanned (a half written path would flicker).
  assert.deepEqual(messageImages({ ...item, streaming: true }).map((p) => p.after), [0]);
});

test("images are deduped within a turn, the reply's text wins over the command that saved them", () => {
  const a: AssistantItem = { kind: "assistant", key: "a", messageId: "a", streaming: false, model: "", parts: [{ kind: "tool", tool: tool("Bash", {}, "Saved shots/a.png\nSaved shots/b.png") }] };
  const b: AssistantItem = { kind: "assistant", key: "b", messageId: "b", streaming: false, model: "", parts: [{ kind: "text", text: "![Desktop](shots/a.png)" }] };
  const c: AssistantItem = { ...b, key: "c", messageId: "c" };
  const map = imagesByItem([{ kind: "user", key: "u", text: "go", images: 0, echoed: false }, a, b, { kind: "user", key: "u2", text: "again", images: 0, echoed: false }, c]);
  assert.deepEqual(map.get("a")?.map((p) => p.key), ["shots/b.png"]);
  assert.deepEqual(map.get("b")?.map((p) => p.key), ["shots/a.png"]);
  // A later turn names it again: it shows again there.
  assert.deepEqual(map.get("c")?.map((p) => p.key), ["shots/a.png"]);
});

test("resolvePath keeps absolute paths and puts relative ones under the project", () => {
  assert.equal(resolvePath("shots/a.png", "C:\\dev\\site\\"), "C:/dev/site/shots/a.png");
  assert.equal(resolvePath("./a.png", "/home/p"), "/home/p/a.png");
  assert.equal(resolvePath("D:\\x\\a.png", "C:/dev"), "D:/x/a.png");
});

// ------------------------------------------------------------------------------------------------ preview URLs

test("local URLs: localhost forms, normalized, deduped", () => {
  assert.deepEqual(localUrls("  ➜  Local:   http://localhost:5173/\n  ➜  Network: use --host"), ["http://localhost:5173"]);
  assert.deepEqual(localUrls("Serving on http://0.0.0.0:8000 and http://127.0.0.1:3000/app."), ["http://localhost:8000", "http://127.0.0.1:3000/app"]);
  assert.deepEqual(localUrls("open http://[::1]:4321/docs, or http://localhost:5173/ again http://localhost:5173"), ["http://[::1]:4321/docs", "http://localhost:5173"]);
  assert.deepEqual(localUrls("https://example.com and localhost:3000 without a scheme"), []);
  assert.equal(normalizeLocalUrl("http://localhost:3000/!"), "http://localhost:3000");
});

test("tool previews: a new HTML file opens as a file URL, a dev server line as its address", () => {
  assert.deepEqual(toolPreviews(tool("Write", { file_path: "site/index.html" }), "C:\\dev\\p"), ["file:///C:/dev/p/site/index.html"]);
  assert.deepEqual(toolPreviews(tool("Bash", { command: "npm run dev" }, "VITE v6 ready in 300 ms\nLocal: http://localhost:5173/"), "/p"), ["http://localhost:5173"]);
  assert.deepEqual(toolPreviews(tool("Edit", { file_path: "a.html" }), "/p"), []);
  assert.deepEqual(toolPreviews(tool("Bash", {}, "http://localhost:1", true), "/p"), []);
  assert.equal(fileUrl("C:/a b/i.html"), "file:///C:/a%20b/i.html");
  assert.equal(previewLabel("file:///C:/a%20b/index.html"), "index.html");
  assert.equal(previewLabel("http://localhost:5173"), "localhost:5173");
});

test("turn previews: only the turn in flight, once per URL per chat, never after the person closed it", () => {
  let s = userSent(initialChat(), "old", 0, 1);
  s = reduceAll(s, [{ type: "message_done", message_id: "a", text: "Old server at http://localhost:3000", model: "", usage: { input_tokens: 0, output_tokens: 0, cache_read_tokens: 0, cache_creation_tokens: 0 } }], 2);
  s = userSent(s, "new", 0, 3);
  s = reduceAll(s, [
    { type: "tool_use_start", message_id: "b", tool_id: "t1", name: "Bash" },
    { type: "tool_use_done", tool_id: "t1", name: "Bash", input: { command: "npm run dev" } },
    { type: "tool_result", tool_id: "t1", content: "Local: http://localhost:5173/", is_error: false },
  ], 4);
  const found = turnPreviews(s.items, "/p");
  assert.deepEqual(found, ["http://localhost:5173"]);
  assert.deepEqual(newPreviews(found, new Set(), []), ["http://localhost:5173"]);
  assert.deepEqual(newPreviews(found, new Set(["http://localhost:5173"]), []), []);
  assert.deepEqual(newPreviews(found, new Set(), ["http://localhost:5173"]), []);
  const msg = s.items.find((i) => i.kind === "assistant") as AssistantItem;
  assert.deepEqual(messagePreviews(msg, "/p"), ["http://localhost:3000"]);
});

// ------------------------------------------------------------------------------------------------ working indicator

test("verbs never repeat twice in a row, and there are plenty", () => {
  const all = new Set(Object.values(VERBS).flat());
  assert.ok(all.size >= 16, `only ${all.size} verbs`);
  for (const v of ["Spinning up…", "Combobulating…", "Mulling it over…", "Tinkering…", "Wiring things up…", "Reading the room…"]) assert.ok(all.has(v), v);
  let seed = 7;
  const rand = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
  let prev: string | null = null;
  for (let i = 0; i < 500; i++) {
    const v = pickVerb("thinking", prev, rand);
    assert.notEqual(v, prev);
    assert.ok(VERBS.thinking.includes(v));
    prev = v;
  }
  // Even a rand that always says 0 moves on.
  assert.notEqual(pickVerb("reading", VERBS.reading[0], () => 0), VERBS.reading[0]);
  assert.equal(pickVerb("waiting", "Waiting for you"), "Waiting for you");
  assert.ok(!rotates("waiting") && rotates("editing"));
  for (let i = 0; i < 50; i++) {
    const d = verbDelay();
    assert.ok(d >= 2200 && d <= 3000);
  }
});

test("phase follows what Claude does", () => {
  let s = userSent(initialChat(), "go", 0, 1);
  assert.equal(phaseOf(s), "starting");
  s = reduceAll(s, [{ type: "thinking_delta", message_id: "m", text: "hmm" }], 2);
  assert.equal(phaseOf(s), "thinking");
  const run = (name: string, input: Record<string, string>) => reduceAll(s, [{ type: "tool_use_start", message_id: "m", tool_id: name, name }, { type: "tool_use_done", tool_id: name, name, input }], 3);
  assert.equal(phaseOf(run("Read", { file_path: "a" })), "reading");
  assert.equal(phaseOf(run("Grep", { pattern: "a" })), "reading");
  assert.equal(phaseOf(run("Edit", { file_path: "a" })), "editing");
  assert.equal(phaseOf(run("Bash", { command: "ls" })), "running");
  assert.equal(phaseOf(run("WebSearch", { query: "x" })), "web");
  assert.equal(phaseOf(run("Task", { description: "x" })), "delegating");
  s = reduceAll(s, [{ type: "text_delta", message_id: "m", text: "Here" }], 4);
  assert.equal(phaseOf(s), "writing");
  s = reduceAll(s, [{ type: "permission_request", request_id: "r", tool_id: null, tool_name: "Bash", input: {}, suggestions: [] }], 5);
  assert.equal(phaseOf(s), "waiting");
  assert.equal(phaseOf({ ...s, interrupting: true }), "stopping");
});

test("turn log holds the turn's thinking and tool chatter; live rows start after your message", () => {
  let s = userSent(initialChat(), "first", 0, 1);
  s = reduceAll(s, [{ type: "thinking_delta", message_id: "m0", text: "old thought" }, { type: "turn_result", ok: true, text: "", cost_usd: 0, duration_ms: 1, turns: 1, usage: { input_tokens: 0, output_tokens: 0, cache_read_tokens: 0, cache_creation_tokens: 0 }, stop_reason: null, error: null }], 2);
  assert.equal(liveFrom(s), -1);
  s = userSent(s, "second", 0, 3);
  s = reduceAll(s, [
    { type: "thinking_delta", message_id: "m1", text: "Look at the tests first." },
    { type: "tool_use_start", message_id: "m1", tool_id: "g", name: "Grep" },
    { type: "tool_use_done", tool_id: "g", name: "Grep", input: { pattern: "test\\(" } },
  ], 4);
  const log = turnLog(s.items, "/p");
  assert.deepEqual(log.thinking.map((t) => t.text), ["Look at the tests first."]);
  assert.deepEqual(log.tools.map((t) => [t.words, t.done]), [["Searching for test\\(", false]]);
  assert.equal(s.items[liveFrom(s)].kind, "user");
  assert.equal(elapsedWords(12_400), "12 s");
  assert.equal(elapsedWords(64_000), "1 min 4 s");
});
