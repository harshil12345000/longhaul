// Mock for chat management: marks (titles, pins, archive) and the trash, in memory. Scenarios from `?mock=`:
// `error` makes every call fail; anything else starts with one archived chat and one recently deleted chat of the
// demo project, so the Archived area has something to show.
import { registerMock } from "../index";
import type { ChatMark, TrashedChat } from "../gen";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";
const DAY = 86_400_000;
const fail = (m: string): never => {
  throw new Error(m);
};

const marks = new Map<string, ChatMark>();
const trash: TrashedChat[] = [];
if (scenario !== "empty" && scenario !== "error") {
  // Made up: the last demo chat of the main project (mock/chat.ts) is archived; one older chat sits in the trash.
  const archived = "5b1e2c4a-0d1f-4e55-9a1c-000000000008";
  marks.set(archived, { session_id: archived, title: null, pinned: false, archived: true, unread: false });
  // One past chat has a reminder nobody opened yet, so the unread dot shows in the demo.
  const fresh = "5b1e2c4a-0d1f-4e55-9a1c-000000000002";
  marks.set(fresh, { session_id: fresh, title: null, pinned: false, archived: false, unread: true });
  trash.push({
    id: "demo-trash-1", session_id: "9a1c0d7e-0000-4000-8000-00000000d001", title: "Try a softer tone for evening reminders", account_id: "claude-default",
    project: "C--dev-tideline", deleted_ms: Date.now() - 2 * DAY, purge_ms: Date.now() + 5 * DAY,
  });
}

function mark(id: string, f: (m: ChatMark) => void): ChatMark {
  if (scenario === "error") fail("Could not save the change.");
  const m = { ...(marks.get(id) ?? { session_id: id, title: null, pinned: false, archived: false, unread: false }) };
  f(m);
  if (!m.title && !m.pinned && !m.archived && !m.unread) marks.delete(id);
  else marks.set(id, m);
  return m;
}

// Registered after this module finishes loading: the mock folder is imported by ../index while it is still
// being evaluated, and the bundler may place this module before the handler map exists.
function register(): void {
  registerMock("chat_marks", () => (scenario === "error" ? fail("Could not read the chat list settings.") : [...marks.values()]));
  registerMock("chat_rename", (a) => mark(a.sessionId, (m) => (m.title = (a.title ?? "").replace(/\s+/g, " ").trim() || null)));
  registerMock("chat_pin", (a) => mark(a.sessionId, (m) => (m.pinned = !!a.pinned)));
  registerMock("chat_archive", (a) => mark(a.sessionId, (m) => (m.archived = !!a.archived)));
  registerMock("chat_set_unread", (a) => mark(a.sessionId, (m) => (m.unread = !!a.unread)));
  registerMock("chat_read_all", (a) => {
    if (scenario === "error") fail("Could not save the change.");
    const out: ChatMark[] = [];
    for (const id of (a.sessionIds ?? []) as string[]) if (marks.get(id)?.unread) out.push(mark(id, (m) => (m.unread = false)));
    return out;
  });
  registerMock("chat_delete", (a): TrashedChat => {
    if (scenario === "error") fail("Could not move the chat to the trash.");
    const now = Date.now();
    const item: TrashedChat = { id: `${a.sessionId}-${now}`, session_id: a.sessionId, title: a.title || "Chat", account_id: a.accountId ?? "claude-default", project: "C--dev-tideline", deleted_ms: now, purge_ms: now + 7 * DAY };
    trash.unshift(item);
    return item;
  });
  registerMock("chat_restore", (a): TrashedChat => {
    const i = trash.findIndex((t) => t.id === a.trashId);
    if (i < 0) fail("That chat is no longer in Recently deleted.");
    return trash.splice(i, 1)[0];
  });
  registerMock("chat_trash_list", () => (scenario === "error" ? fail("Could not read Recently deleted.") : [...trash]));
  registerMock("chat_trash_purge_old", () => 0);
  registerMock("chat_transcript_path", (a) => `C:\\Users\\demo\\.claude\\projects\\C--dev-tideline\\${a.sessionId}.jsonl`);
}
queueMicrotask(register);
