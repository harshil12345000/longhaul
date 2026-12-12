// Typed wrappers for every backend command. The names and arguments here are the contract with the Rust
// side (see ide/CONTRACT.md). Rust parameters are snake_case, JS arguments are camelCase (Tauri converts).
// Types come from ./gen, generated from Rust by ts-rs. Never edit ./gen by hand.

import { call, channel, on } from "./index";
import type {
  AppInfo, BrowserAction, BrowserNav, Bounds, ChatEvent, ChatInfo, ChatStartOpts, FileContent, FsEntry,
  FsEvent, GitCommit, GitStatus, ImageAttachment, KernelInfo, PermissionDecision, ProviderInfo,
  SearchHit, SessionInfo, Settings, TermExit, TermInfo, TermOpts,
  GhInfo, PrStatus, Library, NotificationTarget, ProviderTestResult, ProviderTestSpec, RewindResult, WebhookTestResult,
  AccountStatus, AccountUsage, ProviderAccount,
  ChatHit,
  ForkOpts, ForkResult,
} from "./gen";
import type {
  Command, KernelEvent, QuotaSample, Record as LedgerRecord, RunId, RunSummary, RunView,
} from "./gen";
import type { RunDigest } from "./gen";
import type { ChatMark, TrashedChat } from "./gen";
import type { CheckTest } from "./gen";
import type { ChatContextOpts } from "../../views/chat/vitals/ondemand.logic";
import type { MemoryFact, MemoryNew, MemoryPatch, StyleBrief, StyleState } from "./gen";

export type DeepPartial<T> = { [K in keyof T]?: T[K] extends object ? DeepPartial<T[K]> : T[K] };

/**
 * Fills in `account_id` when a caller starts a chat without one (set by `state/accounts.svelte.ts`: the chat's
 * remembered account, else the project's default, else the last one used), and hears which account a new chat
 * got so a later resume uses the same one. Null hooks: the CLI's default login.
 */
export const chatAccountHooks: {
  pick: ((opts: ChatStartOpts) => string | null) | null;
  started: ((info: ChatInfo, accountId: string | null) => void) | null;
} = { pick: null, started: null };

export const chat = {
  /** Starts one long lived Claude Code process. Events stream to `onEvent` until the chat closes. */
  /** `browserChat`: the chat's key when its "Let Claude use this browser" switch is on (the backend then adds
   *  its local browser MCP server; the token never passes through here). */
  /** `context`: Smart startup, MCP servers added to this chat, Load everything (`chat::ondemand`). */
  start: async (opts: ChatStartOpts, onEvent: (e: ChatEvent) => void, browserChat: string | null = null, context: ChatContextOpts | null = null) => {
    const account_id = opts.account_id ?? chatAccountHooks.pick?.(opts) ?? null;
    // The project's Style brief goes with every chat (the backend appends it to the system prompt, bounded).
    const style_brief = opts.style_brief !== undefined ? opts.style_brief : await style.briefText(opts.cwd);
    const info = await call<ChatInfo>("chat_start", { opts: { ...opts, account_id, style_brief }, onEvent: channel(onEvent), browserChat, context });
    chatAccountHooks.started?.(info, account_id);
    return info;
  },
  /** "Continue on <account>": the same conversation on another account of the same provider (the transcript is
   *  copied, then resumed). The original chat stays as it is; events of the new chat go to `onEvent`. */
  continueOn: (chatId: string, accountId: string, onEvent: (e: ChatEvent) => void) =>
    call<ChatInfo>("chat_continue_on", { chatId, accountId, onEvent: channel(onEvent) }),
  send: (chatId: string, text: string, images: ImageAttachment[] = []) =>
    call<void>("chat_send", { chatId, text, images }),
  interrupt: (chatId: string) => call<void>("chat_interrupt", { chatId }),
  permission: (chatId: string, requestId: string, decision: PermissionDecision) =>
    call<void>("chat_permission", { chatId, requestId, decision }),
  close: (chatId: string) => call<void>("chat_close", { chatId }),
  /** Past sessions from the Claude Code transcript folder, newest first. */
  sessions: (cwd?: string, accountId?: string | null) => call<SessionInfo[]>("chat_sessions", { cwd: cwd ?? null, accountId: accountId ?? null }),
  /** Replays a past session as events so the view can render it. `accountId`: the account folder it lives in. */
  history: (sessionId: string, accountId?: string | null) => call<ChatEvent[]>("chat_history", { sessionId, accountId: accountId ?? null }),
  /** Puts the files back to how they were before a turn. `confirm: false` only lists what would change. */
  rewindFiles: (chatId: string, turnId: string, confirm: boolean) =>
    call<RewindResult>("chat_rewind_files", { chatId, turnId, confirm }),
  /** "Rewind conversation to here" / "Fork from here": a NEW session holding the conversation up to a message,
   *  opened as a new chat (the original is never changed). `rewind_turn` also puts the files back. */
  fork: (opts: ForkOpts, onEvent: (e: ChatEvent) => void) =>
    call<ForkResult>("chat_fork", { opts, onEvent: channel(onEvent) }),
  /** Undo of a fork made just now: closes it and deletes its file while nobody wrote to it (true when deleted). */
  forkUndo: (chatId: string) => call<boolean>("chat_fork_undo", { chatId }),
  /** Past chats of every Claude account whose title, first prompt, text or project matches. Read only, newest
   *  first inside each kind of match, at most `limit` (the backend caps it at 50 and spends at most 1.5 s). */
  search: (query: string, limit = 20) => call<ChatHit[]>("chat_search", { query, limit }),
};

/** Chat management: titles, pins and archive flags live in Longhaul's own file (Claude's transcript is never
 *  edited); delete MOVES the transcript to Longhaul's trash for 7 days, restore puts it back. */
export const chatManage = {
  marks: () => call<ChatMark[]>("chat_marks"),
  /** `title` null or empty: back to the chat's own title. */
  rename: (sessionId: string, title: string | null) => call<ChatMark>("chat_rename", { sessionId, title }),
  pin: (sessionId: string, pinned: boolean) => call<ChatMark>("chat_pin", { sessionId, pinned }),
  archive: (sessionId: string, archived: boolean) => call<ChatMark>("chat_archive", { sessionId, archived }),
  /** Read and unread: the flag lives in the same marks file. */
  setUnread: (sessionId: string, unread: boolean) => call<ChatMark>("chat_set_unread", { sessionId, unread }),
  /** "Mark all as read": one write; returns the marks that changed. */
  readAll: (sessionIds: string[]) => call<ChatMark[]>("chat_read_all", { sessionIds }),
  /** Refused while the chat runs. `accountId` null: the default login. */
  remove: (sessionId: string, accountId: string | null, title: string) => call<TrashedChat>("chat_delete", { sessionId, accountId, title }),
  restore: (trashId: string) => call<TrashedChat>("chat_restore", { trashId }),
  trash: () => call<TrashedChat[]>("chat_trash_list"),
  /** Purges items deleted more than 7 days ago; returns how many. */
  purgeOld: () => call<number>("chat_trash_purge_old"),
  /** The saved transcript file, for "Reveal transcript" (`system.reveal`). */
  transcriptPath: (sessionId: string, accountId: string | null) => call<string>("chat_transcript_path", { sessionId, accountId }),
};

export const term = {
  open: (opts: TermOpts, onData: (bytes: ArrayBuffer | Uint8Array | number[]) => void, onExit: (e: TermExit) => void) =>
    call<TermInfo>("term_open", { opts, onData: channel(onData), onExit: channel(onExit) }),
  write: (termId: string, data: string) => call<void>("term_write", { termId, data }),
  resize: (termId: string, cols: number, rows: number) => call<void>("term_resize", { termId, cols, rows }),
  /** Flow control: tell Rust how many bytes xterm has consumed. */
  ack: (termId: string, bytes: number) => call<void>("term_ack", { termId, bytes }),
  close: (termId: string) => call<void>("term_close", { termId }),
};

export const browser = {
  open: (label: string, url: string, bounds: Bounds) => call<void>("browser_open", { label, url, bounds }),
  setBounds: (label: string, bounds: Bounds) => call<void>("browser_set_bounds", { label, bounds }),
  navigate: (label: string, url: string) => call<void>("browser_navigate", { label, url }),
  action: (label: string, action: BrowserAction) => call<void>("browser_action", { label, action }),
  /** Hide while a menu, modal or the command palette is open: a native child webview draws above the DOM. */
  show: (label: string, visible: boolean) => call<void>("browser_show", { label, visible }),
  /** Run JavaScript in the page. Used by the Taste Lab to inject CSS variable overrides. */
  eval: (label: string, js: string) => call<void>("browser_eval", { label, js }),
  close: (label: string) => call<void>("browser_close", { label }),
  onNav: (handler: (n: BrowserNav) => void) => on<BrowserNav>("browser://nav", handler),
  // Claude uses the pane (per chat switch, ask first for new sites) and quoting from the page.
  /** The chat's "Let Claude use this browser" switch. Returns whether Claude may drive the pane now. */
  agentSet: (chatKey: string, label: string, on: boolean) => call<boolean>("browser_agent_set", { chatKey, label, on }),
  /** The answer to "Claude wants to open <site>". */
  agentAnswer: (id: string, answer: AgentAnswer) => call<boolean>("browser_agent_answer", { id, answer }),
  onAgentAsk: (handler: (a: AgentAsk) => void) => on<AgentAsk>("browser://agent-ask", handler),
  onAgentActivity: (handler: (a: AgentActivity) => void) => on<AgentActivity>("browser://agent-activity", handler),
  /** A fixed page operation: the element picker (`pick_start`, `pick_poll`, `pick_stop`), `viewport`, `rect`. */
  page: <T = unknown>(label: string, op: "pick_start" | "pick_poll" | "pick_stop" | "viewport" | "rect", args: unknown = null) =>
    call<T>("browser_page", { label, op, args }),
  /** A PNG (base64) of the pane, or of `clip` (CSS pixels), at most `maxWidth` wide. */
  capture: (label: string, clip: PageClip | null = null, maxWidth: number | null = null) =>
    call<string>("browser_capture", { label, clip, maxWidth }),
};

/** Browser agent types (mirror the Rust `browser::agent::AskAnswer`, `browser::native::{AgentAsk, AgentActivity}`,
 *  `browser::page::Clip`; ts-rs writes them to ./gen on the next type generation). */
export type AgentAnswer = "once" | "chat" | "deny";
export interface AgentAsk { id: string; chat_key: string; site: string; url: string }
export interface AgentActivity { chat_key: string; tool: string }
export interface PageClip { x: number; y: number; width: number; height: number }

export const fs = {
  list: (path: string) => call<FsEntry[]>("fs_list", { path }),
  read: (path: string) => call<FileContent>("fs_read", { path }),
  write: (path: string, text: string) => call<void>("fs_write", { path, text }),
  search: (root: string, query: string, regex = false, caseSensitive = false) =>
    call<SearchHit[]>("fs_search", { root, query, regex, caseSensitive }),
  watch: (root: string, onEvent: (e: FsEvent) => void) =>
    call<string>("fs_watch", { root, onEvent: channel(onEvent) }),
  unwatch: (watchId: string) => call<void>("fs_unwatch", { watchId }),
};

export const git = {
  status: (cwd: string) => call<GitStatus>("git_status", { cwd }),
  diff: (cwd: string, path?: string, staged = false) => call<string>("git_diff", { cwd, path: path ?? null, staged }),
  log: (cwd: string, limit = 50) => call<GitCommit[]>("git_log", { cwd, limit }),
  branches: (cwd: string) => call<string[]>("git_branches", { cwd }),
  /** Always by file name. There is no "stage all". */
  stage: (cwd: string, paths: string[]) => call<void>("git_stage", { cwd, paths }),
  unstage: (cwd: string, paths: string[]) => call<void>("git_unstage", { cwd, paths }),
  commit: (cwd: string, message: string, paths: string[]) => call<string>("git_commit", { cwd, message, paths }),
  /** End of job. No force, refuses main and master. */
  pushBranch: (cwd: string, branch: string) => call<void>("git_push_branch", { cwd, branch }),
  ghDetect: () => call<GhInfo>("gh_detect"),
  /** Opens a pull request with the gh tool and returns its link. */
  prCreate: (cwd: string, branch: string, title: string, body: string) =>
    call<string>("git_pr_create", { cwd, branch, title, body }),
  /** The branch's pull request and its checks and review, or null when it has none. Read only, never merges. */
  prStatus: (cwd: string, branch: string) => call<PrStatus | null>("git_pr_status", { cwd, branch }),
  /** Local longhaul/ branches only, never the checked out one. */
  branchDelete: (cwd: string, branch: string) => call<void>("git_branch_delete", { cwd, branch }),
};

export const settings = {
  get: () => call<Settings>("settings_get"),
  set: (patch: DeepPartial<Settings>) => call<Settings>("settings_set", { patch }),
  reset: () => call<Settings>("settings_reset"),
  onChanged: (handler: (s: Settings) => void) => on<Settings>("settings://changed", handler),
};

export const system = {
  appInfo: () => call<AppInfo>("app_info"),
  providers: () => call<ProviderInfo[]>("providers_detect"),
  keepAwake: (on: boolean) => call<void>("keep_awake_set", { on }),
  openExternal: (url: string) => call<void>("open_external", { url }),
  reveal: (path: string) => call<void>("reveal_path", { path }),
  pickFolder: () => call<string | null>("pick_folder"),
  notify: (title: string, body: string, target?: NotificationTarget) =>
    call<void>("notify", { title, body, target: target ?? null }),
  /** Sends one tiny prompt through a provider to see that it answers. No keys are stored or echoed. */
  testProvider: (spec: ProviderTestSpec) => call<ProviderTestResult>("provider_test", { spec }),
  webhookTest: (url: string) => call<WebhookTestResult>("notify_webhook_test", { url }),
};

/** Provider accounts: several sign ins per CLI (Claude work, Claude personal, ...). The app never sees a password
 *  or token; signing in happens in a terminal with the CLI's own login. */
export const accounts = {
  /** Each CLI's default login first, then the added accounts. `signed_in` is a quick check; `status` asks the CLI. */
  list: () => call<ProviderAccount[]>("accounts_list"),
  add: (kind: "claude" | "codex", label: string) => call<ProviderAccount>("account_add", { kind, label }),
  rename: (id: string, label: string) => call<ProviderAccount>("account_rename", { id, label }),
  /** `confirm: true` also deletes the account's own folder (never the default login, never anything else). */
  remove: (id: string, confirm: boolean) => call<void>("account_remove", { id, confirm }),
  status: (id: string) => call<AccountStatus>("account_status", { id }),
  /** Opens a terminal running the CLI's login for this account. Output arrives on `onData` as raw bytes. */
  login: (id: string, cols: number, rows: number, onData: (bytes: ArrayBuffer | Uint8Array | number[]) => void, onExit: (e: TermExit) => void) =>
    call<TermInfo>("account_login", { args: { id, cols, rows }, onData: channel(onData), onExit: channel(onExit) }),
  /** Usage limit samples per account, from the chats running on them. */
  usage: () => call<AccountUsage[]>("accounts_usage"),
};

export const library = {
  /** Skills, plugins, connectors and agents the project can use. Read only, cached per project. */
  list: (cwd: string | null, refresh = false) => call<Library>("library_list", { cwd, refresh }),
};

export const kernel = {
  open: (repoPath: string) => call<KernelInfo>("kernel_open", { repoPath }),
  /** Live records, projections and provider state. One subscription for the whole app. */
  subscribe: (onEvent: (e: KernelEvent) => void) => call<void>("kernel_subscribe", { onEvent: channel(onEvent) }),
  command: (cmd: Command) => call<void>("kernel_command", { cmd }),
  runs: () => call<RunSummary[]>("kernel_runs"),
  view: (run: RunId) => call<RunView>("kernel_view", { run }),
  records: (run: RunId, fromSeq: number, limit: number) => call<LedgerRecord[]>("kernel_records", { run, fromSeq, limit }),
  /** The morning digest: per task proof (red on base with its output, the landing commit and its passing output),
   *  actuals with the cost (null = not reported), checkpoints, the Why list and the Safety card's claims. */
  digest: (run: RunId) => call<RunDigest>("kernel_digest", { run }),
  /** The newest run started from this chat (`create_run` with `origin_chat`), or null: a reopened chat finds its job. */
  chatRun: (chat: string) => call<RunId | null>("kernel_chat_run", { chat }),
  /** "Test checks" on a planner's pending plan: each check runs on the base commit (red, twice the same, pins hashed)
   *  without starting work. One verdict per check: fails_now, already_passes or broken (also in `RunView.pending_plan`).
   *  Approval needs every command check tested red or waived. Show the commands (pending_plan.checks) before calling. */
  testChecks: (run: RunId) => call<CheckTest[]>("kernel_test_checks", { run }),
  /** Approve without testing this check (`waived`), or take that back. Approval still runs it before admitting it. */
  waiveCheck: (run: RunId, key: string, waived: boolean) => call<void>("kernel_waive_check", { run, key, waived }),
  /** Observed quota samples per provider, newest per window. */
  usage: () => call<QuotaSample[]>("usage_get"),
  /** Replay mode: `source` is "demo" or a path to a ledger file. The view then behaves like a live run. */
  replayOpen: (source: string) => call<RunId>("replay_open", { source }),
  replaySeek: (run: RunId, seq: number) => call<void>("replay_seek", { run, seq }),
  replayPlay: (run: RunId, speed: number) => call<void>("replay_play", { run, speed }),
  replayPause: (run: RunId) => call<void>("replay_pause", { run }),
};

/** Style per project, stored in the app data folder (scopes: project, personal, component). */
export const style = {
  get: (project: string) => call<StyleState>("style_get", { project }),
  set: (project: string, doc: StyleState) => call<void>("style_set", { project, doc }),
  /** Exactly the text a chat of this project gets (at most 1200 characters; Guesses only when asked). */
  brief: (project: string, includeGuesses = false) => call<StyleBrief>("style_brief", { project, includeGuesses }),
  /** The brief text for a new chat, or null when there is none or it cannot be read (a chat never waits on it). */
  briefText: async (project: string): Promise<string | null> => {
    if (!project?.trim()) return null;
    try {
      const b = await style.brief(project);
      return b.text.trim() ? b.text : null;
    } catch {
      return null;
    }
  },
};

/** Project memory: facts in SQLite per project, plus the project's own memory files (read only). */
export const memory = {
  list: (project: string) => call<MemoryFact[]>("memory_list", { project }),
  search: (project: string, query: string) => call<MemoryFact[]>("memory_search", { project, query }),
  /** Yours is confirmed; with `chat_id` or `file` it is a proposal that waits for the owner's OK. */
  add: (project: string, fact: MemoryNew) => call<MemoryFact>("memory_add", { project, fact }),
  update: (project: string, id: string, patch: MemoryPatch) => call<MemoryFact>("memory_update", { project, id, patch }),
  remove: (project: string, id: string) => call<void>("memory_remove", { project, id }),
  /** Keep a proposal, or say you have seen a changed memory file. */
  confirm: (project: string, id: string) => call<MemoryFact>("memory_confirm", { project, id }),
};
