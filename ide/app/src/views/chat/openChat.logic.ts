// What the chat view does with a `longhaul:open-chat` request ({ id, project?, account? }) from a notification, the
// palette or the sidebar search: show the open chat, open a past session of a listed project, add a
// project that is not listed yet (only when its folder exists), and open the session on its own account.

export interface OpenDetail { id?: string; project?: string | null; account?: string | null }
export interface OpenTabRef { key: string; sessionId: string | null; resumeId: string | null }
export interface OpenProjectRef { id: string; path: string; sessions: string[] }

export type OpenPlan =
  | { kind: "tab"; key: string }
  | { kind: "session"; projectId: string | null; path: string; account: string | null }
  | { kind: "missing-folder"; path: string }
  | { kind: "unknown" };

/** The CLI's own login: a session there needs no account id. */
const DEFAULT_ACCOUNTS = new Set(["", "claude-default"]);

export const samePath = (a: string, b: string) => {
  const n = (s: string) => s.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return n(a) === n(b);
};

/**
 * `folderExists`: whether `detail.project` exists on disk (asked only when the project is not listed; null when
 * not asked). Order: an open chat, a listed project (by path, else the project whose past sessions have the id),
 * an unlisted folder that exists (added), a folder that is gone (said so), nothing to go on.
 */
export function planOpenChat(detail: OpenDetail, tabs: OpenTabRef[], projects: OpenProjectRef[], folderExists: boolean | null): OpenPlan {
  const id = detail.id?.trim();
  if (!id) return { kind: "unknown" };
  const tab = tabs.find((t) => t.key === id || t.sessionId === id || t.resumeId === id);
  if (tab) return { kind: "tab", key: tab.key };
  const account = detail.account && !DEFAULT_ACCOUNTS.has(detail.account) ? detail.account : null;
  const path = detail.project?.trim() || "";
  if (path) {
    const p = projects.find((x) => samePath(x.path, path));
    if (p) return { kind: "session", projectId: p.id, path: p.path, account };
    if (folderExists === true) return { kind: "session", projectId: null, path, account };
    if (folderExists === false) return { kind: "missing-folder", path };
  }
  const owner = projects.find((x) => x.sessions.includes(id));
  if (owner) return { kind: "session", projectId: owner.id, path: owner.path, account };
  return { kind: "unknown" };
}

/** True when the plan needs to know whether the folder exists first. */
export function needsFolderCheck(detail: OpenDetail, tabs: OpenTabRef[], projects: OpenProjectRef[]): boolean {
  const id = detail.id?.trim();
  const path = detail.project?.trim();
  if (!id || !path) return false;
  if (tabs.some((t) => t.key === id || t.sessionId === id || t.resumeId === id)) return false;
  return !projects.some((x) => samePath(x.path, path));
}
