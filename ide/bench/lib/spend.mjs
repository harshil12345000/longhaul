// The global spend guard. Every arm step appends what the CLI reported it cost to <root>/spend.jsonl. Before a run
// starts, the guard refuses when the summed spend plus the run's own cap would pass the global cap (so the cap is
// never crossed by more than one run's overshoot). A step whose cost was not reported is charged its full cap.
import path from "node:path";
import { appendJsonl, readJsonl } from "./util.mjs";

export class SpendGuard {
  constructor(root, capUsd) {
    this.file = path.join(root, "spend.jsonl");
    this.cap = Number(capUsd);
    if (!(this.cap >= 0)) throw new Error(`bad global cap: ${capUsd}`);
  }
  total() {
    return readJsonl(this.file).reduce((a, e) => a + (Number(e.charged) || 0), 0);
  }
  /** null when a run with this cap may start, else the reason it may not. */
  refusal(nextCapUsd) {
    const t = this.total();
    if (t >= this.cap) return `spend guard: spent $${t.toFixed(4)}, the global cap is $${this.cap.toFixed(2)}`;
    if (t + Number(nextCapUsd) > this.cap) return `spend guard: spent $${t.toFixed(4)}; a run capped at $${Number(nextCapUsd).toFixed(2)} could pass the global cap of $${this.cap.toFixed(2)}`;
    return null;
  }
  /** Record a step. `usd` null or undefined means "not reported": charged at `capUsd`. Returns the charge. */
  record({ cell, step, usd, capUsd }) {
    const reported = typeof usd === "number" && Number.isFinite(usd);
    const charged = reported ? usd : Number(capUsd) || 0;
    appendJsonl(this.file, { at: new Date().toISOString(), cell, step, usd: reported ? usd : null, charged, unreported: !reported });
    return charged;
  }
}
