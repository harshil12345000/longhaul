// Conversation rewind and fork: pure helpers for the message actions, the confirm dialog and the new
// chat's first state. The backend (`chat_fork`, app/src-tauri/src/chat/fork.rs) names a message by its text and
// which occurrence of that text it is among the conversation's prompts, because the view does not know the
// transcript's line ids of messages typed live.
import type { Item } from "./chat.logic";

/** "rewind": the new chat ends just before the message (the text goes back in the box). "fork": it keeps the
 *  message and its whole reply. */
export type ForkMode = "rewind" | "fork";

const flat = (s: string) => s.split(/\s+/).filter(Boolean).join(" ");

/** Messages that cannot be a fork point: slash commands (the transcript stores them in another form) and the
 *  CLI's own stop notice. */
export function forkable(text: string): boolean {
  const t = text.trim();
  return !!t && !t.startsWith("/") && !t.startsWith("[Request interrupted");
}

/** Why the actions are off right now, in plain words, or null when they are on. */
export function forkBlocked(s: { running: boolean; jobLive: boolean; hasSession: boolean }): string | null {
  if (s.jobLive) return "A long-horizon job from this chat is working. Wait for it to finish, or pause it first.";
  if (s.running) return "Wait for the reply to finish first.";
  if (!s.hasSession) return "This chat has no saved conversation yet.";
  return null;
}

/** The fork point of a user row: its text and which occurrence of that text it is (0 = the first). */
export function forkPoint(items: Item[], userKey: string): { text: string; occurrence: number } | null {
  const target = items.find((x) => x.key === userKey);
  if (!target || target.kind !== "user" || !forkable(target.text)) return null;
  const want = flat(target.text);
  let occurrence = 0;
  for (const it of items) {
    if (it.key === userKey) break;
    if (it.kind === "user" && flat(it.text) === want) occurrence++;
  }
  return { text: target.text, occurrence };
}

/** The rows the new chat starts with: before the message (rewind), or up to the next message (fork). */
export function forkItems(items: Item[], userKey: string, mode: ForkMode): Item[] {
  const i = items.findIndex((x) => x.key === userKey);
  if (i < 0) return [];
  if (mode === "rewind") return items.slice(0, i);
  const next = items.findIndex((x, k) => k > i && x.kind === "user");
  return next < 0 ? items.slice() : items.slice(0, next);
}

/** How many of your messages the rows keep. */
export function promptsIn(items: Item[]): number {
  return items.filter((x) => x.kind === "user").length;
}

/** The words of the confirm dialog. `files`: how many files would go back (null while unknown). */
export function forkWords(mode: ForkMode, filesBack: boolean, files: number | null): { title: string; body: string; confirm: string } {
  if (mode === "fork") {
    return {
      title: "Fork from here?",
      body: "A new chat opens with the conversation up to and including this message and its reply, so you can try another direction. This chat stays in the sidebar as it is. Nothing is deleted and no files change.",
      confirm: "Fork from here",
    };
  }
  const filesLine = !filesBack
    ? "Your files stay as they are now."
    : files === null
      ? "The files changed since this message go back to how they were before it."
      : files === 0
        ? "No files changed since this message, so no file changes."
        : `${files} ${files === 1 ? "file goes" : "files go"} back to how ${files === 1 ? "it was" : "they were"} before this message.`;
  return {
    title: "Rewind the conversation to here?",
    body: `A new chat opens with the conversation up to just before this message, and the message goes back in the box so you can change it. This chat stays in the sidebar as it is, nothing is deleted. ${filesLine}`,
    confirm: filesBack && files ? `Rewind and put ${files} ${files === 1 ? "file" : "files"} back` : "Rewind to here",
  };
}

/** The toast after a fork, with Undo. */
export function forkToast(mode: ForkMode, filesRestored: number): { title: string; description: string } {
  const files = filesRestored ? ` ${filesRestored} ${filesRestored === 1 ? "file is" : "files are"} back as before; Undo closes the new chat but leaves the files.` : "";
  return mode === "rewind"
    ? { title: "Rewound in a new chat", description: `Change the message and send it. The first chat is still in the sidebar.${files}` }
    : { title: "Forked into a new chat", description: `The first chat is still in the sidebar.${files}` };
}

/** The checkpoint a user row got when it was sent (the backend's `Raw {"type":"checkpoint"}` follows the send). */
export function checkpointOf(items: Item[], json: string): { userKey: string; turnId: string } | null {
  let v: unknown;
  try {
    v = JSON.parse(json);
  } catch {
    return null;
  }
  const o = v as { type?: unknown; turn_id?: unknown };
  if (o?.type !== "checkpoint" || typeof o.turn_id !== "string") return null;
  for (let i = items.length - 1; i >= 0; i--) {
    const it = items[i];
    if (it.kind === "user") return { userKey: it.key, turnId: o.turn_id };
  }
  return null;
}
