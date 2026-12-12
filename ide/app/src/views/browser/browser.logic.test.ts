import { test } from "node:test";
import assert from "node:assert/strict";
import { displayUrl, isLocal, frameWidth, hostOf, move, normalizeAddress, pushRecent, search, security, visit } from "./browser.logic.ts";

const S = "https://duckduckgo.com/?q=%s";

test("normalizeAddress: local servers get http", () => {
  assert.equal(normalizeAddress("localhost:5173", S), "http://localhost:5173");
  assert.equal(normalizeAddress("localhost:5173/pricing", S), "http://localhost:5173/pricing");
  assert.equal(normalizeAddress("127.0.0.1:8080", S), "http://127.0.0.1:8080");
  assert.equal(normalizeAddress("192.168.1.4", S), "http://192.168.1.4");
  assert.equal(normalizeAddress("devbox:3000", S), "http://devbox:3000");
});

test("normalizeAddress: domains get https, full URLs stay", () => {
  assert.equal(normalizeAddress("svelte.dev/docs", S), "https://svelte.dev/docs");
  assert.equal(normalizeAddress("  example.com ", S), "https://example.com");
  assert.equal(normalizeAddress("http://example.com/a?b=1", S), "http://example.com/a?b=1");
  assert.equal(normalizeAddress("about:blank", S), "about:blank");
});

test("normalizeAddress: everything else searches, unsafe schemes too", () => {
  assert.equal(normalizeAddress("svelte runes", S), "https://duckduckgo.com/?q=svelte%20runes");
  assert.equal(normalizeAddress("javascript:alert(1)", S), "https://duckduckgo.com/?q=javascript%3Aalert(1)");
  assert.equal(normalizeAddress("hello", S), "https://duckduckgo.com/?q=hello");
  assert.equal(normalizeAddress("   ", S), null);
});

// A typed or pasted Windows path became a web search, so local files never opened.
test("normalizeAddress: a local file path becomes a file address", () => {
  assert.equal(normalizeAddress("C:\\Users\\me\\site\\index.html", S), "file:///C:/Users/me/site/index.html");
  assert.equal(normalizeAddress("c:/Users/me/my site/index.html", S), "file:///c:/Users/me/my%20site/index.html");
  assert.equal(normalizeAddress('"C:\\Users\\me\\my site\\a#b.html"', S), "file:///C:/Users/me/my%20site/a%23b.html");
  assert.equal(normalizeAddress("file:///C:/Users/me/a.html", S), "file:///C:/Users/me/a.html");
  // A share on another computer is not turned into a file address (the backend refuses it).
  assert.notEqual(normalizeAddress("\\\\server\\share\\a.html", S)?.startsWith("file:"), true);
});

test("pane labels always carry the browser- prefix the backend requires", async () => {
  const { paneLabel } = await import("./browser.logic.ts");
  assert.equal(paneLabel("page", "s1"), "browser-main");
  assert.match(paneLabel("panel", "s1"), /^browser-[A-Za-z0-9_-]{1,40}$/);
  assert.match(paneLabel("panel", "a:b/c d"), /^browser-[A-Za-z0-9_-]{1,40}$/);
  assert.match(paneLabel("panel", "x".repeat(80)), /^browser-[A-Za-z0-9_-]{1,40}$/);
  assert.notEqual(paneLabel("panel", "s1"), paneLabel("panel", "s2"));
  assert.notEqual(paneLabel("panel", "s1"), "browser-main");
});

test("search falls back when the template has no %s", () => {
  assert.equal(search("a b", "https://example.com"), "https://duckduckgo.com/?q=a%20b");
  assert.equal(search("x", "https://www.google.com/search?q=%s"), "https://www.google.com/search?q=x");
  assert.equal(search("a b", "https://duckduckgo.com/?q={query}"), "https://duckduckgo.com/?q=a%20b");
});

test("security", () => {
  assert.equal(security("https://svelte.dev"), "secure");
  assert.equal(security("http://localhost:5173/"), "local");
  assert.equal(security("http://example.com"), "insecure");
  assert.equal(security("about:blank"), "none");
  assert.equal(security("not a url"), "none");
});

test("isLocal", () => {
  assert.equal(isLocal("http://localhost:5173"), true);
  assert.equal(isLocal("https://duckduckgo.com/"), false);
});

test("displayUrl and hostOf", () => {
  assert.equal(displayUrl("http://localhost:5173/"), "localhost:5173");
  assert.equal(displayUrl("https://svelte.dev/docs?x=1#a"), "svelte.dev/docs?x=1#a");
  assert.equal(displayUrl("about:blank"), "about:blank");
  assert.equal(hostOf("http://localhost:5173/pricing"), "localhost:5173");
});

test("pushRecent dedupes and caps", () => {
  let l = pushRecent([], { url: "a", title: "A", at: 1 });
  l = pushRecent(l, { url: "b", title: "B", at: 2 });
  l = pushRecent(l, { url: "a", title: "A2", at: 3 });
  assert.deepEqual(l.map((s) => s.url), ["a", "b"]);
  assert.equal(l[0].title, "A2");
  for (let i = 0; i < 20; i++) l = pushRecent(l, { url: `u${i}`, title: "", at: i }, 8);
  assert.equal(l.length, 8);
});

test("visit and move keep a browser style history", () => {
  let h = { entries: [] as string[], index: -1 };
  h = visit(h, "a");
  h = visit(h, "b");
  h = visit(h, "c");
  h = move(h, -2);
  assert.equal(h.entries[h.index], "a");
  h = visit(h, "d");
  assert.deepEqual(h.entries, ["a", "d"]);
  assert.equal(visit(h, "d"), h);
  assert.equal(move(h, 5).index, 1);
});

test("frameWidth", () => {
  assert.equal(frameWidth("fill", 900.6), 900);
  assert.equal(frameWidth(390, 900), 390);
  assert.equal(frameWidth(1280, 900), 900);
});
