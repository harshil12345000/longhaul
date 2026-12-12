// Taste Lab state: knobs, the line search under way, and the copy picker. Pure rules live in taste.logic.ts.
import type { Knob } from "../../lib/ipc/gen";
import { toast } from "../../lib/ui";
import { tasteSource, type CopyState } from "./source";
import { cssVars, formatRange, gate, narrow, nextKnob, positions, settled, styleText, widen, widthShare } from "./taste.logic";

type Status = "loading" | "ready" | "error";

export interface Narrowed {
  knob: string;
  label: string;
  from: string;
  to: string;
  widened: boolean;
}

class TasteLab {
  status = $state<Status>("loading");
  error = $state("");
  knobs = $state.raw<Knob[]>([]);
  tab = $state<"knobs" | "copy">("knobs");
  /** The knob the line search is asking about. */
  focusId = $state<string | null>(null);
  /** Highlighted position (keys 1 to 7, click) and the hovered one; hover wins for the preview. */
  pick = $state<number | null>(null);
  hover = $state<number | null>(null);
  last = $state<Narrowed | null>(null);
  skipped = $state.raw<string[]>([]);
  rules = $state.raw<Record<string, "approved" | "dismissed">>({});
  questionNo = $state(1);

  copyStatus = $state<Status>("loading");
  copyError = $state("");
  copy = $state.raw<CopyState | null>(null);
  copyAt = $state(0);

  focus = $derived(this.knobs.find((k) => k.id === this.focusId) ?? null);
  line = $derived.by(() => {
    const k = this.focus;
    if (!k) return { pos: [] as number[], dropped: 0 };
    const g = gate(k, positions(k), this.knobs);
    return { pos: g.kept, dropped: g.dropped };
  });
  /** What the big preview shows: the hovered or highlighted position, else the current values. */
  previewIndex = $derived(this.hover ?? this.pick);
  previewVars = $derived.by(() => {
    const k = this.focus;
    const i = this.previewIndex;
    if (k && i !== null && this.line.pos[i] !== undefined) return cssVars(this.knobs, { id: k.id, value: this.line.pos[i] });
    return cssVars(this.knobs);
  });
  answers = $derived(this.knobs.reduce((n, k) => n + k.answers, 0));
  proposals = $derived(this.knobs.filter((k) => settled(k) && !this.rules[k.id]));

  private sendTimers = new Map<string, ReturnType<typeof setTimeout>>();

  async load(): Promise<void> {
    this.status = "loading";
    try {
      this.knobs = await tasteSource.knobs();
      this.status = "ready";
      if (!this.focusId || !this.focus) this.focusId = nextKnob(this.knobs)?.id ?? null;
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
      this.status = "error";
    }
  }

  async loadCopy(): Promise<void> {
    this.copyStatus = "loading";
    try {
      this.copy = await tasteSource.copy();
      const i = this.copy.questions.findIndex((q) => !q.picked);
      this.copyAt = i < 0 ? 0 : i;
      this.copyStatus = "ready";
    } catch (e) {
      this.copyError = e instanceof Error ? e.message : String(e);
      this.copyStatus = "error";
    }
  }

  private replace(k: Knob): void {
    this.knobs = this.knobs.map((x) => (x.id === k.id ? k : x));
    tasteSource.inject(styleText(cssVars(this.knobs)));
  }

  /** Sends a knob change, coalescing slider drags to one command per knob after the hand rests. */
  private send(k: Knob, delay = 0): void {
    clearTimeout(this.sendTimers.get(k.id));
    const go = () => {
      this.sendTimers.delete(k.id);
      tasteSource.setKnob(k).catch(() => toast({ kind: "danger", title: `Could not save ${k.label.toLowerCase()}`, description: "The change shows here but was not stored. Try again." }));
    };
    if (delay) this.sendTimers.set(k.id, setTimeout(go, delay));
    else go();
  }

  setValue(id: string, value: number): void {
    const k = this.knobs.find((x) => x.id === id);
    if (!k || k.value === value) return;
    const n = { ...k, value };
    this.replace(n);
    this.send(n, 350);
  }

  setImportance(id: string, importance: number): void {
    const k = this.knobs.find((x) => x.id === id);
    if (!k) return;
    const n = { ...k, importance };
    this.replace(n);
    this.send(n);
  }

  ask(id: string): void {
    if (this.focusId === id) return;
    this.focusId = id;
    this.pick = null;
    this.hover = null;
  }

  choose(i: number): void {
    if (i >= 0 && i < this.line.pos.length) this.pick = i;
  }

  step(by: 1 | -1): void {
    const n = this.line.pos.length;
    if (!n) return;
    this.pick = this.pick === null ? (by > 0 ? 0 : n - 1) : Math.max(0, Math.min(n - 1, this.pick + by));
  }

  private advance(): void {
    this.pick = null;
    this.hover = null;
    this.questionNo++;
    this.focusId = nextKnob(this.knobs, [...this.skipped, this.focusId ?? ""])?.id ?? nextKnob(this.knobs)?.id ?? null;
  }

  confirm(): void {
    const k = this.focus;
    if (!k || this.pick === null) return;
    const n = narrow(k, this.line.pos, this.pick);
    this.last = { knob: k.id, label: k.label, from: formatRange(k, k.range_lo, k.range_hi), to: formatRange(n, n.range_lo, n.range_hi), widened: false };
    this.replace(n);
    this.send(n);
    this.advance();
  }

  none(): void {
    const k = this.focus;
    if (!k) return;
    const n = widen(k);
    this.last = { knob: k.id, label: k.label, from: formatRange(k, k.range_lo, k.range_hi), to: formatRange(n, n.range_lo, n.range_hi), widened: true };
    this.replace(n);
    this.send(n);
    this.pick = null;
    this.hover = null;
    this.questionNo++;
    if (widthShare(n) === widthShare(k)) this.advance();
  }

  skip(): void {
    if (this.focusId) this.skipped = [...this.skipped, this.focusId];
    this.advance();
  }

  approveRule(k: Knob): void {
    this.rules = { ...this.rules, [k.id]: "approved" };
    toast({ kind: "success", title: "Rule added", description: `${k.label} stays between ${formatRange(k, k.range_lo, k.range_hi)}. A check now flags anything outside.` });
  }

  dismissRule(k: Knob): void {
    this.rules = { ...this.rules, [k.id]: "dismissed" };
  }

  async pickCopy(variant: string): Promise<void> {
    const c = this.copy;
    if (!c) return;
    const q = c.questions[this.copyAt];
    if (!q) return;
    const prev = q.picked;
    this.copy = { ...c, questions: c.questions.map((x, i) => (i === this.copyAt ? { ...x, picked: variant } : x)) };
    try {
      await tasteSource.pickCopy(q.key, variant);
    } catch {
      const cur = this.copy;
      if (cur) this.copy = { ...cur, questions: cur.questions.map((x) => (x.key === q.key ? { ...x, picked: prev } : x)) };
      toast({ kind: "danger", title: "Could not save that pick", description: "Nothing changed. Try again." });
    }
  }
}

export const lab = new TasteLab();
