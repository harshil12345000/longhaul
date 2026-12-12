// Chat view state: open chats (tabs), past sessions, drafts and the per frame event flush.
// Backend events land in a plain buffer and are folded into the transcript once per animation frame by the pure
// reducer in chat.logic.ts, so a fast stream costs one state change per frame, not one per token.
import { chat, fs, kernel, system } from "../../lib/ipc/api";
import { call } from "../../lib/ipc/index";
import type { CardVerdict, ChatEvent, ImageAttachment, ReviewCard, RunDigest, RunView, SessionInfo } from "../../lib/ipc/gen";
import { app } from "../../lib/state/app.svelte";
import { jobs, type Job } from "../../lib/state/jobs.svelte";
import { prefs } from "../../lib/state/prefs.svelte";
import { accounts } from "../../lib/state/accounts.svelte";
import { isNotSignedInError } from "../../lib/state/accounts.gate.logic";
import { browserAgent } from "../../lib/state/browserAgent.svelte";
import { effectivePermission, toggleLongHorizon, jobContext, jobGoal, justDoIt as justDoItLogic, planOfTurnStrict, type Steer } from "./lh.logic";
import { testChecks } from "./lh.kernel";
import { checkpointOf, forkItems, forkPoint, forkToast, type ForkMode } from "./fork.logic";
import { planOpenChat, needsFolderCheck, type OpenDetail } from "./openChat.logic";
import { projects, projectId, type Project } from "../../lib/state/projects.svelte";
import { toast } from "../../lib/ui";
import { clampEffort } from "../../lib/ui/models";
import { devServers, openInBrowser } from "../browser/nav.svelte";
import { newPreviews, previewLabel, turnPreviews } from "./output.logic";
import { viewById } from "../../lib/shell/registry";
import {
  toLibraryItems, chatFailed, decidePermission, initialChat, interruptRequested, isDevServer, moveItem, parseSlash, reduce, reduceAll, titleFrom, userSent,
  type ChatState, type Decision, type LibraryItem,
} from "./chat.logic";
// Smart startup (MCP servers and skills load when needed or called).
import { ondemand } from "./vitals/ondemand.svelte";
import { slashLib } from "./slash.svelte";
import { shownWithSkills, toolsInventory, type StartupMode } from "./vitals/ondemand.logic";

export interface Attachment { id: string; name: string; media_type: string; data: string; url: string }
export interface Queued { text: string; images: Attachment[]; steer?: boolean }
/** "job": the Job tab (the RightPanel mounts views/job/JobPanel.svelte when the chat has a job). */
export type PanelTab = "job" | "changes" | "preview" | "terminal" | "files" | "team";
export interface PanelState { open: boolean; width: number; tab: PanelTab; closedByUser: boolean; focusTask: string | null }
/** Tools that only read: "Auto approve safe tools" allows these without asking. */
const SAFE_TOOLS = new Set(["Read", "Grep", "Glob", "LS", "NotebookRead", "WebSearch", "TodoWrite"]);
const PANEL_KEY = "longhaul.chat.panel";

export const MODEL_ITEMS = [
  { value: "opus", label: "Opus", hint: "Most capable, uses quota fastest" },
  { value: "sonnet", label: "Sonnet", hint: "Balanced, the usual choice" },
  { value: "haiku", label: "Haiku", hint: "Fastest, lightest on quota" },
  { value: "fable", label: "Fable", hint: "Strongest judgment, slowest" },
];
export const EFFORT_ITEMS = [
  { value: "low", label: "Low", hint: "Fewest tokens" },
  { value: "medium", label: "Medium", hint: "Default cost" },
  { value: "high", label: "High", hint: "More tokens" },
  { value: "xhigh", label: "Extra high", hint: "Many more tokens" },
  { value: "max", label: "Max", hint: "Most tokens, slowest" },
];
export const PERMISSION_ITEMS = [
  { value: "default", label: "Ask first", hint: "Asks before edits and commands" },
  { value: "acceptEdits", label: "Accept edits", hint: "Edits files, asks before commands" },
  { value: "plan", label: "Plan only", hint: "Reads and plans, changes nothing" },
  { value: "auto", label: "Auto", hint: "Decides for itself what is safe" },
];

const DRAFTS_KEY = "longhaul.chat.drafts";
/** Long-horizon on or off, and the course corrections sent, per chat (session id, else tab key). */
const LH_KEY = "longhaul.chat.longHorizon";
const STEERS_KEY = "longhaul.chat.steers";
const TABS_KEY = "longhaul.chat.tabs";
/** The effort chosen in each chat, and the previews the person closed in each chat (per session id, else tab key). */
const EFFORT_KEY = "longhaul.chat.effort";
const PREVIEW_KEY = "longhaul.chat.previewClosed";
let tabSeq = 0;

function readJson<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : fallback;
  } catch {
    return fallback;
  }
}
function writeJson(key: string, value: unknown): void {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* storage blocked: not remembered */
  }
}

const valid = (items: { value: string }[], v: string | undefined, d: string) => (v && items.some((i) => i.value === v) ? v : d);

export class ChatTab {
  readonly key = `chat-${++tabSeq}`;
  title = $state("New chat");
  state = $state.raw<ChatState>(initialChat());
  draft = $state("");
  attachments = $state.raw<Attachment[]>([]);
  queue = $state.raw<Queued[]>([]);
  model = $state("sonnet");
  #effort = $state("medium");
  /** The effort level (the CLI's own: low, medium, high, xhigh, max), remembered per chat. */
  get effort(): string {
    return this.#effort;
  }
  set effort(v: string) {
    this.#effort = v;
    const all = readJson<Record<string, string>>(EFFORT_KEY, {});
    all[this.chatKey] = v;
    writeJson(EFFORT_KEY, all);
  }
  permission = $state("default");
  /** "Let Longhaul choose" in the model picker. */
  auto = $state(false);
  /** History is loading. */
  loading = $state(false);
  loadError = $state<string | null>(null);
  /** Session to resume when the process starts. */
  resumeId: string | null = null;
  /** The provider account this chat's session lives on, when it is not the usual pick (a search hit on another
   *  account, a fork). Passed to chat_start and chat_history. */
  accountId: string | null = null;
  /** The account the running (or last) process really started on, as `chat_start` reported it. The pill
   *  shows this once the chat started, never just the picker's selection. */
  runAccount = $state<string | null>(null);
  /** The checkpoint (turn id) each of your messages got when it was sent, by row key (Rewind files, Rewind with
   *  files). Rows of a restored history have none. */
  checkpoints = $state.raw<Record<string, string>>({});
  chatId: string | null = null;
  /** The options the running process started with (`model|effort|mode|slim`). Reactive, so "applies on the next
   *  message" notes update at once. */
  private startedWith = $state("");
  private starting: Promise<void> | null = null;
  private buffer: ChatEvent[] = [];
  private frame = 0;

  /** The project folder this chat runs in. */
  readonly cwd: string;
  /** A turn ended while another chat was showing. */
  unread = $state(false);
  // Session switches (the session card).
  keepAwake = $state(false);
  notify = $state(false);
  autoApprove = $state(false);
  /** Slim startup for this chat: null follows Settings, true or false overrides it. Applies on the next start. */
  slimOverride = $state<boolean | null>(null);
  get slim(): boolean {
    return this.slimOverride ?? app.settings?.providers.slim_startup ?? false;
  }
  /** The running process was started with the other Slim startup choice: the change applies on the next message. */
  get slimPending(): boolean {
    const started = this.startedWith;
    const want = this.slim ? "|slim" : "|full";
    return !!started && !!this.chatId && !started.endsWith(want);
  }
  /** How this chat starts: Slim, Smart (the default) or everything. */
  get startup(): StartupMode {
    return ondemand.mode(this.key, this.slim, app.settings?.providers.smart_startup ?? true);
  }
  /** The running process started with other startup choices (a server added, Load everything): they apply on the
   *  next message. */
  get startupPending(): boolean {
    const started = this.startedWith;
    const sig = `|${ondemand.sig(this.key, this.startup)}|`;
    return !!started && !!this.chatId && !started.includes(sig);
  }
  /** The model or effort picked since the process started: it applies on the next message. Null when none. */
  get pendingPick(): { model: string; effort: string } | null {
    // Read the reactive fields first: `chatId` is a plain field, so returning before them would leave a derived
    // value with nothing to track.
    const started = this.startedWith;
    const now = { model: this.model, effort: String(this.effort) };
    if (!started || !this.chatId) return null;
    const [model, effort] = started.split("|");
    return model !== now.model || effort !== now.effort ? now : null;
  }
  /** Rows the person chose to trim from future turns, and rows they chose to keep. */
  trimmed = $state.raw<Set<string>>(new Set());
  kept = $state.raw<Set<string>>(new Set());
  dismissed = $state.raw<Set<string>>(new Set());
  /** The right panel of this chat: closed by default, width and last tab remembered. */
  panel = $state<PanelState>({ open: false, width: 420, tab: "changes", closedByUser: false, focusTask: null });
  /** Long-horizon: plan first, checks every step, keeps working after you leave. On for every new chat by default. */
  longHorizon = $state(prefs.longHorizonDefault);
  /** Course corrections sent to this chat's job (shown as cards). */
  steers = $state.raw<Steer[]>([]);
  /** When each row first appeared, so job cards interleave by time. Rows of a restored history have none. */
  itemAt = $state.raw<Record<string, number>>({});
  /** The Plan turn the job came from and when its plan card sits in the transcript. */
  planAnchor = $state.raw<{ turnKey: string; at: number } | null>(null);
  /** A job action in flight (the buttons show it). */
  lhBusy = $state<"" | "prepare" | "test" | "approve" | "discard" | "pause" | "steer" | "rewind">("");
  /** Runs whose checks the person asked to test (rows show "Running on your current code" until results land). */
  testing = $state.raw<Record<string, boolean>>({});
  /** Checks the person waived with "Run anyway". */
  waived = $state.raw<Set<string>>(new Set());
  /** "I'll be away": one of the signs that a checked job is the better offer. */
  away = $state(false);
  private beforePlan = "default";
  /** A dev server the agent started, offered in the Preview tab. */
  devServer = $state<string | null>(null);
  /** Web output this chat opened in the Preview tab (the transcript's cards say so). */
  previewOpened = $state.raw<Set<string>>(new Set());
  /** The page the Preview tab was last opened on by the chat. */
  previewUrl = $state<string | null>(null);
  private store: ChatStore;

  constructor(store: ChatStore, cwd: string) {
    this.store = store;
    this.cwd = cwd;
    const p = app.settings?.providers;
    this.model = valid(MODEL_ITEMS, p?.default_chat_model, "sonnet");
    this.#effort = valid(EFFORT_ITEMS, p?.default_effort, "medium");
    this.permission = valid(PERMISSION_ITEMS, p?.default_permission_mode, "default");
    // Long-horizon on (the default for new chats) means Auto.
    if (this.longHorizon) this.permission = "auto";
  }

  get sessionId(): string | null {
    return this.state.sessionId ?? this.resumeId;
  }
  get empty(): boolean {
    return this.state.items.length === 0 && !this.loading;
  }
  /** The key the jobs store links this chat by: its session id, else the tab key. */
  get chatKey(): string {
    return this.sessionId ?? this.key;
  }
  /** The job started from this chat (the jobs store holds the link and every number). */
  get job(): Job | null {
    return jobs.jobForChat(this.sessionId) ?? jobs.jobForChat(this.key);
  }
  /** The job is spending: it is the only writer, the chat is read only. */
  get jobLive(): boolean {
    return !!this.job?.live;
  }
  /** The mode the chat's own Claude runs in. */
  get effectivePermission(): string {
    return effectivePermission({ longHorizon: this.longHorizon, jobLive: this.jobLive, permission: this.permission });
  }

  /** Called by the backend channel. Never touches state directly: buffers and flushes once per frame. */
  receive = (e: ChatEvent) => {
    this.buffer.push(e);
    if (this.frame) return;
    const run = () => this.flush();
    this.frame = typeof document !== "undefined" && document.hidden ? window.setTimeout(run, 100) : requestAnimationFrame(run);
  };

  private flush(): void {
    this.frame = 0;
    const events = this.buffer;
    this.buffer = [];
    if (!events.length) return;
    const wasRunning = this.state.running;
    const before = this.state.items.length;
    const hadSession = this.state.sessionId;
    const t = Date.now();
    this.state = reduceAll(this.state, events, t);
    for (const e of events) if (e.type === "started") ondemand.learn(e.tools);
    this.stamp(before, t);
    if (!hadSession && this.state.sessionId) this.gotSession(this.state.sessionId);
    this.afterEvents(events);
    this.store.tick();
    if (this.state.sessionId) this.store.persistTabs(this.cwd);
    if (wasRunning && !this.state.running) {
      if (this.store.activeKey !== this.key || app.activeView !== "chat") this.unread = true;
      this.store.refreshSessions(this.cwd);
      if (this.keepAwake) system.keepAwake(false).catch(() => {});
      if (this.notify && (document.hidden || this.store.activeKey !== this.key)) {
        system.notify(this.state.pending ? "Claude needs you" : "Claude finished", this.title).catch(() => {});
      }
      const next = this.queue[0];
      if (next) {
        this.queue = this.queue.slice(1);
        void this.send(next.text, next.images);
      }
    }
  }

  /** Side effects of new events: auto approve safe tools, open the right panel on real work. */
  private afterEvents(events: ChatEvent[]): void {
    for (const e of events) {
      if (e.type === "raw" && e.json.includes("checkpoint")) {
        const cp = checkpointOf(this.state.items, e.json);
        if (cp) this.checkpoints = { ...this.checkpoints, [cp.userKey]: cp.turnId };
      }
      if (e.type === "permission_request" && this.autoApprove && SAFE_TOOLS.has(e.tool_name)) void this.answer(e.request_id, "allowed");
      if (e.type === "tool_use_done") {
        const cmd = e.input && typeof e.input === "object" && "command" in e.input ? String((e.input as { command: unknown }).command) : "";
        if (e.name === "Bash" && isDevServer(cmd)) {
          this.devServer = cmd;
          this.openPanel("preview", true);
        } else if (e.name === "Bash" || e.name === "PowerShell") this.openPanel("terminal", true);
        else if (e.name === "Edit" || e.name === "Write" || e.name === "MultiEdit" || e.name === "NotebookEdit") this.openPanel("changes", true);
      }
    }
    // Web output of the turn (a localhost address, a dev server's ready line, a new HTML file): opened once per
    // URL per chat in the Preview tab, unless the person closed that preview before.
    if (events.some((e) => e.type === "message_done" || e.type === "tool_result" || e.type === "tool_use_done" || e.type === "turn_result")) {
      // A local server opens at once; a new HTML file only when the turn ends without one.
      const found = turnPreviews(this.state.items, this.cwd);
      const fresh = newPreviews(found, this.previewOpened, this.closedPreviews());
      const web = fresh.filter((u) => /^https?:/i.test(u));
      const ended = events.some((e) => e.type === "turn_result");
      const pick = web[web.length - 1] ?? (ended && !found.some((u) => /^https?:/i.test(u)) ? fresh[fresh.length - 1] : undefined);
      if (pick) this.showPreview(pick, true);
    }
  }

  private closedPreviews(): string[] {
    return readJson<Record<string, string[]>>(PREVIEW_KEY, {})[this.chatKey] ?? [];
  }

  /** Opens a page in this chat's Preview tab. `auto`: the chat found it (a toast says so, with a way to close it).
   *  Never takes focus from the composer. */
  showPreview(url: string, auto = false): void {
    const focused = typeof document !== "undefined" ? document.activeElement : null;
    this.previewOpened = new Set([...this.previewOpened, url]);
    this.previewUrl = url;
    if (/^https?:/i.test(url)) devServers.add(this.key, url);
    openInBrowser(url, this.key);
    this.panel = { ...this.panel, open: true, tab: "preview", closedByUser: false };
    this.savePanel();
    if (focused instanceof HTMLElement && focused.dataset.testid === "composer-input") {
      for (const ms of [0, 120, 500]) setTimeout(() => { if (document.activeElement !== focused) focused.focus({ preventScroll: true }); }, ms);
    }
    if (auto) {
      toast({
        title: `Opened a preview of ${previewLabel(url)}`,
        description: "It is in the panel on the right.",
        action: { label: "Close it", run: () => this.closePreview(url) },
      });
    }
  }

  /** The person closed a preview: the panel closes and that URL does not open by itself again in this chat. */
  closePreview(url: string): void {
    const all = readJson<Record<string, string[]>>(PREVIEW_KEY, {});
    all[this.chatKey] = [...new Set([...(all[this.chatKey] ?? []), url])].slice(-50);
    writeJson(PREVIEW_KEY, all);
    if (this.panel.open && this.panel.tab === "preview") this.panel = { ...this.panel, open: false, closedByUser: true };
  }

  private stamp(from: number, t: number): void {
    const fresh = this.state.items.slice(from).filter((i) => !(i.key in this.itemAt));
    if (fresh.length) this.itemAt = { ...this.itemAt, ...Object.fromEntries(fresh.map((i) => [i.key, t])) };
  }

  /** A new chat got its session id: move its job link and Long-horizon state to it, so a restart finds them. */
  private gotSession(sid: string): void {
    jobs.rekeyChat(this.key, sid);
    const lh = readJson<Record<string, boolean>>(LH_KEY, {});
    lh[sid] = this.longHorizon;
    delete lh[this.key];
    writeJson(LH_KEY, lh);
    if (this.steers.length) this.saveSteers();
    const eff = readJson<Record<string, string>>(EFFORT_KEY, {});
    if (eff[this.key]) {
      eff[sid] = eff[this.key];
      delete eff[this.key];
      writeJson(EFFORT_KEY, eff);
    }
  }

  /** Turns Long-horizon on or off for this chat. Never starts anything. The choice becomes the default for new chats. */
  setLongHorizon(on: boolean, remember = true): void {
    if (this.jobLive && !on) return;
    // One way: on switches the mode to Auto; off keeps the mode.
    const next = toggleLongHorizon(on, this.permission);
    this.longHorizon = next.longHorizon;
    this.permission = next.permission;
    const lh = readJson<Record<string, boolean>>(LH_KEY, {});
    lh[this.chatKey] = on;
    writeJson(LH_KEY, lh);
    if (remember) prefs.setLongHorizonDefault(on);
  }

  /** A reopened chat: its own Long-horizon choice, else on when it has a job (a past classic chat stays off). */
  restoreLongHorizon(): void {
    const id = this.chatKey;
    const saved = readJson<Record<string, boolean>>(LH_KEY, {})[id];
    this.longHorizon = saved ?? !!jobs.jobForChat(id);
    if (this.longHorizon) this.permission = "auto";
    this.steers = readJson<Record<string, Steer[]>>(STEERS_KEY, {})[id] ?? [];
    const eff = readJson<Record<string, string>>(EFFORT_KEY, {})[id];
    if (eff && EFFORT_ITEMS.some((i) => i.value === eff)) this.#effort = eff;
  }

  private saveSteers(): void {
    const all = readJson<Record<string, Steer[]>>(STEERS_KEY, {});
    all[this.chatKey] = this.steers.slice(-50);
    writeJson(STEERS_KEY, all);
  }

  /** Opens the Job tab of the right panel, optionally on one task (the JobPanel reads `focusTask`). */
  openJob(focusTask: string | null = null): void {
    this.panel = { ...this.panel, open: true, tab: "job", focusTask, closedByUser: false };
    this.savePanel();
  }

  // ---------------------------------------------------------------- the job (long-horizon)

  /** "Write the checks": a draft job from the Plan turn (create_run with the chat's context and origin, then
   *  draft_plan). The planner reads; nothing runs and nothing is written until Approve. */
  async prepareJob(turnKey: string): Promise<void> {
    if (this.lhBusy || this.job) return;
    this.lhBusy = "prepare";
    try {
      const items = this.state.items;
      const goal = jobGoal(items, this.title);
      const before = new Set(app.runs.map((r) => r.run));
      await kernel.command({ type: "create_run", goal, repo_path: this.cwd, caps: null, routing: null, context: jobContext(items, turnKey), origin_chat: this.chatKey });
      app.runs = await kernel.runs();
      const created = app.runs.find((r) => !before.has(r.run)) ?? app.runs.find((r) => r.goal === goal);
      if (!created) throw new Error("Longhaul did not report the new job.");
      jobs.linkChat(this.chatKey, created.run);
      const at = this.itemAt[turnKey];
      this.planAnchor = { turnKey, at: at ? at + 0.5 : Date.now() };
      await kernel.command({ type: "draft_plan", run: created.run });
      void jobs.refresh(created.run, true);
    } catch (e) {
      toast({ kind: "danger", title: "The checks were not written", description: plain(e, "Nothing was started and nothing changed.") });
    } finally {
      this.lhBusy = "";
    }
  }

  /** "Test the checks": the kernel runs each check on the current code to prove it fails today. Nothing starts. */
  async testChecks(): Promise<void> {
    const j = this.job;
    if (!j || this.lhBusy) return;
    this.lhBusy = "test";
    try {
      await testChecks(j.run);
      this.testing = { ...this.testing, [j.run]: true };
      void jobs.refresh(j.run, true);
    } catch (e) {
      toast({ kind: "danger", title: "The checks were not tested", description: plain(e, "Nothing ran and nothing changed.") });
    } finally {
      this.lhBusy = "";
    }
  }

  /** "Run anyway" on a check that already passes or could not run: the person accepts the risk for that check. */
  waive(oid: string): void {
    this.waived = new Set([...this.waived, oid]);
    toast({ title: "Waived for this job", description: "That task can be marked done without real work. Look at it in the morning." });
  }

  /** "Approve and start": the person's yes (approve_plan), then start. The only thing that starts a job. */
  async approveAndStart(): Promise<void> {
    const j = this.job;
    if (!j || this.lhBusy) return;
    this.lhBusy = "approve";
    try {
      await kernel.command({ type: "approve_plan", run: j.run });
      await kernel.command({ type: "start", run: j.run });
      app.runs = await kernel.runs().catch(() => app.runs);
      void jobs.refresh(j.run, true);
      toast({ kind: "success", title: "The job started", description: `It works on ${j.branch} and keeps going after you leave. This chat is read only until it finishes.` });
    } catch (e) {
      toast({ kind: "danger", title: "The job did not start", description: plain(e, "Nothing was changed.") });
    } finally {
      this.lhBusy = "";
    }
  }

  /** "Just do it": a small change is faster in the chat itself. Long-horizon goes off for this chat and Claude
   *  gets the plan as the instruction, in the mode the person chose (Ask first when it was Plan). */
  justDoIt(turnKey: string): void {
    const plan = planOfTurnStrict(this.state.items, turnKey);
    if (!plan) return;
    const go = justDoItLogic(plan, this.permission);
    this.setLongHorizon(false, false);
    this.permission = go.permission;
    this.submit(go.text, []);
  }

  /** "Skip this task": a task whose check already passes is set aside with a note, then the job can start. */
  async skipTask(oid: string): Promise<void> {
    const j = this.job;
    if (!j) return;
    try {
      await kernel.command({ type: "park", run: j.run, oid, question: "Skipped before the start: its check already passed on the current code." });
      void jobs.refresh(j.run, true);
    } catch (e) {
      toast({ kind: "danger", title: "Could not skip that task", description: plain(e, "Nothing was changed.") });
    }
  }

  /** "Not now" on a plan: stops the draft job and unlinks it. */
  async discardPlan(): Promise<void> {
    const j = this.job;
    if (!j || this.lhBusy) return;
    this.lhBusy = "discard";
    try {
      await kernel.command({ type: "stop", run: j.run, reason: "The plan was not approved" });
      jobs.unlinkChat(this.chatKey);
      jobs.unlinkChat(this.key);
      this.planAnchor = null;
      app.runs = await kernel.runs().catch(() => app.runs);
    } catch (e) {
      toast({ kind: "danger", title: "Could not drop the plan", description: plain(e, "Try again.") });
    } finally {
      this.lhBusy = "";
    }
  }

  /** Ctrl+Enter while the job works: a course correction (Command::Steer), never a message to the chat's Claude. */
  async steerJob(text: string): Promise<void> {
    const j = this.job;
    if (!j || !text.trim()) return;
    this.lhBusy = "steer";
    try {
      await kernel.command({ type: "steer", run: j.run, note: text.trim() });
      this.steers = [...this.steers, { text: text.trim(), at: Date.now() }];
      this.saveSteers();
    } catch (e) {
      toast({ kind: "danger", title: "The course correction was not sent", description: plain(e, "The job goes on as it was.") });
    } finally {
      this.lhBusy = "";
    }
  }

  async pauseJob(pause: boolean): Promise<void> {
    const j = this.job;
    if (!j) return;
    this.lhBusy = "pause";
    try {
      await kernel.command(pause ? { type: "pause", run: j.run, reason: "Paused from the chat" } : { type: "resume", run: j.run });
      void jobs.refresh(j.run, true);
    } catch (e) {
      toast({ kind: "danger", title: pause ? "Could not pause the job" : "Could not resume the job", description: plain(e, "Try again.") });
    } finally {
      this.lhBusy = "";
    }
  }

  /** An answer on a Needs you card. */
  async answerCard(card: ReviewCard, verdict: CardVerdict): Promise<void> {
    const j = this.job;
    if (!j) return;
    try {
      await kernel.command({ type: "resolve_card", run: j.run, card: card.id, verdict });
      void jobs.refresh(j.run, true);
    } catch (e) {
      toast({ kind: "danger", title: "Your answer was not sent", description: plain(e, "The question is still open.") });
    }
  }

  /** Rewind the job to the commit before a kept step (Command::Rewind). */
  async rewindJob(toCommit: string, reason: string): Promise<boolean> {
    const j = this.job;
    if (!j) return false;
    this.lhBusy = "rewind";
    try {
      await kernel.command({ type: "rewind", run: j.run, to_commit: toCommit, reason });
      void jobs.refresh(j.run, true);
      return true;
    } catch (e) {
      toast({ kind: "danger", title: "Could not rewind the job", description: plain(e, "Nothing was changed.") });
      return false;
    } finally {
      this.lhBusy = "";
    }
  }


  openPanel(tab: PanelTab, auto = false): void {
    // Auto open only on wide windows; narrower ones show a badge on the toggle instead.
    if (auto && (this.panel.closedByUser || this.panel.open || window.innerWidth < 1440)) return;
    this.panel = { ...this.panel, open: true, tab, closedByUser: false };
    this.savePanel();
  }
  togglePanel(): void {
    if (this.panel.open && this.panel.tab === "preview" && this.previewUrl) this.closePreview(this.previewUrl);
    this.panel = { ...this.panel, open: !this.panel.open, closedByUser: this.panel.open };
  }
  setPanel(patch: Partial<{ width: number; tab: PanelTab; focusTask: string | null }>): void {
    this.panel = { ...this.panel, ...patch };
    this.savePanel();
  }
  private savePanel(): void {
    const id = this.sessionId ?? this.key;
    const all = readJson<Record<string, { width: number; tab: PanelTab }>>(PANEL_KEY, {});
    all[id] = { width: this.panel.width, tab: this.panel.tab };
    writeJson(PANEL_KEY, all);
  }
  /** Reads the remembered width and tab for this chat's session. */
  restorePanel(): void {
    const saved = readJson<Record<string, { width: number; tab: PanelTab }>>(PANEL_KEY, {})[this.sessionId ?? this.key];
    if (saved) this.panel = { ...this.panel, width: saved.width, tab: saved.tab };
  }

  /** Queue chips: remove, reorder, take back into the composer to edit. */
  unqueue(i: number): Queued | null {
    const q = this.queue[i] ?? null;
    this.queue = this.queue.filter((_, k) => k !== i);
    return q;
  }
  moveQueued(from: number, to: number): void {
    this.queue = moveItem(this.queue, from, to);
  }

  /** Steer: interrupt the current step and deliver this message now. */
  async steer(text: string, images: Attachment[]): Promise<void> {
    if (!this.state.running) return this.send(text, images);
    this.queue = [{ text, images, steer: true }, ...this.queue];
    await this.interrupt();
  }

  setKeepAwake(on: boolean): void {
    this.keepAwake = on;
    if (this.state.running) system.keepAwake(on).catch(() => {});
  }
  /** Plan first: Claude plans and changes nothing until the mode is switched back. */
  setPlanFirst(on: boolean): void {
    if (on && this.permission !== "plan") this.beforePlan = this.permission;
    this.permission = on ? "plan" : this.beforePlan === "plan" ? "default" : this.beforePlan;
  }
  toggleTrim(key: string, trim: boolean): void {
    const t = new Set(this.trimmed);
    const k = new Set(this.kept);
    if (trim) { t.add(key); k.delete(key); } else { t.delete(key); k.add(key); }
    this.trimmed = t;
    this.kept = k;
  }
  dismiss(id: string): void {
    this.dismissed = new Set([...this.dismissed, id]);
  }
  /** Puts the project files back as they were before a user message (the conversation stays). */
  async rewindFiles(userKey: string): Promise<boolean> {
    const turnId = this.checkpoints[userKey];
    if (!turnId || !this.chatId) {
      toast({ kind: "danger", title: "Could not rewind the files", description: "This message has no saved file state: it was sent before this chat was opened, or the chat restarted since. Nothing was changed." });
      return false;
    }
    try {
      await chat.rewindFiles(this.chatId, turnId, true);
      return true;
    } catch (e) {
      toast({ kind: "danger", title: "Could not rewind the files", description: plain(e, "Nothing was changed.") });
      return false;
    }
  }

  /** Ask Claude Code to summarize the conversation so far and continue from the summary. */
  compact(): void {
    this.submit("/compact", []);
  }

  private opts(): string {
    // The browser part sits before slim/full: `slimPending` reads the key's last part.
    // The startup part (mode and added servers) sits before slim/full too.
    return `${this.model}|${this.effort}|${this.effectivePermission}|${browserAgent.isOn(this.key) ? "browser" : "nobrowser"}|${ondemand.sig(this.key, this.startup)}|${this.slim ? "slim" : "full"}`;
  }

  /** Starts (or restarts, after a picker change) the Claude Code process for this chat. */
  async ensureStarted(): Promise<void> {
    if (this.starting) await this.starting;
    if (this.chatId && this.startedWith === this.opts() && !this.state.exited) return;
    this.starting = (async () => {
      if (this.chatId) {
        const old = this.chatId;
        this.chatId = null;
        chat.close(old).catch(() => {});
      }
      const want = this.opts();
      // Always one named account, THIS chat's (it used to be the last pick made anywhere in the project).
      const account_id = await accounts.forStart(this.key, this.sessionId, this.cwd, this.accountId);
      const info = await chat.start(
        {
          cwd: this.cwd, model: this.model, effort: clampEffort(this.model, this.effort), permission_mode: this.effectivePermission,
          resume_session: this.sessionId, append_system_prompt: null, allowed_tools: [], add_dirs: [], lean: this.slim,
          account_id,
        },
        this.receive,
        browserAgent.isOn(this.key) ? this.key : null,
        ondemand.context(this.key, this.startup),
      );
      this.chatId = info.chat_id;
      this.runAccount = info.account_id ?? account_id;
      // It started, so its CLI said yes: an old "Not signed in" (and the header warning) must not linger.
      if (accounts.signedIn(this.runAccount) === false) void accounts.refreshStatus(this.runAccount);
      this.startedWith = want;
    })();
    try {
      await this.starting;
    } finally {
      this.starting = null;
    }
  }

  /** Takes over a process started elsewhere ("Continue on" another account). */
  adopt(chatId: string, sessionId: string | null): void {
    this.chatId = chatId;
    this.resumeId = sessionId;
    this.startedWith = this.opts();
  }

  async send(text: string, images: Attachment[] = [], resend = false): Promise<void> {
    // Skills this message brings (chips, `/skill`, "the X skill") go in as their SKILL.md, shown by name only.
    const pick = resend ? { text, skills: [] as string[] } : ondemand.takeSkills(this.key, text, this.startup);
    if (!resend) {
      if (this.state.items.every((i) => i.kind !== "user") && this.title === "New chat") this.title = titleFrom(pick.text);
      const before = this.state.items.length;
      const t = Date.now();
      this.state = userSent(this.state, shownWithSkills(pick.text, pick.skills), images.length, t, this.effectivePermission);
      this.stamp(before, t);
      if (this.keepAwake) system.keepAwake(true).catch(() => {});
    } else {
      this.state = { ...this.state, running: true, status: "requesting", turnStartedAt: Date.now(), error: null, exited: false };
    }
    this.store.tick();
    try {
      // The skill bodies load while the process starts (they used to wait for it, one after another).
      const expanded = ondemand.expand(this.cwd, pick.text, pick.skills);
      // A restart to add servers (or load everything) takes a few seconds: say so instead of a blank wait.
      if (this.startupPending) {
        const added = this.startup === "smart" ? ondemand.of(this.key).added : [];
        toast({
          title: added.length ? `Adding ${added.join(", ")}…` : this.startup === "full" ? "Loading everything…" : "Applying your startup choice…",
          description: "Claude Code restarts with the same chat history. This takes a few seconds.",
          duration: 4000,
        });
      }
      await this.ensureStarted();
      const imgs: ImageAttachment[] = images.map((a) => ({ media_type: a.media_type, data: a.data }));
      const { wire } = await expanded;
      await chat.send(this.chatId!, wire, imgs);
    } catch (e) {
      const message = plain(e, "Claude Code did not answer.");
      this.state = chatFailed(this.state, message, Date.now());
      // Refused because the account is signed out: ask its CLI again so the header shows Sign in.
      if (isNotSignedInError(message)) void accounts.refreshStatus(accounts.current(this.key, this.sessionId, this.cwd));
    }
  }

  /** Sends, or queues when a turn is running. */
  submit(text: string, images: Attachment[]): void {
    if (this.state.running) this.queue = [...this.queue, { text, images }];
    else void this.send(text, images);
  }

  async interrupt(): Promise<void> {
    if (!this.state.running || !this.chatId) return;
    this.state = interruptRequested(this.state);
    try {
      await chat.interrupt(this.chatId);
    } catch (e) {
      this.state = chatFailed(this.state, plain(e, "Could not stop the reply."), Date.now());
    }
  }

  async answer(requestId: string, decision: Decision): Promise<void> {
    this.state = decidePermission(this.state, requestId, decision);
    if (!this.chatId) return;
    try {
      await chat.permission(this.chatId, requestId, {
        allow: decision !== "denied", always: decision === "always", updated_input: null,
        message: decision === "denied" ? "The person declined this. Do not retry it; ask what they want instead." : null,
      });
    } catch (e) {
      toast({ kind: "danger", title: "Could not send your answer", description: plain(e, "Claude Code did not answer.") });
    }
  }

  /** The banner's Retry: restart the process and resend the last message if it got no reply. */
  async retry(): Promise<void> {
    this.chatId = null;
    this.state = { ...this.state, error: null, exited: false };
    const last = this.state.items[this.state.items.length - 1];
    if (last && last.kind === "user") await this.send(last.text, [], true);
    else {
      try {
        await this.ensureStarted();
      } catch (e) {
        this.state = chatFailed(this.state, plain(e, "Claude Code did not start."), Date.now());
      }
    }
  }

  async loadHistory(sessionId: string): Promise<void> {
    this.resumeId = sessionId;
    this.loading = true;
    this.loadError = null;
    try {
      const events = await chat.history(sessionId, this.accountId);
      const t = Date.now();
      let st = initialChat();
      const marks: Record<string, string> = {};
      for (const e of events) {
        st = reduce(st, e, t);
        if (e.type === "raw" && e.json.includes("checkpoint")) {
          const cp = checkpointOf(st.items, e.json);
          if (cp) marks[cp.userKey] = cp.turnId;
        }
      }
      this.state = { ...st, sessionId };
      this.checkpoints = marks;
    } catch (e) {
      this.loadError = plain(e, "Could not read this session.");
    } finally {
      this.loading = false;
    }
  }

  close(): void {
    if (this.frame) cancelAnimationFrame(this.frame);
    if (this.chatId) chat.close(this.chatId).catch(() => {});
    this.chatId = null;
  }
}

export function plain(e: unknown, fallback: string): string {
  const m = e instanceof Error ? e.message : typeof e === "string" ? e : "";
  return m && !/^no mock registered/.test(m) ? m : fallback;
}

export interface SessionList { state: "loading" | "ready" | "error"; list: SessionInfo[]; error: string | null }
type SavedTabs = Record<string, { sessions: string[]; active: string | null }>;

export class ChatStore {
  /** Open chats of every project. The tab strip shows the active project's. */
  tabs = $state.raw<ChatTab[]>([]);
  activeKey = $state("");
  /** Past sessions per project id. */
  sessions = $state.raw<Record<string, SessionList>>({});
  /** Project rows open in the sidebar tree. */
  expanded = $state.raw<Record<string, boolean>>({});
  /** Clock for live timers. Advances once a second only while a turn runs. */
  now = $state(Date.now());
  files = $state.raw<string[] | null>(null);
  /** Skills, plugin commands and agents installed for the active project (`library_list`). */
  library = $state.raw<LibraryItem[]>([]);
  private libraryFor = "";
  ready = $state(false);
  private filesFor = "";
  private ticking = 0;
  private refreshTimers: Record<string, number> = {};
  private lastActive: Record<string, string> = {};
  private restored = new Set<string>();
  /** Latest view of each job a chat shows (for its lists: tasks, checks, open cards; numbers come from the jobs store). */
  jobViews = $state.raw<Record<string, RunView>>({});
  private digests = $state.raw<Record<string, { sig: string; d: RunDigest | null }>>({});
  private viewAsked = new Set<string>();
  private digestAsked = new Set<string>();
  private listening = false;

  /** The job's view; fetched once when not pushed yet. */
  viewOf(run: string): RunView | null {
    const v = this.jobViews[run];
    if (!v && !this.viewAsked.has(run)) {
      this.viewAsked.add(run);
      queueMicrotask(() => kernel.view(run).then((x) => this.putView(x), () => this.viewAsked.delete(run)));
    }
    return v ?? null;
  }
  /** The job's digest (proofs with the stored failing output, actuals with the cost), refetched when `sig` moves. */
  digestOf(run: string, sig: string): RunDigest | null {
    const d = this.digests[run];
    const ask = `${run}|${sig}`;
    if ((!d || d.sig !== sig) && !this.digestAsked.has(ask)) {
      this.digestAsked.add(ask);
      queueMicrotask(() => kernel.digest(run).then(
        (x) => (this.digests = { ...this.digests, [run]: { sig, d: x } }),
        () => (this.digests = { ...this.digests, [run]: { sig, d: d?.d ?? null } }),
      ));
    }
    return d?.d ?? null;
  }
  private tests: Record<string, boolean | "asking"> = {};
  testsKnown = $state.raw<Record<string, boolean>>({});
  /** The project has a runnable test command (cheap file checks: package.json test script, Cargo.toml, pytest). */
  hasTests(cwd: string): boolean {
    const k = this.testsKnown[cwd];
    if (k === undefined && !this.tests[cwd]) {
      this.tests[cwd] = "asking";
      queueMicrotask(async () => {
        let yes = false;
        try {
          const names = new Set((await fs.list(cwd)).map((e) => e.name.toLowerCase()));
          if (names.has("cargo.toml") || names.has("pytest.ini") || names.has("conftest.py")) yes = true;
          else if (names.has("package.json")) yes = /"test"\s*:/.test((await fs.read(`${cwd}/package.json`)).text ?? "");
          else if (names.has("pyproject.toml")) yes = /\[tool\.pytest/.test((await fs.read(`${cwd}/pyproject.toml`)).text ?? "");
        } catch {
          /* unknown: not a sign */
        }
        this.testsKnown = { ...this.testsKnown, [cwd]: yes };
      });
    }
    return k ?? false;
  }

  private putView(v: RunView): void {
    if (this.jobViews[v.summary.run] === v) return;
    this.jobViews = { ...this.jobViews, [v.summary.run]: v };
  }

  get project(): Project | null {
    return projects.active;
  }
  /** Chats of the active project, in open order. */
  get visible(): ChatTab[] {
    const p = this.project;
    return p ? this.tabs.filter((t) => projectId(t.cwd) === p.id) : [];
  }
  get active(): ChatTab | null {
    const v = this.visible;
    return v.find((t) => t.key === this.activeKey) ?? v[v.length - 1] ?? null;
  }
  tabsOf(p: Project): ChatTab[] {
    return this.tabs.filter((t) => projectId(t.cwd) === p.id);
  }
  sessionsOf(p: Project): SessionList {
    return this.sessions[p.id] ?? { state: "loading", list: [], error: null };
  }
  /** The active project's past sessions failed to load. */
  get loadFailed(): boolean {
    const p = this.project;
    return !!p && this.sessionsOf(p).state === "error";
  }

  /** Loads the project list and sessions, then restores the active project's chats. */
  async init(): Promise<void> {
    if (!this.listening) {
      this.listening = true;
      app.onView((v) => this.putView(v));
    }
    projects.ensureLoaded();
    let p: Project | null = projects.active ?? projects.list[0] ?? null;
    if (p && projectId(app.cwd) !== p.id) await projects.select(p.id);
    if (p) this.expanded = { ...this.expanded, [p.id]: true };
    await Promise.all(projects.list.map((x) => this.loadSessions(x)));
    p = projects.active;
    if (p) await this.showProject(p);
    this.ready = true;
  }

  async loadSessions(p: Project): Promise<void> {
    try {
      const list = await chat.sessions(p.path);
      this.sessions = { ...this.sessions, [p.id]: { state: "ready", list, error: null } };
    } catch (e) {
      this.sessions = { ...this.sessions, [p.id]: { state: "error", list: [], error: plain(e, "Could not read past sessions.") } };
    }
  }

  /** Re-reads a project's session list a moment after a turn ends (a new session shows up there). */
  refreshSessions(cwd: string): void {
    const p = projects.byPath(cwd);
    if (!p) return;
    clearTimeout(this.refreshTimers[p.id]);
    this.refreshTimers[p.id] = window.setTimeout(() => void this.loadSessions(p), 800);
  }

  /** Shows a project: its last chat, else its saved chats or latest session, else a fresh chat. */
  private async showProject(p: Project): Promise<void> {
    const open = this.tabsOf(p);
    if (open.length) return this.activate((open.find((t) => t.key === this.lastActive[p.id]) ?? open[open.length - 1]).key);
    if (!this.restored.has(p.id)) {
      this.restored.add(p.id);
      const list = this.sessionsOf(p).list;
      const saved = readJson<SavedTabs>(TABS_KEY, {})[p.path];
      const ids = saved?.sessions.filter((id) => list.some((s) => s.session_id === id)) ?? [];
      if (!ids.length && (app.settings?.general.restore_session ?? true) && list[0]) ids.push(list[0].session_id);
      const made = ids.map((id) => {
        const t = new ChatTab(this, p.path);
        t.resumeId = id;
        t.title = list.find((s) => s.session_id === id)?.title ?? "Chat";
        return t;
      });
      if (made.length) {
        this.tabs = [...this.tabs, ...made];
        return this.activate((made.find((t) => t.resumeId === saved?.active) ?? made[0]).key);
      }
    }
    const t = new ChatTab(this, p.path);
    this.tabs = [...this.tabs, t];
    return this.activate(t.key);
  }

  async selectProject(id: string): Promise<void> {
    const p = projects.list.find((x) => x.id === id);
    if (!p) return;
    await projects.select(id);
    this.expanded = { ...this.expanded, [id]: true };
    if (!this.sessions[id]) await this.loadSessions(p);
    await this.showProject(p);
  }

  toggle(id: string): void {
    this.expanded = { ...this.expanded, [id]: !this.expanded[id] };
  }

  async activate(key: string): Promise<void> {
    const t = this.tabs.find((x) => x.key === key);
    if (!t) return;
    const p = projects.byPath(t.cwd);
    if (p && projects.activeId !== p.id) await projects.select(p.id);
    this.activeKey = key;
    if (p) this.lastActive[p.id] = key;
    t.unread = false;
    this.persistTabs(t.cwd);
    if (t.resumeId && t.state.items.length === 0 && !t.loading && !t.loadError) {
      t.draft = this.draftFor(t.resumeId);
      const sid = t.resumeId;
      // A reopened chat finds its job (the kernel keeps `origin_chat`); the local link stays as a fallback.
      kernel.chatRun(sid).then((run) => { if (run) jobs.linkChat(sid, run); t.restoreLongHorizon(); }, () => {});
      t.restoreLongHorizon();
      await t.loadHistory(sid);
      t.restorePanel();
      // Warm the process so the first message answers quickly.
      if (!t.loadError) t.ensureStarted().catch((e) => (t.state = chatFailed(t.state, plain(e, "Claude Code did not start."), Date.now())));
    }
  }

  /** New chat in a project (the active one by default). Reuses an untouched empty chat. */
  async newChat(projectIdArg?: string): Promise<ChatTab | null> {
    const id = projectIdArg ?? projects.activeId ?? projects.list[0]?.id;
    const p = projects.list.find((x) => x.id === id);
    if (!p) return null;
    if (projects.activeId !== p.id) await projects.select(p.id);
    this.expanded = { ...this.expanded, [p.id]: true };
    this.restored.add(p.id);
    const fresh = this.tabsOf(p).find((t) => t.empty && !t.resumeId && !t.draft && !t.state.running);
    const t = fresh ?? new ChatTab(this, p.path);
    if (!fresh) this.tabs = [...this.tabs, t];
    await this.activate(t.key);
    if (app.activeView !== "chat") app.open("chat");
    queueMicrotask(() => document.querySelector<HTMLTextAreaElement>('[data-testid="composer-input"]')?.focus());
    return t;
  }

  /** Asks for a folder, adds it as a project and opens a new chat in it. */
  async addProject(): Promise<void> {
    let path: string | null;
    try {
      path = await system.pickFolder();
    } catch (e) {
      toast({ kind: "danger", title: "Could not open the folder picker", description: plain(e, "Try again.") });
      return;
    }
    if (!path) return;
    const p = projects.add(path);
    await this.loadSessions(p);
    await this.newChat(p.id);
  }

  removeProject(id: string): void {
    const index = projects.list.findIndex((x) => x.id === id);
    const p = projects.remove(id);
    if (!p) return;
    for (const t of this.tabsOf(p)) t.close();
    this.tabs = this.tabs.filter((t) => projectId(t.cwd) !== id);
    this.restored.delete(id);
    toast({
      title: `Removed ${p.name} from the list`, description: "The folder and its files are untouched.",
      action: { label: "Undo", run: () => projects.restore(p, index) },
    });
    const next = projects.active;
    if (next) void this.selectProject(next.id);
  }

  /** Opens a past session. `accountId`: the account whose folder holds it (another than the usual pick). */
  async openSession(p: Project, info: SessionInfo, accountId: string | null = null): Promise<void> {
    const open = this.tabs.find((t) => t.sessionId === info.session_id);
    if (open) return this.activate(open.key);
    this.restored.add(p.id);
    const fresh = this.tabsOf(p).find((t) => t.empty && !t.resumeId && !t.draft && !t.state.running);
    const t = fresh ?? new ChatTab(this, p.path);
    t.resumeId = info.session_id;
    t.title = info.title;
    if (accountId) {
      t.accountId = accountId;
      accounts.choose(t.key, t.cwd, accountId);
    }
    if (!fresh) this.tabs = [...this.tabs, t];
    await this.activate(t.key);
  }

  /** "Continue on <account>": the same conversation on another account, opened as a new chat beside this one. */
  async continueOn(t: ChatTab, accountId: string): Promise<void> {
    if (!t.chatId) return;
    const n = new ChatTab(this, t.cwd);
    n.title = t.title;
    n.model = t.model;
    n.effort = t.effort;
    n.permission = t.permission;
    n.longHorizon = t.longHorizon;
    n.state = { ...t.state, running: false, error: null, rate: null, pending: 0, retry: null };
    try {
      const info = await accounts.continueOn(t.chatId, accountId, n.receive);
      n.adopt(info.chat_id, info.session_id);
      n.runAccount = info.account_id ?? accountId;
      accounts.choose(n.key, n.cwd, accountId);
      this.tabs = [...this.tabs, n];
      await this.activate(n.key);
      toast({ kind: "success", title: `Continued on ${accounts.label(accountId)}`, description: "The same conversation, on another account. The first chat stays as it was." });
    } catch (e) {
      toast({ kind: "danger", title: "Could not continue on that account", description: plain(e, "Start a fresh chat with your last message instead."), duration: 0 });
    }
  }

  /** A `longhaul:open-chat` request ({ id, project?, account? }) from a notification, the palette or the sidebar
   *  search: the open chat, else the session in its project (added to the list when the folder exists), on its
   *  own account. See openChat.logic.ts for the order. */
  async openRequest(detail: OpenDetail): Promise<void> {
    const tabs = this.tabs.map((t) => ({ key: t.key, sessionId: t.sessionId, resumeId: t.resumeId }));
    const list = projects.list.map((p) => ({ id: p.id, path: p.path, sessions: this.sessionsOf(p).list.map((s) => s.session_id) }));
    let exists: boolean | null = null;
    if (needsFolderCheck(detail, tabs, list)) {
      try {
        await fs.list(detail.project!);
        exists = true;
      } catch {
        exists = false;
      }
    }
    const plan = planOpenChat(detail, tabs, list, exists);
    if (plan.kind === "tab") return this.activate(plan.key);
    if (plan.kind === "missing-folder") {
      toast({ kind: "danger", title: "That project folder is gone", description: `${plan.path} is not on this computer any more, so the chat cannot open there. Nothing was added.` });
      return;
    }
    if (plan.kind === "unknown") {
      toast("That chat is no longer in the list of past chats.");
      return;
    }
    const p = plan.projectId ? projects.list.find((x) => x.id === plan.projectId) ?? projects.add(plan.path) : projects.add(plan.path);
    const known = this.sessionsOf(p).list.find((s) => s.session_id === detail.id);
    const info: SessionInfo = known ?? { session_id: detail.id!, cwd: p.path, title: "Chat", preview: "", updated_ms: Date.now(), messages: 0 };
    await this.openSession(p, info, plan.account);
    if (!known) void this.loadSessions(p);
  }

  /** "Rewind conversation to here" (mode "rewind": ends just before the message, the text goes back in the box)
   *  and "Fork from here" (mode "fork": keeps the message and its reply). Opens the fork as a new chat beside this
   *  one; the original stays as it is. `filesBack`: also put the files back to the message's checkpoint. */
  async fork(t: ChatTab, userKey: string, mode: ForkMode, filesBack: boolean): Promise<boolean> {
    const point = forkPoint(t.state.items, userKey);
    if (!point) return false;
    try {
      if (!t.chatId) await t.ensureStarted();
      const n = new ChatTab(this, t.cwd);
      n.model = t.model;
      n.effort = t.effort;
      n.permission = t.permission;
      n.longHorizon = false;
      const account = t.runAccount ?? accounts.current(t.key, t.sessionId, t.cwd);
      const res = await chat.fork(
        { chat_id: t.chatId!, text: point.text, occurrence: point.occurrence, keep_turn: mode === "fork", rewind_turn: filesBack ? t.checkpoints[userKey] ?? null : null },
        n.receive,
      );
      n.adopt(res.chat_id, res.session_id);
      n.accountId = t.accountId;
      n.runAccount = account;
      n.title = res.title;
      n.state = { ...t.state, items: forkItems(t.state.items, userKey, mode), sessionId: res.session_id, running: false, error: null, rate: null, pending: 0, retry: null };
      if (mode === "rewind") n.draft = point.text;
      accounts.choose(n.key, n.cwd, account);
      this.tabs = [...this.tabs, n];
      await this.activate(n.key);
      this.refreshSessions(n.cwd);
      const words = forkToast(mode, res.files_restored);
      toast({
        kind: "success", title: words.title, description: words.description,
        action: { label: "Undo", run: () => void this.undoFork(n, t) },
      });
      if (mode === "rewind") queueMicrotask(() => document.querySelector<HTMLTextAreaElement>('[data-testid="composer-input"]')?.focus());
      return true;
    } catch (e) {
      toast({ kind: "danger", title: mode === "rewind" ? "Could not rewind the conversation" : "Could not fork the conversation", description: plain(e, "Nothing was changed."), duration: 0 });
      return false;
    }
  }

  /** The Undo of a fork: closes the new chat and removes its saved copy while nothing was written to it. */
  private async undoFork(n: ChatTab, back: ChatTab): Promise<void> {
    const id = n.chatId;
    n.chatId = null;
    this.tabs = this.tabs.filter((x) => x !== n);
    if (this.tabs.includes(back)) await this.activate(back.key);
    this.persistTabs(n.cwd);
    let removed = false;
    try {
      if (id) removed = await chat.forkUndo(id);
    } catch {
      /* the tab is closed either way */
    }
    this.refreshSessions(n.cwd);
    toast({ title: "The new chat is closed", description: removed ? "Its copy of the conversation was removed. The first chat is unchanged." : "It had new messages, so it stays in the sidebar under past chats." });
  }

  closeTab(key: string): void {
    const t = this.tabs.find((x) => x.key === key);
    if (!t) return;
    const siblings = this.tabs.filter((x) => x.cwd === t.cwd);
    const i = siblings.indexOf(t);
    t.close();
    this.tabs = this.tabs.filter((x) => x !== t);
    const rest = siblings.filter((x) => x !== t);
    if (this.activeKey === key) {
      if (rest.length) void this.activate(rest[Math.max(0, i - 1)].key);
      else {
        const n = new ChatTab(this, t.cwd);
        this.tabs = [...this.tabs, n];
        void this.activate(n.key);
      }
    }
    this.persistTabs(t.cwd);
  }

  persistTabs(cwd: string): void {
    const all = readJson<SavedTabs>(TABS_KEY, {});
    const mine = this.tabs.filter((t) => t.cwd === cwd);
    const active = mine.find((t) => t.key === this.activeKey);
    all[cwd] = { sessions: mine.map((t) => t.sessionId).filter((s): s is string => !!s), active: active?.sessionId ?? null };
    writeJson(TABS_KEY, all);
  }

  draftFor(sessionId: string | null): string {
    if (!sessionId) return "";
    return readJson<Record<string, string>>(DRAFTS_KEY, {})[sessionId] ?? "";
  }

  saveDraft(t: ChatTab): void {
    const id = t.sessionId;
    if (!id) return;
    const all = readJson<Record<string, string>>(DRAFTS_KEY, {});
    if (t.draft.trim()) all[id] = t.draft;
    else delete all[id];
    writeJson(DRAFTS_KEY, all);
  }

  /** Runs the one second clock while any chat has a turn in flight. One-shot timers, never an interval. */
  tick(): void {
    this.now = Date.now();
    if (this.ticking || !this.tabs.some((t) => t.state.running)) return;
    this.ticking = window.setTimeout(() => {
      this.ticking = 0;
      this.tick();
    }, 1000);
  }

  /** Handles a slash command typed in the composer. Returns true when it was one. */
  command(text: string, t: ChatTab): boolean {
    const c = parseSlash(text);
    if (!c) return false;
    const pick = (items: { value: string; label: string }[], set: (v: string) => void, what: string) => {
      const v = items.find((i) => i.value.toLowerCase() === c.arg.toLowerCase() || i.label.toLowerCase() === c.arg.toLowerCase());
      if (v) {
        set(v.value);
        toast({ title: `${what}: ${v.label}`, description: "Used from your next message." });
      } else toast({ title: `Choose a ${what.toLowerCase()}`, description: items.map((i) => i.value).join(", ") });
    };
    if (c.name === "model") pick(MODEL_ITEMS, (v) => (t.model = v), "Model");
    else if (c.name === "effort") pick(EFFORT_ITEMS, (v) => (t.effort = v), "Effort");
    else if (c.name === "permission") pick(PERMISSION_ITEMS, (v) => (t.permission = v), "Permission");
    else if (c.name === "clear") void this.newChat();
    else if (c.name === "resume") document.querySelector<HTMLElement>('[data-testid="thread-row"]')?.focus();
    else if (c.name === "stop") void t.interrupt();
    else if (c.name === "steer") {
      if (c.arg) void t.steer(c.arg, []);
      else toast({ title: "Say what to do instead", description: "For example: /steer keep the old API and add a wrapper" });
    } else if (c.name === "team") t.openPanel("team");
    else if (c.name === "skills" || c.name === "memory") {
      const view = c.name === "skills" ? "library" : "memory";
      if (viewById(view)) app.open(view);
      else toast({ title: c.name === "skills" ? "Skills open in the Library" : "Memory has its own page", description: "That page is not installed in this build yet." });
    }
    return true;
  }

  /** Loads the installed skills, plugin commands and agents once per project. Empty until the backend has it. */
  async loadLibrary(cwd: string): Promise<void> {
    if (this.libraryFor === cwd) return;
    this.libraryFor = cwd;
    // The / menu's data. The call used to lack `refresh` (the backend refused it, so / never had skills) and the
    // backend waited for every MCP server; now it answers from its warm cache and never starts a process.
    slashLib.begin(cwd);
    try {
      // The Library's shape ({ skills, plugins, connectors, agents }); a flat list is accepted too.
      const raw = await call<unknown>("library_list", { project: cwd, cwd, refresh: false });
      this.library = toLibraryItems(raw);
      slashLib.set(cwd, raw);
      ondemand.load(toolsInventory(raw));
    } catch {
      this.library = [];
      slashLib.fail(cwd);
      if (this.libraryFor === cwd) this.libraryFor = ""; // try again next time
    }
  }

  /** Project file paths for @ mentions, listed once per project (lazy walk, capped). */
  async loadFiles(cwd: string): Promise<void> {
    if (this.filesFor === cwd && this.files) return;
    this.filesFor = cwd;
    this.files = null;
    const out: string[] = [];
    const queue = [""];
    const skip = new Set(["node_modules", ".git", "target", "dist", ".svelte-kit", ".next"]);
    try {
      while (queue.length && out.length < 4000) {
        const dir = queue.shift()!;
        const entries = await fs.list(dir ? `${cwd}/${dir}` : cwd);
        for (const e of entries) {
          if (e.ignored || skip.has(e.name)) continue;
          const p = dir ? `${dir}/${e.name}` : e.name;
          if (e.is_dir) {
            if (p.split("/").length < 8) queue.push(p);
          } else out.push(p);
        }
      }
    } catch {
      /* a partial index still helps */
    }
    if (this.filesFor === cwd) this.files = out;
  }
}

export const chats = new ChatStore();
