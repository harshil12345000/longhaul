// Tab state for one set of terminals (the Terminal view and the dock each own one).
import { cleanTitle, nextTitle } from "./terminal.logic";

export type TermStatus = "starting" | "running" | "exited" | "failed";

export interface TermTab {
  key: number;
  title: string;
  shell: string | null;
  status: TermStatus;
  code: number | null;
  error: string | null;
  pid: number | null;
  /** Bumped by restart so the pane remounts with a fresh process. */
  gen: number;
}

let keys = 0;

export class TermTabs {
  tabs = $state<TermTab[]>([]);
  active = $state(0);

  get current(): TermTab | undefined {
    return this.tabs.find((t) => t.key === this.active);
  }

  add(shell: string | null = null): TermTab {
    const t: TermTab = {
      key: ++keys, title: nextTitle(shell ?? "", this.tabs.map((x) => x.title)), shell, status: "starting",
      code: null, error: null, pid: null, gen: 0,
    };
    this.tabs.push(t);
    this.active = t.key;
    return t;
  }

  close(key: number): void {
    const i = this.tabs.findIndex((t) => t.key === key);
    if (i < 0) return;
    this.tabs.splice(i, 1);
    if (this.active === key) this.active = this.tabs[Math.min(i, this.tabs.length - 1)]?.key ?? 0;
  }

  select(key: number): void {
    if (this.tabs.some((t) => t.key === key)) this.active = key;
  }

  step(delta: number): void {
    const n = this.tabs.length;
    if (!n) return;
    const i = this.tabs.findIndex((t) => t.key === this.active);
    this.active = this.tabs[(i + delta + n) % n].key;
  }

  rename(key: number, input: string): void {
    const t = this.tabs.find((x) => x.key === key);
    if (t) t.title = cleanTitle(input, t.title);
  }

  restart(key: number): void {
    const t = this.tabs.find((x) => x.key === key);
    if (!t) return;
    t.status = "starting";
    t.code = null;
    t.error = null;
    t.pid = null;
    t.gen++;
  }
}
