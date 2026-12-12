// Context windows the CLI reported, per model family, kept across chats and restarts so picking a model shows
// its real window before the next turn. Only numbers the CLI reported are stored.
import { modelFamily } from "./vitals.logic";

const KEY = "longhaul.chat.windows";

function read(): Record<string, number> {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

class Windows {
  learned = $state.raw<Record<string, number>>(read());
  learn(model: string, window: number): void {
    const fam = modelFamily(model);
    if (!fam || !(window > 0) || /\[1m\]/i.test(model) || this.learned[fam] === window) return;
    this.learned = { ...this.learned, [fam]: window };
    try {
      localStorage.setItem(KEY, JSON.stringify(this.learned));
    } catch {
      /* storage full or off: keep it for this run */
    }
  }
}

export const windows = new Windows();
