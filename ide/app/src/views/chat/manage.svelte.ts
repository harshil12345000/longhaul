// Chat management state for the sidebar: marks (custom title, pin, archive) and Recently deleted.
// Pure rules live in manage.logic.ts. Claude's own transcript is never edited; delete moves it to Longhaul's trash.

import { chatManage, system } from "../../lib/ipc/api";
import { app } from "../../lib/state/app.svelte";
import { isUnread, unreadCount } from "../../lib/state/layout.logic";
import type { ChatMark, SessionInfo, TrashedChat } from "../../lib/ipc/gen";
import { accounts } from "../../lib/state/accounts.svelte";
import { projects, type Project } from "../../lib/state/projects.svelte";
import { toast } from "../../lib/ui";
import { chats, plain, type ChatTab } from "./chat.svelte";
import { forkable } from "./fork.logic";
import { UNDO_MS, blockReason, cleanTitle, liveTrash, markMap, titleOf } from "./manage.logic";

/** One chat row in the sidebar: an open chat, a past session, or both. */
export interface ChatRef {
  sessionId: string | null;
  title: string;
  cwd: string;
  tab: ChatTab | null;
}

export function refOfTab(t: ChatTab): ChatRef {
  return { sessionId: t.sessionId, title: t.title, cwd: t.cwd, tab: t };
}
export function refOfSession(p: Project, s: SessionInfo): ChatRef {
  return { sessionId: s.session_id, title: s.title, cwd: p.path, tab: chats.tabs.find((t) => t.sessionId === s.session_id) ?? null };
}

class ManageStore {
  marks = $state.raw<Record<string, ChatMark>>({});
  trash = $state.raw<TrashedChat[]>([]);
  /** Session ids in the trash: hidden from every list at once. */
  trashed = $derived(new Set(this.trash.map((t) => t.session_id)));
  error = $state<string | null>(null);
  showArchived = $state(false);
  /** The session being renamed inline in the sidebar. */
  renaming = $state<string | null>(null);
  private loaded = false;

  async load(force = false): Promise<void> {
    if (this.loaded && !force) return;
    this.loaded = true;
    try {
      await chatManage.purgeOld().catch(() => 0);
      const [m, t] = await Promise.all([chatManage.marks(), chatManage.trash()]);
      this.marks = markMap(m);
      this.trash = t;
      this.error = null;
    } catch (e) {
      this.error = plain(e, "Could not read your chat list settings.");
    }
  }

  title(sessionId: string | null, fallback: string): string {
    return titleOf(sessionId, fallback, this.marks);
  }
  pinned(sessionId: string | null): boolean {
    return !!sessionId && !!this.marks[sessionId]?.pinned;
  }
  live(now: number): TrashedChat[] {
    return liveTrash(this.trash, now);
  }

  private put(m: ChatMark): void {
    const next = { ...this.marks };
    if (!m.title && !m.pinned && !m.archived && !m.unread) delete next[m.session_id];
    else next[m.session_id] = m;
    this.marks = next;
  }

  // ---------------------------------------------------------------- read and unread
  /** A chat shows the unread dot: a turn ended while another chat showed, or the owner marked it unread. */
  unread(c: ChatRef): boolean {
    return isUnread(c.sessionId, !!c.tab?.unread, this.marks);
  }
  private saving = new Set<string>();
  async setUnread(c: ChatRef, on: boolean, quiet = false): Promise<void> {
    if (c.tab) c.tab.unread = on;
    if (!c.sessionId) return;
    if (!!this.marks[c.sessionId]?.unread === on) return;
    const sid = c.sessionId;
    this.saving.add(sid);
    try {
      this.put(await chatManage.setUnread(sid, on));
    } catch (e) {
      if (!quiet) toast({ kind: "danger", title: on ? "Could not mark the chat unread" : "Could not mark the chat read", description: plain(e, "Nothing was changed.") });
    } finally {
      this.saving.delete(sid);
    }
  }
  /** "Mark all as read" for a project: open chats lose their flag, saved ones are cleared in one write. */
  async readAll(p: Project): Promise<number> {
    let n = 0;
    for (const t of chats.tabsOf(p)) if (t.unread) { t.unread = false; if (!t.sessionId) n++; }
    const ids = [...new Set([...chats.sessionsOf(p).list.map((s) => s.session_id), ...chats.tabsOf(p).map((t) => t.sessionId).filter((x): x is string => !!x)])].filter((id) => this.marks[id]?.unread);
    if (!ids.length) return n;
    try {
      const changed = await chatManage.readAll(ids);
      for (const m of changed) this.put(m);
      return n + changed.length;
    } catch (e) {
      toast({ kind: "danger", title: "Could not mark the chats read", description: plain(e, "Nothing was changed.") });
      return n;
    }
  }
  private watching = false;
  /** Keeps the saved flag in step with the chats: a turn that ended unseen is saved as unread, the chat that is
   *  opened becomes read, and the rail shows how many chats are unread. Runs once, for the app's lifetime. */
  watch(): void {
    if (this.watching) return;
    this.watching = true;
    let lastActive: string | null = null;
    $effect.root(() => {
      $effect(() => {
        for (const t of chats.tabs) {
          if (t.unread && t.sessionId && !this.marks[t.sessionId]?.unread && !this.saving.has(t.sessionId)) void this.setUnread(refOfTab(t), true, true);
        }
      });
      $effect(() => {
        const key = app.activeView === "chat" ? chats.activeKey : null;
        if (key === lastActive) return;
        lastActive = key;
        const t = key ? chats.tabs.find((x) => x.key === key) : null;
        const sid = t?.sessionId ?? t?.resumeId ?? null;
        if (t && sid && this.marks[sid]?.unread) void this.setUnread({ ...refOfTab(t), sessionId: sid }, false, true);
      });
      $effect(() => {
        app.setBadge("chat", unreadCount(this.marks, this.trashed, chats.tabs));
      });
    });
  }

  private account(c: ChatRef): string | null {
    const id = accounts.current(c.tab?.key ?? `side:${c.sessionId}`, c.sessionId, c.cwd);
    return id && id !== "claude-default" ? id : null;
  }

  startRename(c: ChatRef): void {
    if (!c.sessionId) return;
    this.renaming = c.sessionId;
    requestAnimationFrame(() => document.querySelector<HTMLInputElement>(`[data-chat-rename="${CSS.escape(c.sessionId!)}"]`)?.select());
  }

  async finishRename(c: ChatRef, value: string, save: boolean): Promise<void> {
    if (this.renaming !== c.sessionId) return;
    this.renaming = null;
    if (!save || !c.sessionId) return;
    const title = cleanTitle(value);
    if ((title ?? "") === (this.marks[c.sessionId]?.title ?? "") && title !== null) return;
    try {
      this.put(await chatManage.rename(c.sessionId, title));
      if (c.tab && title) c.tab.title = title;
    } catch (e) {
      toast({ kind: "danger", title: "Could not rename the chat", description: plain(e, "Nothing was changed.") });
    }
  }

  async pin(c: ChatRef, on: boolean): Promise<void> {
    if (!c.sessionId) return;
    try {
      this.put(await chatManage.pin(c.sessionId, on));
    } catch (e) {
      toast({ kind: "danger", title: on ? "Could not pin the chat" : "Could not unpin the chat", description: plain(e, "Nothing was changed.") });
    }
  }

  async archive(c: ChatRef, on: boolean): Promise<void> {
    if (!c.sessionId) return;
    const why = on && c.tab ? blockReason({ sessionId: c.sessionId, running: c.tab.state.running, jobLive: c.tab.jobLive }) : null;
    if (why) return void toast({ title: "Not archived", description: why });
    try {
      this.put(await chatManage.archive(c.sessionId, on));
      if (on && c.tab) chats.closeTab(c.tab.key);
      const name = this.title(c.sessionId, c.title);
      toast({
        kind: "success", title: on ? `Archived “${name}”` : `“${name}” is back in the list`,
        description: on ? "Find it under Archived at the bottom of the list." : undefined,
        action: on ? { label: "Undo", run: () => void this.archive({ ...c, tab: null }, false) } : undefined,
      });
    } catch (e) {
      toast({ kind: "danger", title: "Could not archive the chat", description: plain(e, "Nothing was changed.") });
    }
  }

  /** Moves the transcript to the trash (after the person confirmed). The open chat closes first. */
  async remove(c: ChatRef): Promise<boolean> {
    const why = blockReason({ sessionId: c.sessionId, running: !!c.tab?.state.running, jobLive: c.tab?.jobLive });
    if (why) {
      toast({ title: "Not deleted", description: why });
      return false;
    }
    const name = this.title(c.sessionId, c.title);
    if (c.tab) chats.closeTab(c.tab.key);
    try {
      const item = await chatManage.remove(c.sessionId!, this.account(c), name);
      this.trash = [item, ...this.trash.filter((t) => t.id !== item.id)];
      toast({
        title: `Deleted “${name}”`, description: "It is in Recently deleted for 7 days.", duration: UNDO_MS, testid: "undo-toast",
        action: { label: "Undo", run: () => void this.restore(item) },
      });
      return true;
    } catch (e) {
      toast({ kind: "danger", title: "Could not delete the chat", description: plain(e, "Nothing was changed."), duration: 0 });
      return false;
    }
  }

  async restore(item: TrashedChat): Promise<void> {
    try {
      await chatManage.restore(item.id);
      this.trash = this.trash.filter((t) => t.id !== item.id);
      const p = projects.list.find((x) => item.project && encodeLike(x.path) === item.project.toLowerCase());
      if (p) await chats.loadSessions(p);
      else await Promise.all(projects.list.map((x) => chats.loadSessions(x)));
      toast({ kind: "success", title: `“${item.title}” is back` });
    } catch (e) {
      toast({ kind: "danger", title: "Could not put the chat back", description: plain(e, "It stays in Recently deleted."), duration: 0 });
    }
  }

  copyId(c: ChatRef): void {
    if (!c.sessionId) return;
    navigator.clipboard.writeText(c.sessionId).then(
      () => toast({ kind: "success", title: "Session id copied" }),
      () => toast({ kind: "danger", title: "Could not copy", description: c.sessionId! }),
    );
  }

  async reveal(c: ChatRef): Promise<void> {
    if (!c.sessionId) return;
    try {
      await system.reveal(await chatManage.transcriptPath(c.sessionId, this.account(c)));
    } catch (e) {
      toast({ kind: "danger", title: "Could not show the transcript", description: plain(e, "It may not be saved yet.") });
    }
  }

  /** "Fork from last message": opens the chat, then forks after its last message of yours (keeps the reply). */
  async forkLast(c: ChatRef): Promise<void> {
    const p = projects.byPath(c.cwd);
    if (!c.sessionId || !p) return;
    let t = c.tab ?? chats.tabs.find((x) => x.sessionId === c.sessionId) ?? null;
    if (!t) {
      await chats.openSession(p, { session_id: c.sessionId, cwd: c.cwd, title: c.title, preview: "", updated_ms: Date.now(), messages: 0 });
      t = chats.tabs.find((x) => x.sessionId === c.sessionId || x.resumeId === c.sessionId) ?? null;
    }
    const last = t ? [...t.state.items].reverse().find((i) => i.kind === "user" && forkable(i.text)) : undefined;
    if (!t || !last) return void toast({ title: "Nothing to fork yet", description: "This chat has no message of yours to fork from." });
    if (t.state.running) return void toast({ title: "Not forked", description: "Wait for the reply to finish first." });
    await chats.fork(t, last.key, "fork", false);
  }
}

/** Claude's project folder name for a working folder: every character that is not a letter or digit becomes "-". */
function encodeLike(path: string): string {
  return path.replace(/[^a-zA-Z0-9]/g, "-").toLowerCase();
}

export const manage = new ManageStore();
