// Per view sidebar slots. A view renders <SidebarSlot view="chat" title="Sessions">...</SidebarSlot> anywhere in
// its markup; the shell sidebar shows the slot of the active view, or the project overview when there is none.
import { untrack, type Snippet } from "svelte";

export interface SidebarContent {
  title: string;
  content: Snippet;
  /** Small buttons on the right of the sidebar header. */
  actions?: Snippet;
}

class SidebarSlots {
  slots = $state.raw<Record<string, SidebarContent>>({});

  // set and clear are called from inside $effects. They must READ the current slots untracked: reading and
  // writing the same state inside one effect re-runs it forever (effect_update_depth_exceeded), and with two
  // views swapping, the old view's teardown and the new view's setup fed each other.
  set(view: string, c: SidebarContent): void {
    const cur = untrack(() => this.slots);
    this.slots = { ...cur, [view]: c };
  }

  /** Removes the slot only if it is still the one this caller put there (a newer instance may have replaced it). */
  clear(view: string, c?: SidebarContent): void {
    const cur = untrack(() => this.slots);
    if (c && cur[view] !== c) return;
    const { [view]: _, ...rest } = cur;
    this.slots = rest;
  }
}

export const sidebar = new SidebarSlots();
