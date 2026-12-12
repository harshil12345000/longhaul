import { untrack } from "svelte";

// Counts open overlays (dialogs, menus, selects, the palette). The shell hides the native browser pane while
// any overlay is open, because a native child webview draws above the DOM. Components call `hold()` while open.

class OverlayState {
  count = $state(0);
  get open(): boolean {
    return this.count > 0;
  }
  /** Marks one overlay as open. Returns the release function. */
  hold(): () => void {
    // untrack: callers hold from inside an $effect, which must not depend on the count it changes.
    untrack(() => this.count++);
    let released = false;
    return () => {
      if (released) return;
      released = true;
      untrack(() => (this.count = Math.max(0, this.count - 1)));
    };
  }
}

export const overlay = new OverlayState();
