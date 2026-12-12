#!/usr/bin/env node
// Print PASS or FAIL for each gate event of a run, read from its ledger.
//   node gate-job/check-gate.mjs --data-dir <dir> [--run <id>] [--min-minutes 20]
// Exit 0 when every event passes, 1 otherwise, 2 on bad arguments.
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "../lib/util.mjs";
import { readRecords, runIds } from "../lib/ledger.mjs";
import { judgeGate } from "./gate.mjs";

export async function checkGate({ dataDir, run, minMinutes = 20 }) {
  const id = run || (await runIds(dataDir)).pop();
  if (!id) throw new Error(`no run in ${dataDir}`);
  const recs = await readRecords(dataDir, id);
  return { run: id, ...judgeGate(recs, { minMinutes }) };
}

const isMain = process.argv[1] && path.resolve(process.argv[1]).toLowerCase() === fileURLToPath(import.meta.url).toLowerCase();
if (isMain) {
  const o = parseArgs(process.argv.slice(2));
  if (!o["data-dir"]) {
    console.error("usage: node gate-job/check-gate.mjs --data-dir <dir> [--run <id>] [--min-minutes 20]");
    process.exit(2);
  }
  checkGate({ dataDir: o["data-dir"], run: o.run, minMinutes: Number(o["min-minutes"] ?? 20) })
    .then((r) => {
      console.log(`run ${r.run}`);
      for (const x of r.results) console.log(`${x.pass ? "PASS" : "FAIL"} ${x.event}: ${x.detail}`);
      console.log(r.pass ? "GATE PASS" : "GATE FAIL");
      process.exitCode = r.pass ? 0 : 1;
    })
    .catch((e) => {
      console.error(`check-gate: ${e.message}`);
      process.exitCode = 2;
    });
}
