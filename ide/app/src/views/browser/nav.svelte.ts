// Shared browser state across panes and views:
// - requests to open a page (a localhost link in a terminal), per chat or for the full Browser page;
// - dev servers seen in terminal output, per chat, offered by PreviewPane as one click suggestions.
import { app } from "../../lib/state/app.svelte";

const PROJECT = "project";

class BrowserRequests {
  /** The last requested URL, its chat (undefined: the full page) and a counter so a repeat still navigates. */
  pending = $state.raw<{ url: string; chatId?: string; n: number } | null>(null);
  private n = 0;
  request(url: string, chatId?: string): void {
    this.pending = { url, chatId, n: ++this.n };
  }
}

export const browserRequests = new BrowserRequests();

/**
 * Loads `url` in the built-in browser. With a `chatId` the chat's Preview pane picks it up (the chat view
 * should open its right panel on the Preview tab when `browserRequests.pending.chatId` is its id); without
 * one the full Browser page opens.
 */
export function openInBrowser(url: string, chatId?: string): void {
  browserRequests.request(url, chatId);
  if (!chatId) app.open("browser");
}

export interface DevServer {
  url: string;
  at: number;
}

class DevServers {
  byScope = $state.raw<Record<string, DevServer[]>>({});
  /** Records a local server printed by a terminal of `chatId` (or of the project). */
  add(chatId: string | undefined, url: string): void {
    const key = chatId ?? PROJECT;
    const list = (this.byScope[key] ?? []).filter((s) => s.url !== url);
    this.byScope = { ...this.byScope, [key]: [{ url, at: Date.now() }, ...list].slice(0, 6) };
  }
  /** Servers for a chat, then the project's own (dock terminal), newest first. */
  for(chatId?: string): DevServer[] {
    const mine = chatId ? (this.byScope[chatId] ?? []) : [];
    const project = this.byScope[PROJECT] ?? [];
    return [...mine, ...project.filter((p) => !mine.some((m) => m.url === p.url))];
  }
}

export const devServers = new DevServers();
