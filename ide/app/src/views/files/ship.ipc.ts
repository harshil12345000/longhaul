// End bar commands. The backend (app/src-tauri/src/ship/) has them, but `ipc/api.ts` has no typed
// wrappers yet, so they go through the low level `call` here.
// In the browser build the mock in ipc/mock/files-views.ts answers them; the real app never sees mock data.
//
//   gh_detect() -> GhInfo { installed, version, logged_in }
//   git_push_branch(cwd, branch)                       no force; refuses main and master
//   git_pr_create(cwd, branch, title, body) -> String  the PR link
//   git_branch_delete(cwd, branch)                     local longhaul/... branches only, never the current one
//   git_pr_status(cwd, branch) -> PrStatus | null      the PR's checks and review (read only, never merges)

import { call } from "../../lib/ipc/index";
import type { PrStatus } from "../../lib/ipc/gen";

export type { PrStatus };

export interface GhInfo {
  installed: boolean;
  version: string | null;
  logged_in: boolean | null;
}

export const ship = {
  ghDetect: () => call<GhInfo>("gh_detect"),
  pushBranch: (cwd: string, branch: string) => call<void>("git_push_branch", { cwd, branch }),
  prCreate: (cwd: string, branch: string, title: string, body: string) => call<string>("git_pr_create", { cwd, branch, title, body }),
  branchDelete: (cwd: string, branch: string) => call<void>("git_branch_delete", { cwd, branch }),
  prStatus: (cwd: string, branch: string) => call<PrStatus | null>("git_pr_status", { cwd, branch }),
};

/** gh is looked up once per app session; a failed lookup counts as "not installed". */
let ghOnce: Promise<GhInfo> | null = null;
export function ghInfo(): Promise<GhInfo> {
  ghOnce ??= ship.ghDetect().catch(() => ({ installed: false, version: null, logged_in: null }));
  return ghOnce;
}

/** Backend errors in plain words: the raw text stays, prefixed when it is a missing command. */
export function plainError(e: unknown): string {
  const m = e instanceof Error ? e.message : String(e);
  if (/not found|unknown command|no mock registered/i.test(m)) return "This version of Longhaul cannot do that yet.";
  return m;
}
