import { test } from "node:test";
import assert from "node:assert/strict";
import { formatReset, pickSample, providerName } from "./quota.logic.ts";

const now = 1_800_000_000;

test("within the hour: minutes, next change at the next minute boundary", () => {
  const r = formatReset(now + 42 * 60 - 10, now);
  assert.equal(r.text, "resets in 42 min");
  assert.equal(r.nextChange, now + 42 * 60 - 10 - 41 * 60);
});

test("beyond the hour: a clock time that only changes when the hour window starts", () => {
  const at = now + 3 * 3600;
  const r = formatReset(at, now);
  const d = new Date(at * 1000);
  const hhmm = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  assert.equal(r.text, `resets at ${hhmm}`);
  assert.equal(r.nextChange, at - 3600);
});

test("beyond a day names the weekday", () => {
  const r = formatReset(now + 3 * 86400, now);
  assert.match(r.text, /^resets (Mon|Tue|Wed|Thu|Fri|Sat|Sun) \d\d:\d\d$/);
});

test("past or unknown", () => {
  assert.deepEqual(formatReset(now - 5, now), { text: "resetting now", nextChange: null });
  assert.deepEqual(formatReset(null, now), { text: "", nextChange: null });
});

test("pickSample takes the most used window", () => {
  const s = pickSample([
    { window: "seven_day", utilization: 0.4 },
    { window: "five_hour", utilization: 0.62 },
    { window: "other", utilization: null },
  ]);
  assert.equal(s?.window, "five_hour");
  assert.equal(pickSample([]), null);
  assert.equal(providerName("claude"), "Claude");
});

import { activeProvider, usageTooltip } from "./quota.logic.ts";

test("usage tooltip ends with Observed or Estimated", () => {
  const t = usageTooltip("claude", { window: "five_hour", utilization: 0.62, resets_at: now + 600, source: "observed" }, now);
  assert.equal(t, "Claude, 5 hour window: 38% left, resets in 10 min. Observed");
  const e = usageTooltip("codex", { window: "five_hour", utilization: null, resets_at: null, source: "estimated" }, now);
  assert.equal(e, "Codex, 5 hour window: usage unknown. Estimated");
});

test("active provider follows the default chat model, then readiness", () => {
  const list = [
    { provider: "claude", health: { type: "ready" } },
    { provider: "codex", health: { type: "ready" } },
  ];
  assert.equal(activeProvider(list, "sonnet")?.provider, "claude");
  assert.equal(activeProvider(list, "gpt-5-codex")?.provider, "codex");
  assert.equal(activeProvider([{ provider: "claude", health: { type: "missing" } }, list[1]], "sonnet")?.provider, "codex");
  assert.equal(activeProvider([], "sonnet"), null);
});
