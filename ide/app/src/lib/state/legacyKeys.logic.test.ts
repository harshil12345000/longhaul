import { test } from "node:test";
import assert from "node:assert/strict";
import { adoptLegacyKeys, type KeyStore } from "./legacyKeys.logic.ts";

function store(init: Record<string, string>): KeyStore & { data: Map<string, string> } {
  const data = new Map(Object.entries(init));
  return {
    data,
    get length() { return data.size; },
    key: (i) => [...data.keys()][i] ?? null,
    getItem: (k) => data.get(k) ?? null,
    setItem: (k, v) => { data.set(k, v); },
    removeItem: (k) => { data.delete(k); },
  };
}

test("old ratchet.* keys move to longhaul.* once", () => {
  const s = store({ "ratchet.app.projects": "[1]", "ratchet.chat.panel": "open", "other.key": "x" });
  assert.equal(adoptLegacyKeys(s), 2);
  assert.deepEqual(Object.fromEntries(s.data), { "longhaul.app.projects": "[1]", "longhaul.chat.panel": "open", "other.key": "x" });
  assert.equal(adoptLegacyKeys(s), 0, "a second start moves nothing");
});

test("a longhaul.* value that already exists wins and the old key is dropped", () => {
  const s = store({ "ratchet.prefs": "old", "longhaul.prefs": "new" });
  assert.equal(adoptLegacyKeys(s), 0);
  assert.deepEqual(Object.fromEntries(s.data), { "longhaul.prefs": "new" });
});

test("a storage that throws is left alone", () => {
  const broken: KeyStore = {
    get length(): number { throw new Error("denied"); },
    key: () => null, getItem: () => null, setItem: () => {}, removeItem: () => {},
  };
  assert.equal(adoptLegacyKeys(broken), 0);
});
