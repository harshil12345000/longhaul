// Every task fixture self checks: hidden suite red on base, green on the reference, deterministic, visible tests
// green on the reference, LF only, no network. The long job generators are checked on two seeds and must differ
// between seeds. Run by `node --test test/` (takes a minute or two).
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { loadTasks, selfcheck } from "../lib/tasks.mjs";

const tasks = await loadTasks();
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "bench-tasks-"));

test("there are 9 small and medium fixtures and 3 long job generators", () => {
  assert.deepEqual(tasks.map((t) => t.id), ["T1", "T2", "T3", "T4", "T5", "T6", "T7", "T8", "T9", "L1", "L2", "L3"]);
  assert.deepEqual(tasks.filter((t) => t.kind === "long").map((t) => t.id), ["L1", "L2", "L3"]);
});

for (const t of tasks) {
  const seeds = t.kind === "long" ? [1, 2] : [1];
  for (const seed of seeds)
    test(`${t.id} seed ${seed} self checks`, () => {
      const r = selfcheck(t, scratch, { seed });
      assert.deepEqual(r.problems, []);
    });
}

test("long job generators differ between seeds and are stable for one seed", () => {
  for (const t of tasks.filter((x) => x.kind === "long")) {
    assert.notDeepEqual(t.base(1), t.base(2), `${t.id} base`);
    assert.notDeepEqual(t.hidden(1), t.hidden(2), `${t.id} hidden`);
    assert.deepEqual(t.base(3), t.base(3), `${t.id} stable`);
  }
});

test("L2 is a realistically sized codebase (at least 40 files)", () => {
  const l2 = tasks.find((t) => t.id === "L2");
  assert.ok(Object.keys(l2.base(1)).length >= 40, String(Object.keys(l2.base(1)).length));
});
