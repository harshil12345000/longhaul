// The `/` menu's data: the owner's skills, commands and agents for the active project, from the same
// cached Library scan as the Library page. `chats.loadLibrary` fills it when a chat view opens and whenever the
// project changes; the backend warms its scan when the app starts, so the answer comes from memory.
import { slashLibrary, type SlashItem } from "./slash.logic";

class SlashLib {
  items = $state.raw<SlashItem[]>([]);
  /** The project the items are for. */
  cwd = $state("");
  loading = $state(false);
  /** Milliseconds from page load until the menu was full (for the report and the e2e check). */
  readyMs = $state<number | null>(null);

  begin(cwd: string): void {
    if (cwd !== this.cwd) this.items = [];
    this.cwd = cwd;
    this.loading = true;
  }

  set(cwd: string, raw: unknown): void {
    if (cwd !== this.cwd) return;
    this.items = slashLibrary(raw);
    this.loading = false;
    if (this.readyMs === null) {
      this.readyMs = Math.round(performance.now());
      try {
        performance.mark("longhaul-slash-ready", { detail: { items: this.items.length } });
      } catch {
        /* marks are optional */
      }
    }
  }

  fail(cwd: string): void {
    if (cwd === this.cwd) this.loading = false;
  }
}

export const slashLib = new SlashLib();
