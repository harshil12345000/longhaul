// Pure rules for provider accounts. The store is ./accounts.svelte.ts; tests: ./accounts.logic.test.ts.

export type AccountKind = "claude" | "codex";

/** The fields of a provider account the UI needs (the `ProviderAccount` type from the backend fits). */
export interface AccountLike {
  id: string;
  kind: string;
  label: string;
  signed_in: boolean | null;
  /** The signed in email the CLI reported (None: unknown, signed out, or the CLI prints none, like Codex). */
  email?: string | null;
}

export const DEFAULT_IDS: Record<AccountKind, string> = { claude: "claude-default", codex: "codex-default" };

export function providerName(kind: string): string {
  return kind === "codex" ? "Codex" : "Claude";
}

/** `Claude · work`. */
export function accountLabel(a: Pick<AccountLike, "kind" | "label">): string {
  return `${providerName(a.kind)} · ${a.label}`;
}

/** The pill and the picker show accounts only when there is a real choice: two or more accounts in total. */
export function showAccounts(list: readonly AccountLike[]): boolean {
  return list.length >= 2;
}

/** Accounts of the providers a chat may use, default login first within each provider. */
export function choicesFor(list: readonly AccountLike[], allowed: readonly string[]): AccountLike[] {
  return list.filter((a) => allowed.includes(a.kind));
}

export interface PickInput {
  /** The account this chat already runs on (its session was started there). */
  chat?: string | null;
  /** The account remembered for the session being resumed. */
  session?: string | null;
  /** The project's default account. */
  project?: string | null;
  /** The account used last. */
  last?: string | null;
}

/**
 * The account a chat starts on: the chat's own, else the resumed session's, else the project default, else
 * the last one used, else the default login. Ids that no longer exist are skipped. Null means the default login.
 */
export function pickAccount(list: readonly AccountLike[], kind: AccountKind, input: PickInput): string | null {
  const ok = (id: string | null | undefined) => !!id && list.some((a) => a.id === id && a.kind === kind);
  for (const id of [input.chat, input.session, input.project, input.last]) if (ok(id)) return id!;
  return null;
}

/** Another account of the same provider to offer as "Continue on ...", signed in ones first. */
export function continueChoices(list: readonly AccountLike[], current: string | null): AccountLike[] {
  const cur = list.find((a) => a.id === (current ?? DEFAULT_IDS.claude)) ?? list.find((a) => a.id === DEFAULT_IDS.claude);
  const kind = cur?.kind ?? "claude";
  return list
    .filter((a) => a.kind === kind && a.id !== (cur?.id ?? DEFAULT_IDS.claude))
    .sort((a, b) => Number(b.signed_in === true) - Number(a.signed_in === true));
}

/** Plain check of a new account name, mirroring the backend rule (1 to 40 characters, unique per provider, not "Default"). */
export function labelError(list: readonly AccountLike[], kind: string, label: string, exceptId?: string): string | null {
  const l = label.trim();
  if (!l) return "Give the account a name.";
  if ([...l].length > 40) return "Use a name of at most 40 characters.";
  if (l.toLowerCase() === "default") return "\"Default\" is the sign in you already have. Pick another name.";
  if (list.some((a) => a.kind === kind && a.id !== exceptId && a.label.trim().toLowerCase() === l.toLowerCase()))
    return `You already have a ${providerName(kind)} account called "${l}".`;
  return null;
}

/** Words for a sign in state. */
export function signInWords(signedIn: boolean | null | undefined): string {
  return signedIn === true ? "Signed in" : signedIn === false ? "Not signed in" : "Sign in unknown";
}

/**
 * What to show for an account's email, small and muted next to its name. The address when the CLI reported one;
 * "Email not available" only under Show advanced detail and only for a signed in (or unknown) account; else nothing.
 */
export function emailWords(email: string | null | undefined, signedIn: boolean | null | undefined, advanced: boolean): string | null {
  const e = (email ?? "").trim();
  if (e) return e;
  return advanced && signedIn !== false ? "Email not available" : null;
}

/** The tooltip of an account row: `Claude · work · jane@example.com`, or just the name when no email is known. */
export function accountTitle(a: Pick<AccountLike, "kind" | "label">, email: string | null | undefined): string {
  const e = (email ?? "").trim();
  return e ? `${accountLabel(a)} · ${e}` : accountLabel(a);
}
