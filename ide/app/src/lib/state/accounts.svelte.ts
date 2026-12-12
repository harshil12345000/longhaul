// Provider accounts: several sign ins per CLI and one account per chat.
// The backend owns the list (settings `providers.accounts` plus each CLI's default login); this store caches it,
// remembers which account each chat and project uses, and fills `account_id` in on chat start.
// The browser build shows demo accounts from ./../ipc/mock/accounts.ts; the real app only shows real ones.
//
//   import { accounts } from "../state/accounts.svelte";
//   accounts.list                         every account, default logins first (reactive; loads on first read)
//   accounts.show                         true when there are 2 or more (the picker row and pill label appear)
//   accounts.get(id), accounts.label(id)  one account, `Claude · work`
//   accounts.current(tabKey, sessionId, cwd)   the account a chat runs on (id), for the picker
//   accounts.choose(tabKey, cwd, id)      pick the account for a chat that has not started yet
//   accounts.setProjectDefault(cwd, id), accounts.projectDefault(cwd)
//   accounts.email(id)                    the signed in email the CLI reported (memory only, never stored), or null
//   accounts.ensureEmails()               asks each account's CLI once per session (the picker uses it)
//   accounts.add(kind, label), rename(id, label), remove(id, confirm), refreshStatus(id), status[id]
//   accounts.continueChoices(id)          other accounts of the same provider, for "Continue on ..."
//   accounts.continueOn(chatId, toId, onEvent)  the same conversation on another account (backend copies the transcript)
//   accounts.forStart(tabKey, sessionId, cwd, own)  (async) the account id a chat start sends: always one id, the
//                                          chat's OWN pick first (it used to be the last pick in the project)
//   accounts.ensureStatus(id)             asks the CLI again when its answer is missing or older than 30 s

import { accounts as api, chat, chatAccountHooks, settings } from "../ipc/api";
import type { AccountStatus, ChatEvent, ChatInfo, ProviderAccount } from "../ipc/gen";
import { accountLabel, continueChoices, pickAccount, showAccounts, type AccountKind } from "./accounts.logic";
import { accountForStart, statusStale, withStatus } from "./accounts.gate.logic";

export type { AccountKind } from "./accounts.logic";
export { accountLabel, signInWords } from "./accounts.logic";

const SESSIONS_KEY = "longhaul.accounts.sessions";
const PROJECT_KEY = "longhaul.accounts.project";
const LAST_KEY = "longhaul.accounts.last";
const MAX_SESSIONS = 500;

function read<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : fallback;
  } catch {
    return fallback;
  }
}
function write(key: string, value: unknown): void {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* storage blocked: not remembered */
  }
}

class AccountStore {
  #list = $state.raw<ProviderAccount[]>([]);
  #loaded = false;
  #loading: Promise<void> | null = null;
  error = $state<string | null>(null);
  /** The CLI's own answer per account id (`account_status`). */
  status = $state<Record<string, AccountStatus>>({});
  /** Account chosen for a chat tab before it started (tab key to id). */
  #byTab = $state<Record<string, string>>({});
  /** When each account's status was last asked (ms). */
  #askedAt: Record<string, number> = {};
  #focusAskedAt = 0;
  /** Session id to the account it runs on, so a resume uses the same account (persisted). */
  #bySession = $state<Record<string, string>>(read(SESSIONS_KEY, {}));
  #byProject = $state<Record<string, string>>(read(PROJECT_KEY, {}));
  #last: string | null = read<string | null>(LAST_KEY, null);

  constructor() {
    chatAccountHooks.pick = (opts) => this.#pickForStart(opts.cwd, opts.resume_session);
    chatAccountHooks.started = (info, id) => this.#remember(info, id);
    settings.onChanged(() => void this.load()).catch(() => {});
    // Back from the browser sign in (or anything else): ask the CLIs again, at most every 10 s.
    if (typeof window !== "undefined")
      window.addEventListener("focus", () => {
        if (Date.now() - this.#focusAskedAt < 10_000) return;
        this.#focusAskedAt = Date.now();
        for (const a of this.#list) void this.refreshStatus(a.id);
      });
  }

  get list(): ProviderAccount[] {
    if (!this.#loaded && !this.#loading) void this.load();
    return this.#list;
  }

  /** True with 2 or more accounts: only then the picker gets its account row and the pill its label. */
  get show(): boolean {
    return showAccounts(this.list);
  }

  async load(): Promise<void> {
    if (this.#loading) return this.#loading;
    this.#loading = (async () => {
      try {
        // The list's sign in state is a quick check from when it was read; the CLI's own answers win.
        this.#list = withStatus(await api.list(), this.status);
        this.error = null;
        for (const a of this.#list) if (a.config_dir !== null) this.ensureStatus(a.id);
      } catch (e) {
        this.error = e instanceof Error ? e.message : String(e);
      } finally {
        this.#loaded = true;
        this.#loading = null;
      }
    })();
    return this.#loading;
  }

  get(id: string | null | undefined): ProviderAccount | null {
    return this.#list.find((a) => a.id === id) ?? null;
  }

  /** `Claude · work`, or `Claude · Default` for an unknown id. */
  label(id: string | null | undefined): string {
    const a = this.get(id);
    return a ? accountLabel(a) : "Claude · Default";
  }

  /** Only for a start that named no account (chat tabs always name one, see forStart): never another chat's pick. */
  #pickForStart(cwd: string, session: string | null): string | null {
    return accountForStart(this.#list, { session: session ? this.#bySession[session] : null, project: this.#byProject[cwd], last: this.#last }, !!session);
  }

  /** The account id a chat start sends: the chat's own pick (`own`, else its tab's choice), else its session's, else
   *  the project's or last one, else the default login. Waits for the list, so a start never falls back by accident. */
  async forStart(tabKey: string, sessionId: string | null, cwd: string, own: string | null = null): Promise<string> {
    if (!this.#loaded) await this.load();
    return accountForStart(
      this.#list,
      { own: own ?? this.#byTab[tabKey] ?? null, session: sessionId ? this.#bySession[sessionId] : null, project: this.#byProject[cwd], last: this.#last },
      !!sessionId,
    );
  }

  #remember(info: ChatInfo, id: string | null): void {
    if (!id) return;
    this.#last = id;
    write(LAST_KEY, id);
    if (info.session_id) {
      const next = { ...this.#bySession, [info.session_id]: id };
      const keys = Object.keys(next);
      for (const k of keys.slice(0, Math.max(0, keys.length - MAX_SESSIONS))) delete next[k];
      this.#bySession = next;
      write(SESSIONS_KEY, next);
    }
  }

  /** The account id a chat runs on: its own choice, else its session's, else the project's or last one, else the default login. */
  current(tabKey: string, sessionId: string | null, cwd: string): string {
    const own = this.#byTab[tabKey];
    if (own) return own;
    if (sessionId) return this.get(this.#bySession[sessionId]) ? this.#bySession[sessionId] : "claude-default";
    return pickAccount(this.#list, "claude", { project: this.#byProject[cwd], last: this.#last }) ?? "claude-default";
  }

  /** Picks the account for one chat tab that has not started yet (only that tab's start uses it). */
  choose(tabKey: string, _cwd: string, id: string): void {
    this.#byTab = { ...this.#byTab, [tabKey]: id };
  }

  projectDefault(cwd: string): string | null {
    return this.#byProject[cwd] ?? null;
  }
  setProjectDefault(cwd: string, id: string | null): void {
    const next = { ...this.#byProject };
    if (id) next[cwd] = id;
    else delete next[cwd];
    this.#byProject = next;
    write(PROJECT_KEY, next);
  }

  async add(kind: AccountKind, label: string): Promise<ProviderAccount> {
    const a = await api.add(kind, label);
    await this.load();
    return a;
  }
  async rename(id: string, label: string): Promise<void> {
    await api.rename(id, label);
    await this.load();
  }
  async remove(id: string, confirm: boolean): Promise<void> {
    await api.remove(id, confirm);
    await this.load();
  }

  async refreshStatus(id: string): Promise<AccountStatus | null> {
    try {
      this.#askedAt[id] = Date.now();
      const s = await api.status(id);
      this.status = { ...this.status, [id]: s };
      this.#list = withStatus(this.#list, { [id]: s });
      return s;
    } catch {
      return null;
    }
  }

  /** Asks the CLI about `id` when its answer is missing or older than 30 s. */
  ensureStatus(id: string): void {
    if (statusStale(this.#askedAt[id], Date.now(), 30_000)) void this.refreshStatus(id);
  }

  /** Signed in as far as known: the CLI's answer, else the quick check from the list. */
  signedIn(id: string): boolean | null {
    return this.status[id]?.signed_in ?? this.get(id)?.signed_in ?? null;
  }

  /** The signed in email the CLI reported for `id`: its latest status answer, else what the list carried. */
  email(id: string): string | null {
    return this.status[id]?.email ?? this.get(id)?.email ?? null;
  }

  #emailsAsked = false;
  /** Asks every account's CLI for its status once per session so the picker can show emails. Read only, local. */
  ensureEmails(): void {
    if (this.#emailsAsked || this.#list.length === 0) return;
    this.#emailsAsked = true;
    for (const a of this.#list) void this.refreshStatus(a.id);
  }

  continueChoices(current: string | null): ProviderAccount[] {
    return continueChoices(this.#list, current) as ProviderAccount[];
  }

  /** The same conversation on another account. Remembers the new session's account. */
  async continueOn(chatId: string, toId: string, onEvent: (e: ChatEvent) => void): Promise<ChatInfo> {
    const info = await chat.continueOn(chatId, toId, onEvent);
    this.#remember(info, toId);
    return info;
  }
}

export const accounts = new AccountStore();
