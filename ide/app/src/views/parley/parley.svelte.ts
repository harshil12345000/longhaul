// Parley view state: the selected thread, what has been read, and the steering log filter.
import { SvelteMap } from "svelte/reactivity";

class ParleyStore {
  selected = $state<string | null>(null);
  /** The agent whose messages are shown, or null for everyone. */
  agent = $state<string | null>(null);
  /** Messages seen per thread, so new ones show an unread dot. */
  seen = new SvelteMap<string, number>();
  filter = $state("all");
  expanded = $state<number | null>(null);

  open(thread: string, count: number): void {
    this.selected = thread;
    this.seen.set(thread, count);
  }
  unread(thread: string, count: number): boolean {
    return (this.seen.get(thread) ?? 0) < count && this.selected !== thread;
  }
}

export const parley = new ParleyStore();
