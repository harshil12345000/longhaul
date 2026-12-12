// Pure rules for which account a chat really starts on and what the chat says about it (a bug:
// an account showed "Not signed in" although it was, and chats in one project ran on whichever account
// was picked LAST in that project). Tests: ./accounts.gate.logic.test.ts. The store is ./accounts.svelte.ts.

import { DEFAULT_IDS, accountLabel, type AccountLike } from "./accounts.logic.ts";

export interface StartPick {
  /** The account picked for THIS chat (its own choice, or the account its session lives on when opened). */
  own?: string | null;
  /** The account remembered for the session being resumed. */
  session?: string | null;
  /** The project's default account. */
  project?: string | null;
  /** The account used last. */
  last?: string | null;
}

/**
 * The account id a chat start sends to the backend. Always one id, never "whatever the backend defaults to":
 * - the chat's own pick, even when it is no longer in the list (the backend then refuses in plain words instead of
 *   quietly using another account);
 * - a resumed session: the account remembered for it, else the default login (its transcript lives there);
 * - a new chat: the project's default, else the last used, when they still exist, else the default login.
 * Another chat's pick never leaks in (it used to: the choice was kept per project folder).
 */
export function accountForStart(list: readonly AccountLike[], input: StartPick, resumed: boolean): string {
  if (input.own) return input.own;
  const ok = (id: string | null | undefined) => !!id && list.some((a) => a.id === id && a.kind === "claude");
  if (resumed) return ok(input.session) ? input.session! : DEFAULT_IDS.claude;
  for (const id of [input.project, input.last]) if (ok(id)) return id!;
  return DEFAULT_IDS.claude;
}

/** The list with each account's sign in state replaced by the CLI's own answer, when one is known. */
export function withStatus<T extends AccountLike>(list: readonly T[], status: Readonly<Record<string, { signed_in: boolean } | undefined>>): T[] {
  return list.map((a) => {
    const s = status[a.id];
    return s && s.signed_in !== a.signed_in ? { ...a, signed_in: s.signed_in } : a;
  });
}

/** The account a chat's pill names: the one its process really runs on once started, else the picked one. */
export function shownAccount(running: string | null | undefined, chosen: string): string {
  return running || chosen;
}

/** The chat header warning for an account its CLI says is not signed in, or null. Unknown is not a warning. */
export function signInWarning(a: Pick<AccountLike, "kind" | "label"> | null, signedIn: boolean | null | undefined): string | null {
  if (!a || signedIn !== false) return null;
  return `${accountLabel(a)} is not signed in. This chat will not start until you sign in; Longhaul never switches it to another account by itself.`;
}

/** True for the backend's refusal of a chat on a signed out account (`ChatError::NotSignedIn`). */
export function isNotSignedInError(message: string | null | undefined): boolean {
  return !!message && /is not signed in, so this chat did not start/.test(message);
}

/** Whether to ask the CLI again: never asked, or the answer is older than `maxAgeMs`. */
export function statusStale(askedAt: number | undefined, now: number, maxAgeMs: number): boolean {
  return askedAt === undefined || now - askedAt >= maxAgeMs;
}
