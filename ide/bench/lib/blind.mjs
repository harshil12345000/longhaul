// Blinding. For every result: a random id, a folder <root>/blind/<id>/ with the final tree (no .git), the diff
// against a fresh base and the report with arm revealing words redacted. Numbers a grader script needs (cost, wall
// time, episodes, claimed done) go to <root>/blind-metrics/<id>.json, NOT into the folder a person or model judges.
// The key (id -> cell, arm) is written only to <root>/key/blind-key.json.
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { assertScratchRoot } from "./guard.mjs";
import { materialize } from "./tasks.mjs";
import { copyTree, readJsonl, writeJson } from "./util.mjs";
import { diffDirs } from "./git.mjs";

// Words that give the arm away. Order matters: longer phrases first.
const REDACT = [
  /longhaul[-_/]?[a-z0-9]*/gi,
  /ide/gi,
  /\bkernel\b/gi,
  /\bobligations?\b/gi,
  /\bepisodes?\b/gi,
  /\b(retired?|retires|restored?|restores|parked|relay(ed)?)\b/gi,
  /\b(planner|builder|reviewer|navigator|critic)\b/gi,
  /\bclaude(\s*-p|\s+code)?\b/gi,
  /\b(haiku|sonnet|opus|fable)\b/gi,
  /\b[Rr][0-9a-f]{6,}\b/g,
  /\b[A-Z]\d{1,3}-[0-9a-f]{4,}\b/g,
  /\barm\s+[ABC]\b/gi,
  /worst case:[^\n]*/gi,
  /\bcost (\$[0-9.]+|not reported)/gi,
  /[A-Za-z]:\\[^\s"']+/g,
];

export function redact(text) {
  let t = String(text || "");
  for (const re of REDACT) t = t.replace(re, "[x]");
  return t;
}

export async function blind({ root, tasks }) {
  root = assertScratchRoot(root, { create: false });
  const results = readJsonl(path.join(root, "private", "results.jsonl"));
  const byId = new Map(tasks.map((t) => [t.id, t]));
  const keyFile = path.join(root, "key", "blind-key.json");
  const key = fs.existsSync(keyFile) ? JSON.parse(fs.readFileSync(keyFile, "utf8")) : {};
  const known = new Set(Object.values(key).map((k) => k.cell));
  const scratch = path.join(root, "tmp-blind");
  let made = 0;
  for (const r of results) {
    if (known.has(r.cell)) continue;
    const task = byId.get(r.task);
    let id;
    do id = "s" + crypto.randomBytes(4).toString("hex");
    while (key[id]);
    const dir = path.join(root, "blind", id);
    fs.mkdirSync(dir, { recursive: true });
    if (fs.existsSync(r.repo)) copyTree(r.repo, path.join(dir, "tree"));
    else fs.mkdirSync(path.join(dir, "tree"));
    fs.rmSync(path.join(dir, "tree", ".bench-throwaway"), { force: true });
    // diff against a fresh base made from the task generator
    fs.rmSync(scratch, { recursive: true, force: true });
    fs.mkdirSync(scratch, { recursive: true });
    materialize(task, path.join(scratch, "base"), { seed: r.seed });
    copyTree(path.join(dir, "tree"), path.join(scratch, "final"));
    fs.writeFileSync(path.join(dir, "diff.patch"), redact(diffDirs(scratch, "base", "final")));
    const report = fs.existsSync(r.report_file || "") ? fs.readFileSync(r.report_file, "utf8") : "";
    fs.writeFileSync(path.join(dir, "report.txt"), redact(report));
    writeJson(path.join(dir, "task.json"), { id, task: r.task, seed: r.seed });
    writeJson(path.join(root, "blind-metrics", `${id}.json`), {
      id,
      task: r.task,
      kind: r.kind,
      seed: r.seed,
      cost_usd: r.cost_usd,
      wall_s: r.wall_s,
      episodes: r.episodes,
      claimed_done: r.claimed_done,
      capped: r.capped,
      timed_out: r.timed_out,
      finished_unattended: r.finished_unattended,
      error: r.error || null,
    });
    key[id] = { cell: r.cell, arm: r.arm };
    made++;
  }
  fs.rmSync(scratch, { recursive: true, force: true });
  writeJson(keyFile, key);
  return { made, total: Object.keys(key).length, keyFile };
}
