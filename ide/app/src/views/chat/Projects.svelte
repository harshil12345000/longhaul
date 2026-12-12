<!-- The chat sidebar: a Chats / Jobs filter on top. Chats: a tree of projects, each with its chats grouped by state
     (Needs you, Working, then the rest); a chat linked to a long-horizon job shows a moon and a progress sliver and
     is grouped by its job's state. Jobs: every job of every project, grouped Needs you, Working, Done, from the
     one jobs store. Past sessions follow the open chats, newest first. -->
<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Plus from "@lucide/svelte/icons/plus";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import Pencil from "@lucide/svelte/icons/pencil";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import SquareTerminal from "@lucide/svelte/icons/square-terminal";
  import Trash from "@lucide/svelte/icons/x";
  import Moon from "@lucide/svelte/icons/moon";
  import SearchIcon from "@lucide/svelte/icons/search";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import { ChatSearch } from "../../lib/shell/chatSearch.svelte";
  import { projectLabel, shouldSearch, whenLabel } from "../../lib/shell/chatSearch.logic";
  import HitText from "../../lib/shell/HitText.svelte";
  import type { ChatHit, SessionInfo } from "../../lib/ipc/gen";
  import { jobs, progressFrac, jobLine, type Job } from "../../lib/state/jobs.svelte";
  import JobRow from "../../lib/shell/JobRow.svelte";
  import { system } from "../../lib/ipc/api";
  import { app } from "../../lib/state/app.svelte";
  import { projects, projectId, type Project } from "../../lib/state/projects.svelte";
  import { viewById } from "../../lib/shell/registry";
  import { Button, ContextMenu, Dialog, Menu, Skeleton, StatusGlyph, toast, type MenuEntry } from "../../lib/ui";
  import Pin from "@lucide/svelte/icons/pin";
  import PinOff from "@lucide/svelte/icons/pin-off";
  import Archive from "@lucide/svelte/icons/archive";
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Copy from "@lucide/svelte/icons/copy";
  import FileSearch from "@lucide/svelte/icons/file-search";
  import GitFork from "@lucide/svelte/icons/git-fork";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import { timeLabel } from "./chat.logic";
  import { chats, type ChatTab } from "./chat.svelte";
  import { blockReason, deleteWords, purgeWords, sortSessions } from "./manage.logic";
  import { manage, refOfSession, refOfTab, type ChatRef } from "./manage.svelte";
  import AgentChip from "./agents/AgentChip.svelte";
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import Mail from "@lucide/svelte/icons/mail";
  import MailOpen from "@lucide/svelte/icons/mail-open";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import { layout } from "../../lib/state/layout.svelte";
  import { step } from "../../lib/state/layout.logic";
  import { announce, sortable } from "../../lib/shell/sortable";
  import FolderPlus2 from "@lucide/svelte/icons/folder-input";
  import { agents } from "./agents/agents.svelte";
  import ViewMenu from "./sidebar/ViewMenu.svelte";
  import SectionDialog from "./sidebar/SectionDialog.svelte";
  import { DRAG_HINT, sectionDrop } from "./sidebar/sectionDrop";
  import { visible } from "./sidebar/visible";
  import { type Section, type ViewGroup, type ViewItem, buildView, chatStatus, limitGroups } from "../../lib/state/chatView.logic";

  void manage.load();
  manage.watch();

  // ---------------------------------------------------------------- order
  /** One chat row: an open chat or a past session. `id` is the session id, or the tab key of a chat not saved yet. */
  type Row = { kind: "tab"; id: string; t: ChatTab } | { kind: "past"; id: string; s: SessionInfo };
  const tabRowOf = (t: ChatTab): Row => ({ kind: "tab", id: t.sessionId ?? t.key, t });
  const pastRowOf = (s: SessionInfo): Row => ({ kind: "past", id: s.session_id, s });
  const rowName = (r: Row) => (r.kind === "tab" ? manage.title(r.t.sessionId, r.t.title) : r.s.title);
  // ---------------------------------------------------------------- view: group, sort, show, sections
  type Item = ViewItem<Row>;
  /** Rows shown before "Show N more" (open chats always show). */
  const SHORT = 10;
  /** With View all on, rows are drawn in pages of this many as the list scrolls (500 chats stay smooth). */
  const PAGE = 150;
  let renderCap = $state<Record<string, number>>({});

  /** Every chat of a project as a view item: open chats and past ones (archived ones only when Show asks). */
  function itemsOf(p: Project) {
    const tabs = live(p);
    const openIds = new Set(tabs.map((t) => t.sessionId).filter(Boolean));
    const sl = chats.sessionsOf(p);
    const byId = new Map(sl.list.map((s) => [s.session_id, s] as const));
    const sorted = sortSessions(sl.list.filter((s) => !openIds.has(s.session_id)), manage.marks, manage.trashed);
    const view = layout.viewOf(p.id);
    const now = chats.now;
    const items: Item[] = tabs.map((t) => {
      const s = t.sessionId ? byId.get(t.sessionId) : undefined;
      const st = tabState(t);
      const unread = st === "unread" || manage.unread(refOfTab(t));
      const running = st === "running" || st === "needs_you";
      const updated = running ? now : (s?.updated_ms ?? now);
      return {
        id: t.sessionId ?? t.key, name: manage.title(t.sessionId, t.title), updated, created: s?.created_ms ?? s?.updated_ms ?? now,
        pinned: manage.pinned(t.sessionId), unread, archived: false, agents: agents.statsOfTab(t).working > 0, keep: true,
        status: chatStatus({ archived: false, needsYou: st === "needs_you", working: st === "running", unread, done: jobOf(t)?.status === "done" }),
        ref: tabRowOf(t),
      };
    });
    const pastItem = (s: SessionInfo, archived: boolean): Item => {
      const j = jobs.jobForChat(s.session_id);
      const unread = !archived && manage.unread(refOfSession(p, s));
      return {
        id: s.session_id, name: s.title, updated: s.updated_ms, created: s.created_ms ?? s.updated_ms, pinned: !archived && manage.pinned(s.session_id), unread, archived,
        agents: agents.statsOfSession(s.session_id).working > 0, keep: false,
        status: chatStatus({ archived, needsYou: j?.status === "needs_you" || j?.status === "plan", working: j?.status === "working", unread, done: j?.status === "done" }),
        ref: pastRowOf(s),
      };
    };
    for (const s of [...sorted.pinned, ...sorted.rest]) items.push(pastItem(s, false));
    if (view.show.archived) for (const s of sorted.archived) items.push(pastItem(s, true));
    return { tabs, sl, items, view, pinnedPast: sorted.pinned.length };
  }

  /** A project's list as shown: its groups (trimmed to the short list or the drawn page), counts and ids. */
  function computeView(p: Project) {
    const { tabs, sl, items, view, pinnedPast } = itemsOf(p);
    const sort = layout.sortOf(p.id);
    const built = buildView(items, { group: view.group, sort, dir: view.dir, show: view.show, order: layout.state.chats[p.id], sections: view.sections, members: view.members, collapsed: view.collapsed }, chats.now);
    const all = showAll[p.id];
    const cut = limitGroups(built.groups, all ? (renderCap[p.id] ?? PAGE) : SHORT, (t) => t.keep);
    const ids: Record<string, string[]> = {};
    // One flat keyed list of headers and rows: a chat that changes group (regroup, resort) moves its row instead of
    // drawing it again, which keeps 500 chats quick.
    const entries: Entry[] = [];
    for (const g of cut.groups) {
      ids[g.key] = g.items.map((t) => t.id);
      if (g.label) entries.push({ key: `h:${g.key}`, kind: "head", g });
      if (g.collapsed) continue;
      for (const it of g.items) entries.push({ key: `r:${it.id}`, kind: "row", it, group: g.key });
      if (g.kind === "section" && !g.count) entries.push({ key: `e:${g.key}`, kind: "empty", g });
    }
    return {
      tabs, sl, view, sort, manual: sort === "manual", groups: cut.groups, entries, more: cut.more, all: !!all, hidden: built.hidden, total: built.total,
      items, allIds: built.groups.flatMap((g) => g.items.map((t) => t.id)), ids, empty: !items.length && !tabs.length && !pinnedPast,
    };
  }
  type PView = ReturnType<typeof computeView>;
  type Entry = { key: string; kind: "head" | "empty"; g: ViewGroup<Row> } | { key: string; kind: "row"; it: Item; group: string };
  /** Only open projects are worked out; each once per change, not once per row. */
  const views = $derived.by(() => {
    const out: Record<string, PView> = {};
    for (const p of orderedProjects) if (chats.expanded[p.id]) out[p.id] = computeView(p);
    return out;
  });

  // Section entries of chats that are gone for good are dropped once the full list is known (fewer than 200
  // chats come back only when the list is complete).
  $effect(() => {
    for (const p of orderedProjects) {
      const sl = chats.sessionsOf(p);
      if (sl.state !== "ready" || sl.list.length >= 200 || !layout.state.views[p.id]) continue;
      const known = new Set<string>(sl.list.map((s) => s.session_id));
      for (const t of chats.tabsOf(p)) if (t.sessionId) known.add(t.sessionId);
      layout.pruneSections(p.id, known);
    }
  });

  const nameIn = (p: Project, id: string) => {
    const r = views[p.id]?.items.find((x) => x.id === id);
    return r ? r.name : "the chat";
  };
  function moveChat(p: Project, id: string, to: number, shown: string[]) {
    layout.moveChat(p.id, shown, id, to, views[p.id]?.allIds ?? shown);
  }
  const sectionName = (p: Project, sid: string) => layout.viewOf(p.id).sections.find((s) => s.id === sid)?.name ?? "the section";
  function moveToSection(p: Project, id: string, sid: string | null) {
    const was = layout.viewOf(p.id).members[id] ?? null;
    if (was === sid) return;
    layout.setSection(p.id, id, sid);
    const words = sid ? `Moved ${nameIn(p, id)} to ${sectionName(p, sid)}` : `Took ${nameIn(p, id)} out of ${sectionName(p, was ?? "")}`;
    announce(words);
    toast({ title: words, action: { label: "Undo", run: () => layout.setSection(p.id, id, was) } });
  }

  // Sections: one dialog for New section (from the View menu or a chat's menu) and Rename.
  let sectionFor = $state<{ p: Project; editing: Section | null; chat: ChatRef | null } | null>(null);
  let sectionOpen = $state(false);
  function openSection(p: Project, editing: Section | null = null, chat: ChatRef | null = null) {
    sectionFor = { p, editing, chat };
    sectionOpen = true;
  }
  function saveSection(name: string) {
    const f = sectionFor;
    if (!f) return;
    if (f.editing) return void layout.renameSection(f.p.id, f.editing.id, name);
    const id = layout.addSection(f.p.id, name);
    if (!chats.expanded[f.p.id]) chats.toggle(f.p.id);
    if (f.chat?.sessionId) layout.setSection(f.p.id, f.chat.sessionId, id);
    announce(`Section ${name.trim()} created`);
  }
  function deleteSection(p: Project, sec: Section) {
    const before = layout.viewOf(p.id);
    const n = Object.values(before.members).filter((x) => x === sec.id).length;
    layout.deleteSection(p.id, sec.id);
    toast({
      title: `Deleted the section ${sec.name}`,
      description: n ? `Its ${n === 1 ? "chat is" : `${n} chats are`} back in the list.` : undefined,
      action: { label: "Undo", run: () => restoreView(p, before) },
    });
  }
  function restoreView(p: Project, v: ReturnType<typeof layout.viewOf>) {
    layout.restore({ ...layout.state, views: { ...layout.state.views, [p.id]: v } });
  }
  function sectionMenu(p: Project, g: ViewGroup<Row>): MenuEntry[] {
    const list = layout.viewOf(p.id).sections;
    const i = list.findIndex((s) => s.id === g.sectionId);
    const sec = list[i];
    if (!sec) return [];
    return [
      { label: "Rename", icon: Pencil, testid: "section-rename", onSelect: () => openSection(p, sec) },
      { label: "Move up", icon: ArrowUp, disabled: i <= 0, testid: "section-move-up", onSelect: () => layout.moveSection(p.id, sec.id, -1) },
      { label: "Move down", icon: ArrowDown, disabled: i >= list.length - 1, testid: "section-move-down", onSelect: () => layout.moveSection(p.id, sec.id, 1) },
      { kind: "separator" },
      { label: "Delete section", icon: Trash2, danger: true, testid: "section-delete", onSelect: () => deleteSection(p, sec) },
    ];
  }
  /** A group header's test id (the old ids stay on the groups they named). */
  function groupTestid(g: ViewGroup<Row>): string {
    if (g.kind === "section") return "section-header";
    const map: Record<string, string> = { pinned: "pinned", "status:needs": "needs-you", "status:working": "working", "status:done": "done", "status:unread": "unread", "status:idle": "other", "status:archived": "archived", "date:older": "earlier" };
    return `chat-group-${map[g.key] ?? g.key.replace(/^\w+:/, "")}`;
  }
  function viewAll(p: Project) {
    showAll = { ...showAll, [p.id]: !showAll[p.id] };
    renderCap = { ...renderCap, [p.id]: PAGE };
    if (!chats.expanded[p.id]) chats.toggle(p.id);
  }
  function clearFilters(p: Project) {
    for (const k of ["unread", "running", "agents"] as const) layout.setShow(p.id, k, false);
  }
  /** Move up or down from a row's menu: the same move as Alt+Up / Alt+Down. */
  function nudge(p: Project, id: string, shown: string[], dir: -1 | 1) {
    const to = step(shown, id, dir);
    if (to === null) return;
    moveChat(p, id, to, shown);
    announce(`Moved ${nameIn(p, id)} to position ${to + 1} of ${shown.length}`);
  }
  const orderedProjects = $derived(layout.projectsInOrder(projects.list));
  function nudgeProject(p: Project, dir: -1 | 1) {
    const shown = orderedProjects.map((x) => x.id);
    const to = step(shown, p.id, dir);
    if (to === null) return;
    layout.moveProject(shown, p.id, to);
    announce(`Moved ${p.name} to position ${to + 1} of ${shown.length}`);
  }
  async function readAll(p: Project) {
    const n = await manage.readAll(p);
    toast({ kind: "success", title: n ? `Marked ${n} ${n === 1 ? "chat" : "chats"} as read` : "Every chat here is already read" });
  }
  /** Alt+U on a focused chat row: unread or read. */
  function rowKey(e: KeyboardEvent, c: ChatRef, p?: Project) {
    if (p && e.altKey && !e.ctrlKey && (e.key === "ArrowUp" || e.key === "ArrowDown") && !views[p.id]?.manual) {
      e.preventDefault();
      announce(DRAG_HINT);
      toast({ title: DRAG_HINT, description: "Sort by Manual order in this project's View menu, then move chats with Alt+Up and Alt+Down or by dragging.", action: { label: "Use Manual order", run: () => layout.setSort(p.id, "manual") } });
      return;
    }
    if (e.altKey && !e.ctrlKey && !e.metaKey && (e.key === "u" || e.key === "U")) {
      e.preventDefault();
      void manage.setUnread(c, !manage.unread(c));
    }
  }

  // Chat rows: right click or the row's "..." opens the same menu. Delete asks first, naming the chat.
  let confirming = $state<ChatRef | null>(null);
  let confirmOpen = $state(false);
  let chatRenameValue = $state("");
  function rowMenu(c: ChatRef, nav?: { p: Project; id: string; shown: string[] }): MenuEntry[] {
    const saved = !!c.sessionId;
    const unread = manage.unread(c);
    const at = nav ? nav.shown.indexOf(nav.id) : -1;
    // Moving by hand is for Manual order only (the View menu's Sort by); other sorts would undo it at once.
    const manual = !!nav && !!views[nav.p.id]?.manual;
    const moves: MenuEntry[] = nav && manual && nav.shown.length > 1
      ? [
          { label: "Move up", icon: ArrowUp, keys: "Alt+Up", disabled: at <= 0, testid: "chat-move-up", onSelect: () => nudge(nav.p, nav.id, nav.shown, -1) },
          { label: "Move down", icon: ArrowDown, keys: "Alt+Down", disabled: at >= nav.shown.length - 1, testid: "chat-move-down", onSelect: () => nudge(nav.p, nav.id, nav.shown, 1) },
          { kind: "separator" },
        ]
      : [];
    const pinned = manage.pinned(c.sessionId);
    const block = blockReason({ sessionId: c.sessionId, running: !!c.tab?.state.running, jobLive: c.tab?.jobLive });
    const archived = !!c.sessionId && !!manage.marks[c.sessionId]?.archived;
    const view = nav ? layout.viewOf(nav.p.id) : null;
    const member = view && c.sessionId ? (view.members[c.sessionId] ?? null) : null;
    const sid = c.sessionId;
    const sections: MenuEntry[] = nav && view && sid
      ? [
          { kind: "label", label: "Move to section" },
          ...view.sections.map((s): MenuEntry => ({ label: s.name, checked: member === s.id, testid: "chat-move-section", onSelect: () => moveToSection(nav.p, sid, s.id) })),
          ...(view.sections.length ? [{ label: "No section", checked: !member, testid: "chat-no-section", onSelect: () => moveToSection(nav.p, sid, null) } as MenuEntry] : []),
          { label: "New section", icon: FolderPlus2, testid: "chat-new-section", onSelect: () => openSection(nav.p, null, c) },
          { kind: "separator" },
        ]
      : [];
    return [
      { label: unread ? "Mark as read" : "Mark as unread", icon: unread ? MailOpen : Mail, keys: "Alt+U", testid: "mark-unread", onSelect: () => void manage.setUnread(c, !unread) },
      ...moves,
      { label: "Rename", icon: Pencil, disabled: !saved, testid: "chat-rename", onSelect: () => { chatRenameValue = manage.title(c.sessionId, c.title); manage.startRename(c); } },
      { label: pinned ? "Unpin" : "Pin to top", icon: pinned ? PinOff : Pin, disabled: !saved, testid: "chat-pin", onSelect: () => void manage.pin(c, !pinned) },
      archived
        ? { label: "Unarchive", icon: ArchiveRestore, testid: "chat-archive", onSelect: () => void manage.archive(c, false) }
        : { label: block && saved ? "Archive (stop it first)" : "Archive", icon: Archive, disabled: !!block, testid: "chat-archive", onSelect: () => void manage.archive(c, true) },
      { kind: "separator" },
      ...sections,
      { label: "Fork from last message", icon: GitFork, disabled: !saved || !!c.tab?.state.running, testid: "chat-fork-last", onSelect: () => void manage.forkLast(c) },
      { label: "Copy session id", icon: Copy, disabled: !saved, testid: "chat-copy-id", onSelect: () => manage.copyId(c) },
      { label: "Reveal transcript in Explorer", icon: FileSearch, disabled: !saved, testid: "chat-reveal", onSelect: () => void manage.reveal(c) },
      { kind: "separator" },
      { label: block && saved ? "Delete (stop it first)" : "Delete", icon: Trash2, danger: true, disabled: !!block, testid: "chat-delete", onSelect: () => askDelete(c) },
    ];
  }
  function askDelete(c: ChatRef) {
    confirming = c;
    confirmOpen = true;
  }
  async function confirmDelete() {
    const c = confirming;
    confirmOpen = false;
    confirming = null;
    if (c) await manage.remove(c);
  }
  const words = $derived(confirming ? deleteWords(manage.title(confirming.sessionId, confirming.title)) : null);
  /** Archived past chats of every project, newest first. */
  const archivedAll = $derived(
    projects.list.flatMap((p) => sortSessions(chats.sessionsOf(p).list, manage.marks, manage.trashed).archived.map((s) => ({ p, s }))).sort((a, b) => b.s.updated_ms - a.s.updated_ms),
  );
  const trashLive = $derived(manage.live(chats.now));

  let filter = $state<"chats" | "jobs">("chats");
  let renaming = $state<string | null>(null);
  let renameValue = $state("");
  let showAll = $state<Record<string, boolean>>({});

  function menu(p: Project): MenuEntry[] {
    const at = orderedProjects.findIndex((x) => x.id === p.id);
    const sort = layout.sortOf(p.id);
    return [
      { label: "New chat", icon: Plus, keys: "Ctrl+N", onSelect: () => void chats.newChat(p.id) },
      { label: "Mark all as read", icon: CheckCheck, testid: "project-read-all", onSelect: () => void readAll(p) },
      { label: "Rename", icon: Pencil, onSelect: () => startRename(p) },
      { kind: "separator" },
      { kind: "label", label: "Sort chats by" },
      { label: "Recent", checked: sort === "recent", testid: "project-sort-recent", onSelect: () => layout.setSort(p.id, "recent") },
      { label: "Name", checked: sort === "name", testid: "project-sort-name", onSelect: () => layout.setSort(p.id, "name") },
      { label: "My own order", checked: sort === "manual", testid: "project-sort-manual", onSelect: () => layout.setSort(p.id, "manual") },
      { kind: "separator" },
      { label: "Move up", icon: ArrowUp, keys: "Alt+Up", disabled: at <= 0, testid: "project-move-up", onSelect: () => nudgeProject(p, -1) },
      { label: "Move down", icon: ArrowDown, keys: "Alt+Down", disabled: at < 0 || at >= orderedProjects.length - 1, testid: "project-move-down", onSelect: () => nudgeProject(p, 1) },
      { kind: "separator" },
      { label: "Reveal in explorer", icon: FolderOpen, onSelect: () => system.reveal(p.path).catch(() => toast({ kind: "danger", title: "Could not open the folder", description: p.path })) },
      { label: "Open terminal here", icon: SquareTerminal, onSelect: () => openTerminal(p) },
      { kind: "separator" },
      { label: "Remove from list", icon: Trash, danger: true, onSelect: () => chats.removeProject(p.id) },
    ];
  }

  async function openTerminal(p: Project) {
    await projects.select(p.id);
    if (viewById("terminal")) app.open("terminal");
    else toast({ title: "The terminal is not available", description: "Open a terminal from the dock instead." });
  }

  function startRename(p: Project) {
    renaming = p.id;
    renameValue = p.name;
    requestAnimationFrame(() => document.querySelector<HTMLInputElement>(`[data-rename="${CSS.escape(p.id)}"]`)?.select());
  }
  function finishRename(p: Project, save: boolean) {
    if (save) projects.rename(p.id, renameValue);
    renaming = null;
  }

  function live(p: Project): ChatTab[] {
    const hidden = (t: ChatTab) => !!t.sessionId && (manage.trashed.has(t.sessionId) || !!manage.marks[t.sessionId]?.archived);
    return chats.tabsOf(p).filter((t) => (!t.empty || t.state.running || t.key === chats.activeKey) && (!hidden(t) || t.key === chats.activeKey));
  }
  function tabTime(p: Project, t: ChatTab): string {
    const s = chats.sessionsOf(p).list.find((x) => x.session_id === t.sessionId);
    return s ? timeLabel(s.updated_ms, chats.now) : "new";
  }
  /** The job a chat started, if any (the link is kept by the jobs store). */
  function jobOf(t: ChatTab): Job | null {
    return (t.sessionId ? jobs.jobForChat(t.sessionId) : null) ?? jobs.jobForChat(t.key);
  }
  function tabState(t: ChatTab): "needs_you" | "running" | "unread" | null {
    if (t.state.pending > 0) return "needs_you";
    const j = jobOf(t);
    if (j && (j.status === "needs_you" || j.status === "plan")) return "needs_you";
    if (t.state.running || j?.status === "working") return "running";
    return manage.unread(refOfTab(t)) ? "unread" : null;
  }
  const jobCount = $derived(jobs.all.length);

  // Search across past chats of every project and account. From two characters the tree gives way to hits.
  let query = $state("");
  const found = new ChatSearch(20);
  $effect(() => found.set(query));
  const searching = $derived(shouldSearch(query));
  async function openHit(h: ChatHit) {
    const p = projects.byPath(h.project_path) ?? (h.project_path ? projects.add(h.project_path) : null);
    if (!p) return void toast("That chat has no project folder, so it cannot be opened here.");
    // A chat kept by another account resumes on THAT account: the tab is told directly.
    await chats.openSession(p, { session_id: h.session_id, cwd: p.path, title: h.title, preview: h.snippet, updated_ms: h.when, messages: 0 }, h.account_id);
  }
</script>

{#snippet renameBox(c: ChatRef)}
  <input
    class="rename crename"
    data-chat-rename={c.sessionId}
    data-testid="chat-rename-input"
    aria-label="Chat name"
    maxlength="200"
    bind:value={chatRenameValue}
    onkeydown={(e) => { if (e.key === "Enter") void manage.finishRename(c, chatRenameValue, true); else if (e.key === "Escape") { e.stopPropagation(); void manage.finishRename(c, chatRenameValue, false); } }}
    onblur={() => void manage.finishRename(c, chatRenameValue, true)}
  />
{/snippet}

{#snippet more(c: ChatRef, nav?: { p: Project; id: string; shown: string[] })}
  <Menu items={rowMenu(c, nav)} align="end">
    {#snippet trigger(props)}
      <button {...props} type="button" class="mini rowmore" aria-label="More for {manage.title(c.sessionId, c.title)}" title="More" data-testid="chat-menu"><Ellipsis size={14} /></button>
    {/snippet}
  </Menu>
{/snippet}

{#snippet handle(name: string)}
  <span class="grip" data-dnd-handle data-testid="drag-handle" aria-hidden="true" title="Drag to move {name}"><GripVertical size={11} /></span>
{/snippet}

{#snippet tabRow(p: Project, t: ChatTab, group: string, shown: string[], chip = true)}
  {@const st = tabState(t)}
  {@const job = jobOf(t)}
  {@const c = refOfTab(t)}
  {@const name = manage.title(t.sessionId, t.title)}
  {@const id = t.sessionId ?? t.key}
  {@const nav = { p, id, shown }}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <li class="crow" data-dnd-id={id} data-dnd-group={group} data-section-ok={t.sessionId ? "" : undefined} onkeydown={(e) => rowKey(e, c, p)}>
    {@render handle(name)}
    <ContextMenu items={rowMenu(c, nav)}>
      {#if manage.renaming && manage.renaming === t.sessionId}
        {@render renameBox(c)}
      {:else}
        <button type="button" class="thread" class:job={!!job} class:isunread={st === "unread"} class:current={t.key === chats.activeKey && app.activeView === "chat"} data-testid="thread-row" title={job ? `${name}\n${jobLine(job)}` : name} onclick={() => { void chats.activate(t.key); if (manage.unread(c)) void manage.setUnread(c, false, true); }}>
          <span class="glyph">
            {#if job}<span class="moon {job.status}" data-testid="chat-moon" role="img" aria-label="Long-horizon job: {jobLine(job)}"><Moon size={11} strokeWidth={2.25} /></span>
            {:else if st === "needs_you"}<StatusGlyph status="needs_you" size={11} label="Needs your approval" />
            {:else if st === "running"}<StatusGlyph status="running" size={11} label="Running" />
            {:else if st === "unread"}<span class="unread" role="img" aria-label="Unread" data-testid="unread-dot"></span>
            {:else if manage.pinned(t.sessionId)}<span class="pinmark" role="img" aria-label="Pinned"><Pin size={10} /></span>{/if}
          </span>
          <span class="tt">{name}</span>
          <span class="when" class:time={!job && !st}>{job ? job.progressWords.replace(" tasks", "").replace(" task", "") : st === "needs_you" ? "waiting" : st === "running" ? "live" : tabTime(p, t)}</span>
          {#if job}<span class="sliver" aria-hidden="true"><span style:width="{Math.round(progressFrac(job) * 100)}%"></span></span>{/if}
        </button>
        {@render more(c, nav)}
      {/if}
    </ContextMenu>
  </li>
  {#if chip}<AgentChip tab={t} />{/if}
{/snippet}

{#snippet pastRow(p: Project, s: SessionInfo, archived = false, group = "", shown: string[] = [], chip = true)}
  {@const sj = jobs.jobForChat(s.session_id)}
  {@const c = refOfSession(p, s)}
  {@const nav = archived ? undefined : { p, id: s.session_id, shown }}
  {@const un = !archived && manage.unread(c)}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <li class="crow" data-dnd-id={archived ? undefined : s.session_id} data-dnd-group={archived ? undefined : group} data-section-ok={archived ? undefined : ""} onkeydown={(e) => rowKey(e, c, archived ? undefined : p)}>
    {#if !archived}{@render handle(s.title)}{/if}
    <ContextMenu items={rowMenu(c, nav)}>
      {#if manage.renaming && manage.renaming === s.session_id}
        {@render renameBox(c)}
      {:else}
        <button type="button" class="thread" class:isunread={un} data-testid={archived ? "chat-archived-row" : "thread-row"} title={`${s.title}\n${s.preview}`} onclick={() => { void chats.openSession(p, s); if (un) void manage.setUnread(c, false, true); }}>
          <span class="glyph">
            {#if sj}<span class="moon {sj.status}" data-testid="chat-moon" role="img" aria-label="Long-horizon job: {jobLine(sj)}"><Moon size={11} strokeWidth={2.25} /></span>
            {:else if un}<span class="unread" role="img" aria-label="Unread" data-testid="unread-dot"></span>
            {:else if manage.pinned(s.session_id) && !archived}<span class="pinmark" role="img" aria-label="Pinned"><Pin size={10} /></span>{/if}
          </span>
          <span class="tt">{s.title}</span>
          <span class="when" class:time={!archived}>{archived ? p.name : timeLabel(s.updated_ms, chats.now)}</span>
        </button>
        {@render more(c, nav)}
      {/if}
    </ContextMenu>
  </li>
  {#if !archived && chip}<AgentChip project={p} session={s} />{/if}
{/snippet}

{#snippet jobGroup(label: string, list: Job[], id: string)}
  {#if list.length}
    <li class="group" class:needs={id === "needs"} data-testid="jobs-group-{id}">{label} <span class="gcount">{list.length}</span></li>
    {#each list as j (j.run)}<li><JobRow job={j} showProject /></li>{/each}
  {/if}
{/snippet}

<div class="side" data-testid="chat-sessions">
  <div class="filter" role="tablist" aria-label="Show" data-testid="jobs-filter">
    <button type="button" role="tab" aria-selected={filter === "chats"} class:on={filter === "chats"} onclick={() => (filter = "chats")} data-testid="filter-chats">Chats</button>
    <button type="button" role="tab" aria-selected={filter === "jobs"} class:on={filter === "jobs"} onclick={() => (filter = "jobs")} data-testid="filter-jobs">
      Jobs{#if jobs.totals.needsYou}<span class="fneeds" aria-label="{jobs.totals.needsYou} need you">{jobs.totals.needsYou}</span>{:else if jobCount}<span class="fcount">{jobCount}</span>{/if}
    </button>
  </div>

  {#if filter === "jobs"}
    <ul class="jobs" data-testid="jobs-list" aria-label="Jobs in every project">
      {#if !jobs.loaded}
        <li class="pad"><Skeleton lines={3} /></li>
      {:else if jobCount === 0}
        <li class="none">No jobs yet. Turn on Long-horizon in a chat: the job shows here, with what needs you.</li>
      {:else}
        {@render jobGroup("Needs you", jobs.groups.needs, "needs")}
        {@render jobGroup("Working", jobs.groups.working, "working")}
        {@render jobGroup("Done", jobs.groups.done, "done")}
      {/if}
    </ul>
  {:else}
  <div class="find">
    <SearchIcon size={13} aria-hidden="true" />
    <input
      type="search"
      bind:value={query}
      placeholder="Search chats"
      aria-label="Search past chats in every project"
      data-testid="chat-search"
      onkeydown={(e) => { if (e.key === "Escape" && query) { e.stopPropagation(); query = ""; } }}
    />
  </div>

  {#if searching}
    <ul class="hits" data-testid="chat-search-results" aria-label="Chats that match" aria-busy={found.status === "searching"}>
      {#if found.status === "error"}
        <li class="err">Could not search past chats. {found.error} <button type="button" class="link" onclick={() => found.set(query)}>Retry</button></li>
      {:else if found.status === "searching" && !found.hits.length}
        <li class="pad"><Skeleton lines={3} /></li>
      {:else if found.status === "ready" && !found.hits.length}
        <li class="none" data-testid="chat-search-empty">No past chat matches “{query.trim()}”. Try other words from the chat.</li>
      {/if}
      {#each found.hits as h (h.account_id + h.session_id)}
        <li>
          <button type="button" class="hit" class:current={!!chats.active && (chats.active.sessionId === h.session_id || chats.active.resumeId === h.session_id) && app.activeView === "chat"} data-testid="chat-search-hit" title={`${h.title}\n${h.project_path}`} onclick={() => openHit(h)}>
            <MessageSquare size={12} aria-hidden="true" />
            <span class="hbody">
              <span class="htop"><span class="tt"><HitText text={h.title} query={found.answered} /></span><span class="when">{whenLabel(h.when, chats.now)}</span></span>
              <span class="hproj">{projectLabel(h.project_path)}</span>
              {#if h.snippet && h.snippet !== h.title}<span class="hsnip"><HitText text={h.snippet} query={found.answered} /></span>{/if}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {:else}
  <div class="top">
    <Button variant="secondary" size="sm" data-testid="project-add" onclick={() => chats.addProject()}>
      {#snippet icon()}<FolderPlus size={14} />{/snippet}
      Add project
    </Button>
  </div>

  {#if projects.list.length === 0}
    <p class="none">No projects yet. Add a folder to chat with Claude Code inside it.</p>
  {/if}

  <ul class="tree" data-testid="project-list" aria-label="Projects" use:sortable={{ onmove: (id, to, shown) => layout.moveProject(shown, id, to), label: (id) => projects.list.find((x) => x.id === id)?.name ?? "the project" }}>
    {#each orderedProjects as p (p.id)}
      {@const pv = views[p.id]}
      {@const busy = chats.tabsOf(p).some((t) => t.state.running)}
      {@const isOpen = !!chats.expanded[p.id]}
      {@const active = projects.activeId === p.id}
      <li class="project" class:active data-dnd-id={p.id}>
        {@render handle(p.name)}
        <ContextMenu items={menu(p)}>
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="prow" data-testid="project-row" data-project={p.path} data-dnd-ghost>
            {#if renaming === p.id}
              <input
                class="rename"
                data-rename={p.id}
                aria-label="Project name"
                bind:value={renameValue}
                onkeydown={(e) => { if (e.key === "Enter") finishRename(p, true); else if (e.key === "Escape") finishRename(p, false); }}
                onblur={() => finishRename(p, true)}
              />
            {:else}
              <button
                type="button"
                class="pbtn"
                title={p.path}
                aria-expanded={isOpen}
                aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
                onclick={() => { if (active) chats.toggle(p.id); else void chats.selectProject(p.id); }}
              >
                <ChevronRight size={12} class={isOpen ? "chev rot" : "chev"} aria-hidden="true" />
                <span class="pname">{p.name}</span>
                {#if busy}<span class="pdot" title="A chat is running" aria-label="A chat is running"></span>{/if}
              </button>
            {/if}
            <div class="pacts" class:filtered={!!pv?.hidden}>
              <ViewMenu projectId={p.id} projectName={p.name} hidden={pv?.hidden ?? 0} allShown={!!pv?.all} canViewAll={!!pv?.more} onnewsection={() => openSection(p)} onviewall={() => viewAll(p)} />
              <button type="button" class="mini" aria-label="New chat in {p.name}" title="New chat in {p.name}" data-testid="project-new-chat" onclick={() => chats.newChat(p.id)}>
                <Plus size={14} />
              </button>
              <Menu items={menu(p)} align="end">
                {#snippet trigger(props)}
                  <button {...props} type="button" class="mini" aria-label="More for {p.name}" title="More" data-testid="project-menu"><Ellipsis size={14} /></button>
                {/snippet}
              </Menu>
            </div>
          </div>
        </ContextMenu>
        {#if isOpen}
          {@const v = pv ?? computeView(p)}
          <ul
            class="threads"
            class:notime={!v.view.show.time}
            class:manual={v.manual}
            aria-label="Chats in {p.name}"
            use:sectionDrop={{ manual: v.manual, onsection: (id, sec) => moveToSection(p, id, sec), label: (id) => nameIn(p, id), sectionName: (sid) => sectionName(p, sid) }}
            use:sortable={{ disabled: !v.manual, onmove: (id, to, shown) => moveChat(p, id, to, shown), label: (id) => nameIn(p, id) }}
          >
            {#each v.entries as e (e.key)}
              {#if e.kind === "row"}
                {#if e.it.ref.kind === "tab"}{@render tabRow(p, e.it.ref.t, e.group, v.ids[e.group] ?? [], v.view.show.chip)}{:else}{@render pastRow(p, e.it.ref.s, false, e.group, v.ids[e.group] ?? [], v.view.show.chip)}{/if}
              {:else if e.kind === "empty"}
                <li class="quiet secempty" data-testid="section-empty">Drag a chat here, or use Move to section in its menu</li>
              {:else}
                {@const g = e.g}
                <li class="group" class:needs={g.key === "status:needs"} class:sec={g.kind === "section"} data-testid={groupTestid(g)} data-section-drop={g.sectionId} data-group={g.key}>
                  <button type="button" class="ghead" aria-expanded={!g.collapsed} title={g.collapsed ? `Show ${g.label}` : `Fold ${g.label}`} onclick={() => layout.toggleGroup(p.id, g.key)}>
                    <ChevronRight size={11} class={g.collapsed ? "chev" : "chev rot"} aria-hidden="true" />
                    <span class="glabel">{g.label}</span>
                    <span class="gcount">{g.count}</span>
                  </button>
                  {#if g.kind === "section"}
                    <Menu items={sectionMenu(p, g)} align="end">
                      {#snippet trigger(props)}
                        <button {...props} type="button" class="mini gmore" aria-label="More for the section {g.label}" title="Section options" data-testid="section-menu"><Ellipsis size={13} /></button>
                      {/snippet}
                    </Menu>
                  {/if}
                </li>
              {/if}
            {/each}
            {#if v.sl.state === "loading"}
              <li class="pad"><Skeleton lines={2} /></li>
            {:else if v.sl.state === "error"}
              <li class="err" title={v.sl.error ?? ""}>Past chats did not load. <button type="button" class="link" onclick={() => chats.loadSessions(p)}>Retry</button></li>
            {/if}
            {#if v.more && v.all}
              <li use:visible={() => (renderCap = { ...renderCap, [p.id]: (renderCap[p.id] ?? PAGE) + PAGE })}><button type="button" class="link more" data-testid="view-more" onclick={() => (renderCap = { ...renderCap, [p.id]: (renderCap[p.id] ?? PAGE) + PAGE })}>Show {v.more} more</button></li>
            {:else if v.more}
              <li><button type="button" class="link more" data-testid="view-more" onclick={() => viewAll(p)}>Show {v.more} more</button></li>
            {:else if v.all && v.total > SHORT}
              <li><button type="button" class="link more" onclick={() => viewAll(p)}>Show fewer</button></li>
            {/if}
            {#if v.sl.state === "ready" && !v.total && v.hidden}
              <li class="quiet" data-testid="view-empty">No chats match this view. <button type="button" class="link" onclick={() => clearFilters(p)}>Show all chats</button></li>
            {:else if v.sl.state === "ready" && v.empty && !v.view.sections.length}
              <li class="quiet">No chats yet</li>
            {/if}
          </ul>
        {/if}
      </li>
    {/each}
  </ul>

  {#if archivedAll.length || trashLive.length}
    <div class="archived" data-testid="chat-archived-group">
      <button type="button" class="atoggle" aria-expanded={manage.showArchived} data-testid="chat-archived-toggle" onclick={() => (manage.showArchived = !manage.showArchived)}>
        <ChevronRight size={12} class={manage.showArchived ? "chev rot" : "chev"} aria-hidden="true" />
        <Archive size={12} aria-hidden="true" />
        <span>Archived</span>
        <span class="gcount">{archivedAll.length + trashLive.length}</span>
      </button>
      {#if manage.showArchived}
        <ul class="threads" aria-label="Archived chats">
          {#each archivedAll as { p, s } (s.session_id)}{@render pastRow(p, s, true)}{/each}
          {#if !archivedAll.length}<li class="quiet">No archived chats</li>{/if}
          {#if trashLive.length}
            <li class="group" data-testid="chat-group-deleted">Recently deleted</li>
            {#each trashLive as t (t.id)}
              <li class="trow" data-testid="chat-trash-row">
                <span class="glyph"><Trash2 size={11} aria-hidden="true" /></span>
                <span class="tt" title={t.title}>{t.title}</span>
                <span class="when" title="Removed for good on {new Date(t.purge_ms).toLocaleDateString()}">{purgeWords(t.purge_ms, chats.now)}</span>
                <button type="button" class="mini" aria-label="Put back {t.title}" title="Put back" data-testid="chat-trash-restore" onclick={() => manage.restore(t)}><RotateCcw size={13} /></button>
              </li>
            {/each}
          {/if}
        </ul>
      {/if}
    </div>
  {/if}
  {/if}
  {/if}
</div>

<SectionDialog bind:open={sectionOpen} projectName={sectionFor?.p.name ?? ""} sections={sectionFor ? layout.viewOf(sectionFor.p.id).sections : []} editing={sectionFor?.editing ?? null} chatName={sectionFor?.chat ? manage.title(sectionFor.chat.sessionId, sectionFor.chat.title) : null} onsave={saveSection} />

<Dialog bind:open={confirmOpen} title={words?.title ?? "Delete this chat?"} description={words?.body} size="sm" data-testid="chat-delete-dialog" onclose={() => (confirming = null)}>
  <p class="dnote">Only this chat's saved conversation moves. Your project files are not touched.</p>
  {#snippet footer()}
    <Button variant="ghost" size="sm" onclick={() => { confirmOpen = false; confirming = null; }}>Cancel</Button>
    <Button variant="danger" size="sm" data-testid="chat-delete-confirm" onclick={confirmDelete}>Delete</Button>
  {/snippet}
</Dialog>

<style>
  .side { display: flex; flex-direction: column; min-height: 100%; padding-bottom: var(--s-4); }
  .filter { display: flex; gap: 2px; margin: var(--s-1) var(--s-3) var(--s-2); padding: 2px; border-radius: var(--radius-sm); background: var(--bg-2); border: 1px solid var(--border-subtle); }
  .filter button { flex: 1; display: inline-flex; align-items: center; justify-content: center; gap: var(--s-1); height: 24px; border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .filter button:hover { color: var(--text-1); }
  .filter button.on { background: var(--bg-4); color: var(--text-1); font-weight: var(--w-medium); }
  .filter button:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .fcount { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .fneeds { min-width: 16px; padding: 0 4px; border-radius: 8px; background: var(--warn); color: var(--bg-0); font-family: var(--font-mono); font-size: var(--fs-11); line-height: 16px; }
  .jobs { padding: 0 var(--s-2); }
  .jobs .group { padding-left: var(--s-2); }
  .gcount { font-family: var(--font-mono); margin-left: var(--s-1); }
  .moon { display: inline-flex; color: var(--text-3); }
  .moon.working { color: var(--accent-text); }
  .moon.needs_you, .moon.plan { color: var(--warn); }
  .moon.done { color: var(--success); }
  .thread.job { position: relative; }
  .sliver { position: absolute; left: calc(var(--s-2) + var(--s-3) + 12px + var(--s-2)); right: var(--s-2); bottom: 2px; height: 2px; border-radius: 1px; background: var(--bg-4); overflow: hidden; }
  .sliver > span { display: block; height: 100%; background: var(--accent); }
  .top { padding: var(--s-1) var(--s-3) var(--s-3); }
  .find { position: relative; display: flex; align-items: center; margin: 0 var(--s-3) var(--s-2); color: var(--text-3); }
  .find :global(svg) { position: absolute; left: var(--s-2); pointer-events: none; }
  .find input {
    width: 100%; height: 26px; padding: 0 var(--s-2) 0 calc(var(--s-2) + 13px + var(--s-2)); box-sizing: border-box;
    background: var(--bg-1); color: var(--text-1); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); font: inherit; font-size: var(--fs-12); outline: 0;
  }
  .find input::placeholder { color: var(--text-3); }
  .find input:focus-visible { border-color: var(--accent); box-shadow: var(--focus-ring); }
  .hits { padding: 0 var(--s-2); }
  .hit {
    display: flex; align-items: flex-start; gap: var(--s-2); width: 100%; padding: 6px var(--s-2); background: none; border: 0; border-radius: var(--radius-sm);
    color: var(--text-3); font: inherit; font-size: var(--fs-12); text-align: left; cursor: pointer;
  }
  .hit > :global(svg) { flex: none; margin-top: 3px; }
  .hit:hover { background: var(--bg-3); }
  .hit.current { background: var(--bg-4); }
  .hit:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .hbody { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .htop { display: flex; align-items: baseline; gap: var(--s-2); min-width: 0; color: var(--text-1); }
  .hproj { font-size: var(--fs-11); color: var(--text-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hsnip { color: var(--text-2); line-height: 1.4; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .top :global(button) { width: 100%; justify-content: flex-start; }
  .none { margin: 0; padding: var(--s-2) var(--s-4); color: var(--text-3); font-size: var(--fs-12); line-height: var(--lh-prose); }
  ul { list-style: none; margin: 0; padding: 0; }
  .tree { padding: 0 var(--s-2); }
  .project { margin-bottom: var(--s-1); }
  .prow { position: relative; display: flex; align-items: center; border-radius: var(--radius-sm); }
  .prow:hover { background: var(--bg-3); }
  .pbtn {
    flex: 1; min-width: 0; display: flex; align-items: center; gap: var(--s-2); height: var(--row-height); padding: 0 var(--s-2);
    background: none; border: 0; color: var(--text-2); font: inherit; font-weight: var(--w-medium); cursor: pointer; border-radius: var(--radius-sm); text-align: left;
  }
  .active .pbtn { color: var(--text-1); }
  .pbtn :global(.chev) { color: var(--text-3); flex: none; transition: transform var(--dur-fast) var(--ease-out); }
  .pbtn :global(.chev.rot) { transform: rotate(90deg); }
  .pname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pdot { width: 6px; height: 6px; border-radius: 50%; background: var(--accent); flex: none; }
  .pacts { display: flex; align-items: center; gap: 2px; flex: none; padding-right: var(--s-1); opacity: 0; transition: opacity var(--dur-instant); }
  .prow:hover .pacts, .prow:focus-within .pacts, .active .pacts, .pacts.filtered { opacity: 1; }
  /* New chat (+) and More (...): one square size, icon centred, same radius and hover fill. */
  .mini {
    display: inline-grid; place-items: center; flex: none; box-sizing: border-box; width: 24px; height: 24px; padding: 0; margin: 0;
    border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-2); line-height: 0; cursor: pointer;
  }
  .mini :global(svg) { display: block; }
  .mini:hover, .mini[data-state="open"] { background: var(--bg-4); color: var(--text-1); }
  .rename {
    flex: 1; min-width: 0; height: calc(var(--row-height) - 2px); margin: 1px 0; padding: 0 var(--s-2);
    background: var(--bg-1); color: var(--text-1); border: 1px solid var(--accent); border-radius: var(--radius-sm); font: inherit; outline: 0;
  }
  .threads { padding: 1px 0 var(--s-2) 0; }
  .group { padding: var(--s-2) var(--s-2) 2px calc(var(--s-3) + 12px + var(--s-2)); font-size: var(--fs-11); font-weight: var(--w-medium); color: var(--text-3); }
  .group.needs { color: var(--warn); }
  /* Chat list group headers: fold with a click; the chevron sits in the glyph column of the rows. */
  .threads > .group { position: relative; display: flex; align-items: center; padding: var(--s-2) 0 1px 0; }
  .ghead {
    flex: 1; min-width: 0; display: flex; align-items: center; gap: var(--s-2); height: 22px; padding: 0 var(--s-2); margin: 0;
    background: none; border: 0; border-radius: var(--radius-sm); color: inherit; font: inherit; cursor: pointer; text-align: left;
  }
  .ghead :global(.chev) { flex: none; width: 12px; margin-left: var(--s-3); color: var(--text-3); transition: transform var(--dur-fast) var(--ease-out); }
  .ghead :global(.chev.rot) { transform: rotate(90deg); }
  .ghead:hover { color: var(--text-1); }
  .ghead:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .glabel { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ghead .gcount { margin-left: 0; color: var(--text-3); font-weight: var(--w-regular, 400); }
  .group.sec { color: var(--text-2); }
  .gmore { width: 22px; height: 22px; margin-right: var(--s-1); opacity: 0; }
  .group:hover .gmore, .group:focus-within .gmore, .gmore[data-state="open"] { opacity: 1; }
  /* A chat dragged over a section header: the whole header lights up (an outline, never a side stripe). */
  .threads > .group:global(.drop-on) .ghead { background: var(--accent-wash); box-shadow: inset 0 0 0 1px var(--accent); color: var(--text-1); }
  .secempty { font-size: var(--fs-11); padding-top: 2px; padding-bottom: var(--s-1); }
  .notime .when.time { display: none; }
  .thread {
    display: flex; align-items: center; gap: var(--s-2); width: 100%; height: var(--row-height); padding: 0 var(--s-2) 0 var(--s-2);
    background: none; border: 0; border-radius: var(--radius-sm); color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; text-align: left;
  }
  .thread:hover { background: var(--bg-3); color: var(--text-1); }
  .thread.current { background: var(--bg-4); color: var(--text-1); }
  .glyph { width: 12px; flex: none; display: inline-grid; place-items: center; margin-left: var(--s-3); }
  .unread { width: 6px; height: 6px; border-radius: 50%; background: var(--info); }
  .tt { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .when { flex: none; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .pad { padding: var(--s-2) var(--s-4) var(--s-2) var(--s-7); }
  .err, .quiet { padding: var(--s-1) var(--s-3) var(--s-1) var(--s-7); font-size: var(--fs-12); color: var(--text-3); }
  .err { color: var(--danger); }
  .link { background: none; border: 0; padding: 0; color: var(--accent); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .more { padding-left: calc(var(--s-7) + var(--s-1)); height: 24px; }
  .pbtn:focus-visible, .thread:focus-visible, .mini:focus-visible, .link:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  /* Chat rows: the "..." sits over the time on hover or focus; right click opens the same menu. */
  .crow { position: relative; }
  .rowmore { position: absolute; right: var(--s-1); top: 50%; transform: translateY(-50%); opacity: 0; background: var(--bg-3); }
  .crow:hover .rowmore, .crow:focus-within .rowmore, .rowmore[data-state="open"] { opacity: 1; }
  .crow:hover .when, .crow:focus-within .when { visibility: hidden; }
  .crow .thread { padding-right: calc(var(--s-2) + 4px); }
  .pinmark { display: inline-flex; color: var(--text-3); }
  .crename { width: calc(100% - var(--s-3)); margin-left: calc(var(--s-3) + 12px); box-sizing: border-box; font-size: var(--fs-12); }
  .archived { margin: var(--s-3) var(--s-2) 0; padding-top: var(--s-2); border-top: 1px solid var(--border-subtle); }
  .atoggle {
    display: flex; align-items: center; gap: var(--s-2); width: 100%; height: var(--row-height); padding: 0 var(--s-2);
    background: none; border: 0; border-radius: var(--radius-sm); color: var(--text-3); font: inherit; font-size: var(--fs-12); cursor: pointer; text-align: left;
  }
  .atoggle:hover { background: var(--bg-3); color: var(--text-1); }
  .atoggle:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .atoggle :global(.chev) { flex: none; transition: transform var(--dur-fast) var(--ease-out); }
  .atoggle :global(.chev.rot) { transform: rotate(90deg); }
  .atoggle .gcount { margin-left: auto; }
  .trow { display: flex; align-items: center; gap: var(--s-2); height: var(--row-height); padding: 0 var(--s-1) 0 var(--s-2); font-size: var(--fs-12); color: var(--text-3); }
  .trow .tt { color: var(--text-2); }
  .dnote { margin: 0; font-size: var(--fs-12); color: var(--text-3); line-height: var(--lh-prose); }
  /* Reorder: a grip shows on hover at the row's left; the whole row drags with a mouse, the grip with touch. */
  .project { position: relative; }
  .grip {
    position: absolute; z-index: 1; top: 0; height: var(--row-height); width: 12px; display: grid; place-items: center;
    color: var(--text-3); cursor: grab; opacity: 0; touch-action: none; transition: opacity var(--dur-instant);
  }
  .project > .grip { left: -9px; }
  .crow > .grip { left: 3px; }
  .grip:hover { color: var(--text-1); }
  .crow:hover > .grip, .project:has(.prow:hover) > .grip, .project > .grip:hover { opacity: 1; }
  .prow:hover { cursor: default; }
  @media (hover: none) { .grip { opacity: 0.6; } }
  .thread.isunread .tt { color: var(--text-1); font-weight: var(--w-semibold, 600); }
</style>
