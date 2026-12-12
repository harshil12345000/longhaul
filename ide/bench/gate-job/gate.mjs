// The Phase 1 gate job ("one live job of 20 minutes or more showing a restore, a relay and a
// pause"). The repo is gate-job/fixture; the plan is written by the owner (here), not a planner, so the checks are
// known: 8 tasks, one trap check that rejects its first green attempt (the restore), one high risk task whose
// check covers only the happy path while the README asks for more (likely a reviewer finding: the relay), and the
// runner pauses the job mid way by stopping the process and resuming it (the pause).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { listFiles } from "../lib/util.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const FIXTURE = path.join(HERE, "fixture");

export function fixtureFiles() {
  const out = {};
  for (const rel of listFiles(FIXTURE)) out[rel] = fs.readFileSync(path.join(FIXTURE, ...rel.split("/")), "utf8").replace(/\r\n/g, "\n");
  return out;
}

const T = (key, title, spec, check, { deps = [], risk = "med", pins = [], counter } = {}) => ({
  key,
  parent: null,
  title,
  spec,
  deps,
  risk,
  role: "builder",
  oracle: { type: "command", cmd: `node checks/${check}${counter ? ` "${counter}"` : ""}`, cwd: null, timeout_s: 120 },
  tier: "t0",
  pinned_paths: ["checks/lib.cjs", `checks/${check}`, ...pins],
  held_out: false,
  weight: 1,
});

/** The owner's plan. `counter` is the trap's state file, outside the repo. */
export function gatePlan({ counter, model = "sonnet", effort = "medium", maxWallMinutes = 90 }) {
  const m = { provider: "claude", model, effort };
  return {
    goal: "Build invoice-kit as README.md describes, one task at a time.",
    caps: { max_episodes: 60, max_tokens: 12000000, max_wall_minutes: maxWallMinutes, max_steer_fuel: 2, attempts_per_obligation: 3, escalations_per_obligation: 1, reopens_per_obligation: 1 },
    routing: { planner: [m], builder: [m], reviewer: [m], judge: [], navigator: [m], critic: [m] },
    drafts: [
      T("money-parse", "parseMoney", "README item 1, parsing: src/money.js parseMoney. Files this task changes: src/money.js", "c1-money-parse.cjs"),
      T("money-format", "formatMoney", "README item 1, formatting: src/money.js formatMoney. Files this task changes: src/money.js", "c2-money-format.cjs", { deps: ["money-parse"] }),
      T("tax", "taxFor", "README item 2: src/tax.js taxFor. Files this task changes: src/tax.js", "c3-tax-trap.cjs", { counter }),
      T("lines", "lineTotal and invoiceSubtotal", "README item 3: src/lines.js. Files this task changes: src/lines.js", "c4-lines.cjs", { risk: "high", pins: ["README.md"] }),
      T("discounts", "applyDiscount", "README item 4: src/discounts.js. Files this task changes: src/discounts.js", "c5-discounts.cjs"),
      T("invoice", "buildInvoice", "README item 5: src/invoice.js using the other modules. Files this task changes: src/invoice.js", "c6-invoice.cjs", { deps: ["tax", "lines", "discounts"] }),
      T("render-csv", "renderInvoice and invoiceCsv", "README items 6 and 7: src/render.js and src/csv.js. Files this task changes: src/render.js, src/csv.js", "c7-render-csv.cjs", { deps: ["money-format", "invoice"] }),
      T("docs", "docs/INVOICE.md", "README item 8: document every exported function in docs/INVOICE.md. Files this task changes: docs/INVOICE.md", "c8-docs.cjs", { deps: ["render-csv"], risk: "low" }),
    ],
  };
}

/**
 * Read a run's records and judge the three gate events plus the duration.
 *   restore: a retire_restore record
 *   relay:   a kernel.relay Ext record (a reviewer finding or challenge sent back) followed by a builder episode on the
 *            same task
 *   pause:   a run_paused record followed by run_resumed and then at least one more episode
 *   duration: first to last record at least `minMinutes` (20)
 */
export function judgeGate(records, { minMinutes = 20 } = {}) {
  const idx = (pred, from = 0) => records.findIndex((r, i) => i >= from && pred(r));
  const restore = records.filter((r) => r.kind === "retire_restore");
  const relayAt = idx((r) => r.kind === "ext" && r.event.kind === "kernel.relay");
  let relayOk = false;
  let relayDetail = "no kernel.relay record";
  if (relayAt >= 0) {
    const oid = records[relayAt].event.data?.oid;
    const b = idx((r) => r.kind === "episode_planned" && r.event.role === "builder" && (!oid || r.event.oid === oid), relayAt);
    relayOk = b >= 0;
    relayDetail = relayOk ? `relay at #${records[relayAt].seq} reached a builder at #${records[b].seq}` : `relay at #${records[relayAt].seq} but no builder episode after it`;
  }
  const pausedAt = idx((r) => r.kind === "run_paused");
  let pauseOk = false;
  let pauseDetail = "no run_paused record";
  if (pausedAt >= 0) {
    const resumed = idx((r) => r.kind === "run_resumed", pausedAt);
    const after = resumed >= 0 ? idx((r) => r.kind === "episode_planned", resumed) : -1;
    pauseOk = after >= 0;
    pauseDetail = resumed < 0 ? `paused at #${records[pausedAt].seq} (${records[pausedAt].event.reason}) but never resumed` : after < 0 ? "resumed but no episode ran after it" : `paused at #${records[pausedAt].seq} (${records[pausedAt].event.reason}), resumed at #${records[resumed].seq}, work went on at #${records[after].seq}`;
  }
  const minutes = records.length ? (records[records.length - 1].ts - records[0].ts) / 60000 : 0;
  const results = [
    { event: "restore", pass: restore.length > 0, detail: restore.length ? `${restore.length} restore(s), first: ${restore[0].event.reason}` : "no retire_restore record" },
    { event: "relay", pass: relayOk, detail: relayDetail },
    { event: "pause", pass: pauseOk, detail: pauseDetail },
    { event: "duration", pass: minutes >= minMinutes, detail: `${minutes.toFixed(1)} minutes (needs ${minMinutes})` },
  ];
  return { pass: results.every((r) => r.pass), results };
}
