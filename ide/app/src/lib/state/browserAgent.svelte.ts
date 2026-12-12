// Which chats let Claude use their browser pane, the "Claude wants to open <site>" questions
// waiting for the person, and when Claude last used the pane in each chat. Off for every chat when the app
// starts: the backend's tokens live for one app run only. ChatTab reads `isOn(key)` so a change restarts
// the chat's Claude Code before its next message (the switch "takes effect for the next turn").
import { browser, type AgentActivity, type AgentAnswer, type AgentAsk } from "../ipc/api";

class BrowserAgent {
  /** chat key -> the pane label Claude drives. */
  panes = $state<Record<string, string>>({});
  asks = $state<AgentAsk[]>([]);
  /** chat key -> the last tool Claude used and when. */
  last = $state<Record<string, { tool: string; at: number }>>({});
  private listening = false;

  isOn(chatKey: string | null | undefined): boolean {
    return !!chatKey && !!this.panes[chatKey];
  }

  asksFor(chatKey: string | null | undefined): AgentAsk[] {
    return chatKey ? this.asks.filter((a) => a.chat_key === chatKey) : [];
  }

  /** Start hearing questions and activity (once per app). */
  listen(): void {
    if (this.listening) return;
    this.listening = true;
    browser.onAgentAsk((a: AgentAsk) => {
      if (!this.asks.some((x) => x.id === a.id)) this.asks = [...this.asks, a];
    }).catch(() => (this.listening = false));
    browser.onAgentActivity((a: AgentActivity) => {
      this.last = { ...this.last, [a.chat_key]: { tool: a.tool, at: Date.now() } };
    }).catch(() => {});
  }

  /** The switch. Off (or Stop) revokes the chat's access at once and refuses any open question. */
  async set(chatKey: string, label: string, on: boolean): Promise<boolean> {
    const ok = await browser.agentSet(chatKey, label, on);
    const next = { ...this.panes };
    if (ok) next[chatKey] = label;
    else delete next[chatKey];
    this.panes = next;
    if (!ok) {
      for (const a of this.asksFor(chatKey)) void this.answer(a.id, "deny");
      const { [chatKey]: _gone, ...rest } = this.last;
      this.last = rest;
    }
    return ok;
  }

  async answer(id: string, answer: AgentAnswer): Promise<void> {
    this.asks = this.asks.filter((a) => a.id !== id);
    await browser.agentAnswer(id, answer).catch(() => false);
  }
}

export const browserAgent = new BrowserAgent();

/** How Claude's last tool reads in the banner: `browser_snapshot` -> "reading the page". */
export function toolWords(tool: string): string {
  const map: Record<string, string> = {
    browser_navigate: "opening a page", browser_back: "going back", browser_reload: "reloading", browser_snapshot: "reading the page",
    browser_read_text: "reading the page", browser_click: "clicking", browser_type: "typing", browser_press_key: "pressing a key",
    browser_scroll: "scrolling", browser_screenshot: "taking a screenshot", browser_console: "reading the console", browser_wait_for: "waiting for the page",
  };
  return map[tool] ?? "working";
}
