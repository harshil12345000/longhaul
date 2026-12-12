// Read a Longhaul ledger (data folder with longhaul.db, table `records(run, seq, ts, prev, kind, event, hash)`,
// `kind` is the event's snake_case type, `event` the JSON). Read only. node:sqlite is experimental in Node 22:
// the warning is silenced here.
import fs from "node:fs";
import path from "node:path";

let Db = null;
async function sqlite() {
  if (Db) return Db;
  const emit = process.emitWarning;
  process.emitWarning = (w, ...a) => (String(w).includes("SQLite") ? undefined : emit.call(process, w, ...a));
  Db = (await import("node:sqlite")).DatabaseSync;
  return Db;
}

export async function readRecords(dataDir, run) {
  const file = path.join(dataDir, "longhaul.db");
  if (!fs.existsSync(file)) return [];
  const D = await sqlite();
  const db = new D(file, { readOnly: true });
  db.exec("PRAGMA busy_timeout = 5000");
  try {
    const rows = run
      ? db.prepare("SELECT run, seq, ts, kind, event FROM records WHERE run = ? ORDER BY seq").all(run)
      : db.prepare("SELECT run, seq, ts, kind, event FROM records ORDER BY run, seq").all();
    return rows.map((r) => ({ run: r.run, seq: Number(r.seq), ts: Number(r.ts), kind: r.kind, event: JSON.parse(r.event) }));
  } finally {
    db.close();
  }
}

export async function runIds(dataDir) {
  const recs = await readRecords(dataDir);
  return [...new Set(recs.map((r) => r.run))];
}

/** Reported cost and episode count of a run (or of every run in the folder). */
export function costOf(records) {
  let usd = 0;
  let reported = false;
  let episodes = 0;
  for (const r of records) {
    if (r.kind !== "episode_ended") continue;
    episodes++;
    const c = r.event?.usage?.cost_usd;
    if (typeof c === "number") {
      usd += c;
      reported = true;
    }
  }
  return { usd: reported ? usd : null, episodes };
}

/** The planner's drafts: the last `kernel.drafts` Ext record, else the last planner episode's result.plan. */
export function draftsOf(records) {
  for (let i = records.length - 1; i >= 0; i--) {
    const e = records[i].event;
    if (records[i].kind === "ext" && e.kind === "kernel.drafts" && Array.isArray(e.data?.drafts)) return e.data.drafts;
  }
  for (let i = records.length - 1; i >= 0; i--) {
    const e = records[i].event;
    if (records[i].kind === "episode_ended" && Array.isArray(e.result?.plan)) return e.result.plan;
  }
  return null;
}

export function planErrorOf(records) {
  for (let i = records.length - 1; i >= 0; i--) {
    const e = records[i].event;
    if (records[i].kind === "episode_ended" && e.result?.plan_error) return e.result.plan_error;
  }
  return null;
}
