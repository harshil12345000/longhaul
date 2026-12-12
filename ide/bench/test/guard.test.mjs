import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { assertScratchRoot, inside, GuardError, ROOT_MARKER, THROWAWAY_MARKER } from "../lib/guard.mjs";
import { runBench } from "../lib/runner.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const tmp = (n) => fs.mkdtempSync(path.join(os.tmpdir(), `bench-guard-${n}-`));
const refuses = (fn, re) => assert.throws(fn, (e) => e instanceof GuardError && re.test(e.message));

test("a relative root is refused", () => refuses(() => assertScratchRoot("scratch"), /absolute/));
test("a drive root and the home folder are refused", () => {
  refuses(() => assertScratchRoot(path.parse(os.tmpdir()).root), /drive or filesystem root|git repository/);
  refuses(() => assertScratchRoot(os.homedir()), /home folder|git repository|not empty/);
});
test("a root inside a real git repository is refused (this product repo)", () => {
  refuses(() => assertScratchRoot(path.join(HERE, "..", "scratch-here")), /inside the git repository/);
  assert.equal(fs.existsSync(path.join(HERE, "..", "scratch-here")), false, "nothing was created");
});
test("a root inside a fresh repo without the throwaway marker is refused, with the marker it is allowed", () => {
  const repo = tmp("repo");
  spawnSync("git", ["init", "-q"], { cwd: repo });
  refuses(() => assertScratchRoot(path.join(repo, "root")), /not a throwaway/);
  fs.writeFileSync(path.join(repo, THROWAWAY_MARKER), "x");
  assert.equal(assertScratchRoot(path.join(repo, "root")), path.join(repo, "root"));
});
test("a non empty folder the bench did not make is refused; a bench root is reused", () => {
  const d = tmp("full");
  fs.writeFileSync(path.join(d, "precious.txt"), "keep me");
  refuses(() => assertScratchRoot(d), /not empty/);
  const ok = path.join(tmp("ok"), "root");
  assertScratchRoot(ok);
  assert.ok(fs.existsSync(path.join(ok, ROOT_MARKER)));
  fs.writeFileSync(path.join(ok, "x"), "1");
  assert.equal(assertScratchRoot(ok), ok);
});
test("inside() refuses paths outside the root", () => {
  const r = tmp("in");
  assert.equal(inside(r, path.join(r, "a", "b")), path.join(r, "a", "b"));
  refuses(() => inside(r, path.join(r, "..", "elsewhere")), /outside the scratch root/);
});
test("the runner refuses a bad root before doing anything", async () => {
  const bad = path.join(HERE, "..", "scratch-run");
  await assert.rejects(runBench({ root: bad, tasks: [], arms: ["A"], reps: 1, seed: 1, totalCapUsd: 1, cfg: {} }), GuardError);
  assert.equal(fs.existsSync(bad), false);
});
