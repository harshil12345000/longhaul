import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_SETTINGS, RANGES, getPath, settingPaths } from "./defaults.ts";
import { ENTRIES, GROUPS, entry } from "./catalog.ts";
import {
  accentFor, isNoop, clampNumber, fixHint, formatBytes, formatMinutes, formatUptime, inversePatch, leaves, ledgerFromListing,
  matchesQuery, modelChoices, noneReady, parseNumber, providerStatus, search, sumBlobs, summarize, validateHttpUrl,
  validatePattern, validateSearchUrl,
} from "./settings.logic.ts";

test("every field of Settings has a catalog entry and every group has entries", () => {
  for (const p of settingPaths(DEFAULT_SETTINGS)) assert.doesNotThrow(() => entry(p), `no catalog entry for ${p}`);
  for (const g of GROUPS) assert.ok(ENTRIES.some((e) => e.group === g.id), `group ${g.id} has no entries`);
});

test("every numeric range path exists in the defaults and the default sits inside it", () => {
  for (const [path, r] of Object.entries(RANGES)) {
    const v = getPath(DEFAULT_SETTINGS, path);
    assert.equal(typeof v, "number", path);
    assert.ok((v as number) >= r.min && (v as number) <= r.max, `${path} default ${v} outside ${r.min}..${r.max}`);
  }
});

test("copy has no dashes used as punctuation", () => {
  for (const e of ENTRIES) {
    for (const text of [e.label, e.desc ?? ""]) assert.ok(!/[\u2013\u2014]| - /.test(text), `${e.id}: ${text}`);
  }
});

test("copy uses the product vocabulary, not the old words", () => {
  const banned = /(obligations?|oracles?|parley|retire[ds]?|ledger|quota|fuel|episodes?|blobs?|runs|measure tuple)|(a|the|this|each) run/i;
  for (const e of ENTRIES) {
    for (const text of [e.label, e.desc ?? ""]) assert.ok(!banned.test(text), `${e.id}: ${text}`);
  }
  for (const g of GROUPS) assert.ok(!banned.test(g.label + " " + g.blurb), g.id);
  assert.equal(GROUPS.find((g) => g.id === "runs")?.label, "Autopilot", "the Runs group is now Autopilot, with the same id");
  assert.ok(search("run").ids.has("runs.max_tokens"), "old words still find the row");
  assert.ok(search("obligation").ids.has("runs.attempts_per_obligation"));
  assert.ok(search("advanced").ids.has("general.show_advanced"));
});

test("the Long-horizon default row is in General and search finds it", () => {
  const e = entry("general.long_horizon_default");
  assert.equal(e.group, "general");
  assert.equal(e.label, "New chats start with Long-horizon on");
  assert.match(e.desc ?? "", /^Longhaul plans first, then offers to run big work as a checked job\./);
  for (const q of ["long horizon", "long-horizon", "plan first", "checked job", "new chat"]) {
    assert.ok(search(q).ids.has("general.long_horizon_default"), q);
  }
  assert.equal(search("long horizon").perGroup.appearance, 0);
});

test("search needs every word and also reads the group name", () => {
  assert.equal(matchesQuery("", "anything"), true);
  assert.equal(matchesQuery("dark mode", "Theme: dark or light mode"), true);
  assert.equal(matchesQuery("dark zebra", "Theme dark light"), false);
  const r = search("terminal");
  assert.ok(r.perGroup.terminal >= 5, "a group name shows the whole group");
  assert.ok(r.ids.has("terminal.cursor_blink"));
  const hue = search("hue");
  assert.ok(hue.ids.has("appearance.accent_hue"));
  assert.equal(hue.perGroup.general, 0);
  assert.equal(search("zzzzqqq").total, 0);
  assert.equal(search("").total, ENTRIES.length);
});

test("inversePatch puts back the old value of exactly the touched fields", () => {
  const patch = { appearance: { theme: "light", zoom: 1.2 }, runs: { allowed_commands: ["x"] } };
  const inv = inversePatch(DEFAULT_SETTINGS, patch) as typeof patch;
  assert.deepEqual(inv, { appearance: { theme: "dark", zoom: 1 }, runs: { allowed_commands: DEFAULT_SETTINGS.runs.allowed_commands } });
  assert.notEqual((inv.runs.allowed_commands as unknown), DEFAULT_SETTINGS.runs.allowed_commands, "a copy, not the same list");
});

test("inversePatch restores keybindings by action, and unbinds an action that had none", () => {
  const before = { ...DEFAULT_SETTINGS, keybindings: [{ action: "palette.open", keys: "Ctrl+K" }] };
  const inv = inversePatch(before, { keybindings: [{ action: "palette.open", keys: "Ctrl+J" }, { action: "view.chat", keys: "Ctrl+9" }] }) as {
    keybindings: Array<{ action: string; keys: string }>;
  };
  assert.deepEqual(inv.keybindings, [{ action: "palette.open", keys: "Ctrl+K" }, { action: "view.chat", keys: "" }]);
});

test("isNoop spots a patch that changes nothing", () => {
  assert.equal(isNoop(DEFAULT_SETTINGS, { appearance: { theme: "dark" } }), true);
  assert.equal(isNoop(DEFAULT_SETTINGS, { appearance: { theme: "light" } }), false);
  assert.equal(isNoop(DEFAULT_SETTINGS, { runs: { judge_models: ["opus", "sonnet"] } }), true);
  assert.equal(isNoop(DEFAULT_SETTINGS, { runs: { judge_models: ["opus"] } }), false);
  assert.equal(isNoop(DEFAULT_SETTINGS, { keybindings: [{ action: "palette.open", keys: "Ctrl+K" }] }), true);
  assert.equal(isNoop(DEFAULT_SETTINGS, { keybindings: [{ action: "palette.open", keys: "Ctrl+J" }] }), false);
  assert.equal(isNoop(DEFAULT_SETTINGS, { keybindings: [{ action: "nope.nope", keys: "" }] }), true);
});

test("leaves treats lists as one value", () => {
  assert.deepEqual(leaves({ a: { b: 1, c: [1, 2] }, d: "x" }).map((l) => l.path), ["a.b", "a.c", "d"]);
});

test("summarize says what changed in plain words", () => {
  assert.equal(summarize({ appearance: { reduce_motion: true } }), "Reduce motion turned on");
  assert.equal(summarize({ appearance: { theme: "light" } }), "Theme set to light");
  assert.equal(summarize({ appearance: { zoom: 1.25 } }), "Zoom set to 125%");
  assert.equal(summarize({ runs: { max_wall_minutes: 480 } }), "Longest job time set to 8 h");
  assert.equal(summarize({ providers: { fallback_model: "" } }), "Backup model set to none");
  assert.equal(summarize({ notifications: { webhook_url: "https://ntfy.sh/secret-topic" } }), "Phone ping (webhook) set to on", "an address that may hold a token is never shown in a toast");
  assert.equal(summarize({ notifications: { webhook_url: "" } }), "Phone ping (webhook) set to off");
  assert.equal(summarize({ runs: { allowed_commands: ["a"] } }), "Commands agents may run updated");
  assert.equal(summarize({ appearance: { theme: "light", density: "compact" } }), "2 settings changed");
  assert.equal(summarize({ keybindings: [{ action: "sidebar.toggle", keys: "Ctrl+Alt+J" }] }), "Show or hide the sidebar is now Ctrl+Alt+J");
  assert.equal(summarize({ keybindings: [{ action: "file.save", keys: "" }] }), "Shortcut removed from save the file");
});

test("formatting", () => {
  assert.equal(formatBytes(0), "0 B");
  assert.equal(formatBytes(1536), "1.5 KB");
  assert.equal(formatBytes(37.2 * 1024 * 1024), "37.2 MB");
  assert.equal(formatBytes(150 * 1024 * 1024), "150 MB");
  assert.equal(formatBytes(-1), "unknown");
  assert.equal(formatMinutes(45), "45 min");
  assert.equal(formatMinutes(90), "1 h 30 min");
  assert.equal(formatMinutes(480), "8 h");
  assert.equal(formatMinutes(10080), "7 days");
  assert.equal(formatMinutes(1500), "1 d 1 h");
  assert.equal(formatUptime(42), "42 s");
  assert.equal(formatUptime(5400), "1 h 30 min");
});

test("accent for a hue follows the token brass at the default", () => {
  assert.equal(accentFor(88, "dark").accent, "oklch(0.83 0.135 88)");
  assert.equal(accentFor(88, "light").accent, "oklch(0.51 0.11 75)");
  assert.equal(accentFor(360 + 10, "dark").accent, "oklch(0.83 0.135 10)");
});

test("validation explains itself", () => {
  assert.equal(validateHttpUrl("https://example.com/x"), null);
  assert.match(validateHttpUrl("ftp://example.com") ?? "", /http or https/);
  assert.match(validateHttpUrl("not a url") ?? "", /web address/);
  assert.match(validateHttpUrl("   ") ?? "", /Type a web address/);
  assert.equal(validateSearchUrl("https://duckduckgo.com/?q={query}"), null);
  assert.equal(validateSearchUrl("https://x.test/?q=%s"), null);
  assert.match(validateSearchUrl("https://duckduckgo.com/") ?? "", /\{query\}/);
  assert.match(validateSearchUrl("javascript:{query}") ?? "", /http or https/);
  assert.equal(validatePattern("cargo test*", ["a"]), null);
  assert.match(validatePattern("a", ["a"]) ?? "", /already/);
  assert.match(validatePattern("  ", []) ?? "", /Type a command/);
  assert.match(validatePattern("a\nb", []) ?? "", /single line/);
  assert.match(validatePattern("x".repeat(201), []) ?? "", /200/);
});

test("numbers typed by a person", () => {
  assert.equal(parseNumber("4,000,000"), 4_000_000);
  assert.equal(parseNumber(" 12 min"), 12);
  assert.equal(parseNumber("1.5"), 1.5);
  assert.equal(parseNumber("abc"), null);
  assert.equal(parseNumber(""), null);
  assert.equal(clampNumber(99, 1, 10), 10);
  assert.equal(clampNumber(-3, 0, 10), 0);
});

test("model choices keep an unknown current value", () => {
  assert.equal(modelChoices("sonnet").length, 4);
  const c = modelChoices("claude-opus-4-7");
  assert.equal(c[c.length - 1].value, "claude-opus-4-7");
  assert.equal(modelChoices("sonnet", true)[0].value, "");
});

test("provider status and fix hints", () => {
  const ok = { kind: "claude", path: "C:/x/claude.exe", version: "2.1.37", logged_in: true, detail: null };
  const login = { ...ok, logged_in: false };
  const gone = { kind: "claude", path: null, version: null, logged_in: null, detail: "Not found on PATH." };
  const codexGone = { kind: "codex", path: null, version: null, logged_in: null, detail: null };
  assert.equal(providerStatus(ok).ready, true);
  assert.equal(providerStatus(login).glyph, "needs_you");
  assert.equal(providerStatus(gone).glyph, "failed");
  assert.deepEqual([providerStatus(ok).words, providerStatus(login).words, providerStatus(gone).words, providerStatus(codexGone).words], ["Ready", "Not signed in", "Not installed", "Optional"]);
  assert.equal(providerStatus(codexGone).tone, "neutral");
  assert.equal(providerStatus(gone).tone, "bad");
  assert.equal(fixHint(ok), null);
  const lh = fixHint(login) ?? [];
  assert.ok(lh.some((p) => p.code && p.text === "claude login"));
  assert.match(lh.map((p) => p.text).join(""), /Claude Code/);
  assert.match((fixHint(gone) ?? []).map((p) => p.text).join(""), /Claude Code is not installed/);
  assert.match((fixHint(codexGone) ?? []).map((p) => p.text).join(""), /optional/);
  assert.equal(noneReady(null), false);
  assert.equal(noneReady([ok]), false);
  assert.equal(noneReady([login, gone]), true);
});

test("storage listing sums", () => {
  const top = [
    { name: "longhaul.db", is_dir: false, size: 1000 },
    { name: "longhaul.db-wal", is_dir: false, size: 200 },
    { name: "settings.json", is_dir: false, size: 3000 },
    { name: "blobs", is_dir: true, size: 0 },
  ];
  assert.deepEqual(ledgerFromListing(top), { ledgerBytes: 1200, hasBlobs: true });
  assert.deepEqual(sumBlobs([[{ name: "ab12", is_dir: false, size: 10 }, { name: ".ab.tmp", is_dir: false, size: 99 }], [{ name: "cd34", is_dir: false, size: 5 }]]), { bytes: 15, count: 2 });
});
