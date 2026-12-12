// Search across past chats, shared by the command palette (Chats group) and the Chats sidebar search field.
// Each place owns one `ChatSearch`; typing calls `set`, which waits a moment, then asks the backend
// (`chat.search`, the transcripts of every Claude account). Older answers are dropped.

import { chat } from "../ipc/api";
import type { ChatHit } from "../ipc/gen";
import { app } from "../state/app.svelte";
import { viewById } from "./registry";
import { Latest, normalizeQuery, shouldSearch } from "./chatSearch.logic";

const WAIT_MS = 160;

export class ChatSearch {
  hits = $state.raw<ChatHit[]>([]);
  status = $state<"idle" | "searching" | "ready" | "error">("idle");
  error = $state<string | null>(null);
  /** The query the shown hits answer. */
  answered = $state("");
  private latest = new Latest();
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(private limit = 8) {}

  set(query: string): void {
    const q = normalizeQuery(query);
    if (this.timer) clearTimeout(this.timer);
    if (!shouldSearch(q)) {
      this.latest.next();
      this.hits = [];
      this.status = "idle";
      this.error = null;
      this.answered = "";
      return;
    }
    this.status = "searching";
    this.timer = setTimeout(() => void this.run(q), WAIT_MS);
  }

  private async run(q: string): Promise<void> {
    const ticket = this.latest.next();
    try {
      const hits = await chat.search(q, this.limit);
      if (!this.latest.isCurrent(ticket)) return;
      this.hits = hits;
      this.answered = q;
      this.status = "ready";
      this.error = null;
    } catch (e) {
      if (!this.latest.isCurrent(ticket)) return;
      this.hits = [];
      this.status = "error";
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  clear(): void {
    this.set("");
  }
}

/**
 * Opens a past chat from a search hit: shows Chats, then asks the chat view to open the session (the
 * `longhaul:open-chat` event the shell's notifications use). `project` and `account` ride along so the chat view
 * can find a chat of a project or account that is not in its list yet.
 */
export function openChatHit(hit: ChatHit): void {
  if (viewById("chat")) app.open("chat");
  const detail = { id: hit.session_id, project: hit.project_path, account: hit.account_id };
  // After the chat view has mounted (it may just have been opened).
  setTimeout(() => window.dispatchEvent(new CustomEvent("longhaul:open-chat", { detail })), 0);
}
