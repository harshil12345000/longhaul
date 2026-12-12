// On demand context state. What you have (from the Library scan), tool counts per MCP server learned
// from `started` events (names only, kept across restarts), and each chat's choices: servers added to it, Load
// everything, and skill chips waiting for the next message. The logic is in ondemand.logic.ts.
import { call, isTauri, registerMock } from "../../../lib/ipc/index";
import { toast } from "../../../lib/ui";
import {
  contextFor, EMPTY_INVENTORY, learnToolCounts, skillsNamed, startupMode, stripSlashSkill, toolsInventory, withSkills, shownWithSkills,
  type ChatContextOpts, type Inventory, type StartupMode,
} from "./ondemand.logic";
import { BUILTIN_NAMES } from "../slash.logic";

const COUNTS_KEY = "longhaul.chat.mcpToolCounts";

function readCounts(): Record<string, number> {
  try {
    const v = JSON.parse(localStorage.getItem(COUNTS_KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

/** Per chat choices, by tab key. */
export interface ChatChoice { added: string[]; loadAll: boolean; chips: string[] }
const NONE: ChatChoice = { added: [], loadAll: false, chips: [] };

/** The answer of `chat_skill_body`. */
export interface SkillBody { name: string; body: string; truncated: boolean; redacted: number }

class OnDemand {
  inventory = $state.raw<Inventory>(EMPTY_INVENTORY);
  counts = $state.raw<Record<string, number>>(readCounts());
  private choices = $state.raw<Record<string, ChatChoice>>({});
  /** The Tools popover: which chat it is open for (null: closed). */
  openFor = $state<string | null>(null);

  load(inv: Inventory): void {
    this.inventory = inv;
  }

  /** Tool names of a `started` event: remember how many tools each server brings. */
  learn(tools: string[]): void {
    if (!tools.some((t) => t.startsWith("mcp__"))) return;
    const next = learnToolCounts(tools, this.counts);
    if (JSON.stringify(next) === JSON.stringify(this.counts)) return;
    this.counts = next;
    try {
      localStorage.setItem(COUNTS_KEY, JSON.stringify(next));
    } catch {
      /* storage full or off: keep it for this run */
    }
  }

  of(key: string): ChatChoice {
    return this.choices[key] ?? NONE;
  }
  private set(key: string, patch: Partial<ChatChoice>): void {
    this.choices = { ...this.choices, [key]: { ...this.of(key), ...patch } };
  }

  mode(key: string, slim: boolean, smartSetting: boolean): StartupMode {
    return startupMode({ slim, smart: smartSetting, loadAll: this.of(key).loadAll });
  }
  context(key: string, mode: StartupMode): ChatContextOpts {
    return contextFor(mode, this.of(key).added, this.inventory);
  }
  /** Part of the chat's options string: a change restarts the process (same session) on the next message. */
  sig(key: string, mode: StartupMode): string {
    return `${mode}|${mode === "smart" ? [...this.of(key).added].sort().join(",") : ""}`;
  }

  addServer(key: string, name: string): void {
    if (!this.inventory.serversKnown) {
      toast({ title: "Your server list is still loading", description: "Try again in a moment." });
      return;
    }
    const c = this.of(key);
    if (!c.added.includes(name)) this.set(key, { added: [...c.added, name] });
  }
  removeServer(key: string, name: string): void {
    this.set(key, { added: this.of(key).added.filter((n) => n !== name) });
  }
  setLoadAll(key: string, on: boolean): void {
    this.set(key, { loadAll: on });
  }

  addChip(key: string, skill: string): void {
    const c = this.of(key);
    if (!c.chips.includes(skill)) this.set(key, { chips: [...c.chips, skill] });
  }
  removeChip(key: string, skill: string): void {
    this.set(key, { chips: this.of(key).chips.filter((s) => s !== skill) });
  }

  /** The skills this message brings: chips, `/skill` at the start, and skills the message clearly names. Only in
   *  Smart startup (elsewhere the CLI lists every skill already). Takes the chips. */
  takeSkills(key: string, text: string, mode: StartupMode): { text: string; skills: string[] } {
    const chips = this.of(key).chips;
    if (chips.length) this.set(key, { chips: [] });
    // G2: a chip always goes in (it was dropped without a word outside Smart). `/name` and "the X skill" are
    // expanded only where the CLI has no skill list (Smart, Slim); with Load everything the CLI runs `/name` itself.
    if (mode === "full") return { text, skills: [...chips] };
    const names = this.inventory.skills.map((s) => s.name).filter((n) => !BUILTIN_NAMES.has(n.toLowerCase()));
    const slash = stripSlashSkill(text, names);
    const skills = [...new Set([...chips, ...(slash.skill ? [slash.skill] : []), ...skillsNamed(slash.text, names)])];
    return { text: slash.skill ? slash.text || `Use the ${slash.skill} skill.` : text, skills };
  }

  /** The message as sent (skill bodies first) and as shown (skill names first). A skill that cannot be read is
   *  left out with a toast; the message still goes. */
  async expand(cwd: string, text: string, skills: string[]): Promise<{ wire: string; shown: string }> {
    if (!skills.length) return { wire: text, shown: text };
    // All skills at once (G2: they loaded one after another).
    const got = await Promise.all(
      skills.map((name) =>
        call<SkillBody>("chat_skill_body", { cwd, name }).catch((e: unknown) => {
          const why = e instanceof Error ? e.message : typeof e === "string" ? e : "";
          toast({ kind: "danger", title: `Skill ${name} could not be loaded`, description: `${why ? `${why} ` : ""}The message was sent without it.` });
          return null;
        }),
      ),
    );
    const bodies = got.filter((b): b is SkillBody => !!b);
    return { wire: withSkills(text, bodies), shown: shownWithSkills(text, bodies.map((b) => b.name)) };
  }

  /** The full server list (names the CLI knows, so the others can be held back when one is added): checked once
   *  per project, on demand (the Tools popover opens), never in the first paint. `claude mcp list` starts every
   *  server, so the backend bounds it to 30 s. */
  private serversFor = "";
  checkingServers = $state(false);
  async ensureServers(cwd: string): Promise<void> {
    if (!isTauri || this.inventory.serversKnown || this.checkingServers || this.serversFor === cwd) return;
    this.serversFor = cwd;
    this.checkingServers = true;
    try {
      this.load(toolsInventory(await call<unknown>("library_check_connectors", { cwd })));
    } catch {
      this.serversFor = "";
    } finally {
      this.checkingServers = false;
    }
  }
}

export const ondemand = new OnDemand();

// Demo mode only: a believable skill body, and tool counts so the popover shows sizes.
if (!isTauri) {
  queueMicrotask(() => {
    registerMock("chat_skill_body", (a): SkillBody => ({
      name: String(a.name),
      body: `Base directory for this skill: C:/Users/you/.claude/skills/${String(a.name)}\n\n# ${String(a.name)}\n\nDemo skill text.`,
      truncated: false,
      redacted: 0,
    }));
    if (!Object.keys(ondemand.counts).length) ondemand.counts = { mcp__github: 41, mcp__linear: 23, mcp__postgres: 36, mcp__sentry: 12 };
  });
}
