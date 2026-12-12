// Review queue state. Verdicts are staged locally (one key each), then sent as a batch with Ctrl+Enter; a sent
// card shows as pending until the kernel acknowledges it, then leaves the queue. Rules live in review.logic.ts.
// The rail badge is the jobs store's Needs you count (one count per fact), not written here.
import type { CardVerdict, Knob } from "../../lib/ipc/gen";
import { toast } from "../../lib/ui";
import { reviewSource, styleSource, tasteSource, type JudgeNote } from "../taste/source";
import type { Question } from "../taste/style.logic";
import { batch, entries, grouped, groupOf, markSending, merge, move, nextOpen, plural, settle, stage, type Digest, type Entry, type Since } from "./review.logic";

const SEEN_KEY = "longhaul.review.lastSeen";

class ReviewQueueState {
  status = $state<"loading" | "ready" | "error">("loading");
  error = $state("");
  list = $state.raw<Entry[]>([]);
  at = $state(0);
  since = $state.raw<Since | null>(null);
  sinceOpen = $state(true);
  notes = $state.raw<Record<string, JudgeNote>>({});
  knobs = $state.raw<Knob[]>([]);
  /** Style questions, so "Pick a style" cards can render their directions on the real screen. */
  directions = $state.raw<Question[]>([]);
  /** Open reason box: which verdict it is for. */
  reason = $state<"reject" | "neither" | null>(null);
  reasonText = $state("");
  /** The key that just fired, so its hint flashes. */
  flash = $state<string | null>(null);
  /** Direction of the last move, for the card slide. */
  dir = $state<1 | -1>(1);
  sending = $state(false);
  digest = $state.raw<Digest | null>(null);
  /** Decisions delivered in this session. */
  done = $state(0);

  current = $derived(this.list[this.at] ?? null);
  staged = $derived(this.list.filter((e) => e.phase === "staged").length);
  open = $derived(this.list.filter((e) => e.phase === "open").length);
  allDecided = $derived(this.list.length > 0 && this.open === 0);

  private flashTimer: ReturnType<typeof setTimeout> | undefined;

  async load(): Promise<void> {
    this.status = "loading";
    let lastSeen = 0;
    try { lastSeen = Number(localStorage.getItem(SEEN_KEY) ?? 0); } catch { /* storage blocked */ }
    try {
      const [q, knobs, style] = await Promise.all([
        reviewSource.queue(lastSeen),
        tasteSource.knobs().catch(() => [] as Knob[]),
        styleSource.get().catch(() => null),
      ]);
      this.directions = style?.questions ?? [];
      this.list = grouped(this.list.length ? merge(this.list, q.cards) : entries(q.cards));
      this.digest = q.digest ?? null;
      this.since = q.since;
      this.notes = q.notes;
      this.knobs = knobs;
      this.at = Math.min(this.at, Math.max(0, this.list.length - 1));
      this.status = "ready";
      try { localStorage.setItem(SEEN_KEY, String(Date.now())); } catch { /* storage blocked */ }
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
      this.status = "error";
    }
  }

  pulse(key: string): void {
    this.flash = key;
    clearTimeout(this.flashTimer);
    this.flashTimer = setTimeout(() => (this.flash = null), 160);
  }

  go(i: number): void {
    if (i < 0 || i >= this.list.length || i === this.at) return;
    this.dir = i > this.at ? 1 : -1;
    this.at = i;
    this.reason = null;
    this.reasonText = "";
  }

  moveBy(by: 1 | -1): void {
    this.go(move(this.list, this.at, by));
  }

  /** A decision goes to the agents at once. The card shows as sending until they acknowledge it, then leaves. */
  decide(verdict: CardVerdict): void {
    const e = this.current;
    if (!e || e.phase === "sending") return;
    this.list = stage(this.list, e.card.id, verdict);
    this.reason = null;
    this.reasonText = "";
    this.deliver([e.card.id]);
    const n = nextOpen(this.list, this.at);
    if (n >= 0) this.go(n);
  }

  /** Keeps the card you are looking at in view while others leave the list. */
  private keep(fn: () => Entry[]): void {
    const curId = this.current?.card.id;
    this.list = fn();
    const i = curId ? this.list.findIndex((x) => x.card.id === curId) : -1;
    if (i >= 0) this.at = i;
    else {
      this.at = Math.min(this.at, Math.max(0, this.list.length - 1));
      const n = this.list.length ? nextOpen(this.list, this.at - 1 < 0 ? this.list.length - 1 : this.at - 1) : -1;
      if (n >= 0) this.at = n;
    }
  }

  private async deliver(ids: string[]): Promise<void> {
    const items = batch(this.list).filter((b) => ids.includes(b.id));
    if (!items.length) return;
    this.list = markSending(this.list, items.map((x) => x.id));
    const results = await Promise.all(items.map(async ({ id, verdict }) => {
      try {
        await reviewSource.resolve(id, verdict);
        this.keep(() => settle(this.list, id, true));
        this.done++;
        return true;
      } catch {
        this.keep(() => settle(this.list, id, false));
        return false;
      }
    }));
    const bad = results.filter((x) => !x).length;
    if (bad) toast({ kind: "danger", title: `${plural(bad, "decision")} did not reach the agents`, description: "Nothing was lost. Press Ctrl+Enter or Retry to send again." });
  }

  askReason(v: "reject" | "neither"): void {
    if (!this.current || this.current.phase === "sending") return;
    this.reason = v;
    this.reasonText = "";
  }

  submitReason(): void {
    if (!this.reason) return;
    this.decide({ type: this.reason, reason: this.reasonText.trim() });
  }

  undo(): void {
    const e = this.current;
    if (!e || e.phase !== "staged") return;
    this.list = stage(this.list, e.card.id, null);
  }

  /** Says "Looks good" to every change that landed with its checks passed and is waiting for your OK. */
  approveAll(): void {
    const ids = this.list.filter((e) => e.phase === "open" && groupOf(e.card) === "ok").map((e) => e.card.id);
    if (!ids.length) return;
    for (const id of ids) this.list = stage(this.list, id, { type: "accept" });
    this.deliver(ids);
    const n = nextOpen(this.list, this.at);
    if (n >= 0) this.go(n);
    toast({ kind: "success", title: `Approved ${plural(ids.length, "checked change")}`, description: "They stay in the project. Questions and style picks still need you." });
  }

  /** Sends again any decision that did not go through. */
  async send(): Promise<void> {
    if (this.sending) return;
    this.sending = true;
    await this.deliver(batch(this.list).map((b) => b.id));
    this.sending = false;
  }
}

export const queue = new ReviewQueueState();
