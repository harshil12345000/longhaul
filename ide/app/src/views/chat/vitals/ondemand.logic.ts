// On demand context: MCP servers and skills load only when needed or called. Pure and erasable
// TypeScript, tested by ondemand.logic.test.ts.
//
// Smart startup (the default) starts a chat without the owner's MCP servers and without the skill descriptions;
// hooks, CLAUDE.md, plugins, agents and every skill stay loaded. A server is added to one chat from the Tools
// popover (the chat restarts with the same session and only that server); a skill is expanded into the message
// when it is picked from `/`, named in the message, or chosen in Tools.

export type StartupMode = "smart" | "slim" | "full";

/** The `context` argument of `chat_start` (Rust `ondemand::ChatContextOpts`). */
export interface ChatContextOpts { startup: StartupMode; load_mcp: string[]; known_mcp: string[] }

export type ServerStatus = "connected" | "needs_sign_in" | "failed" | "unknown";
export interface InvItem { name: string; description: string; status?: ServerStatus; plugin?: string }
/** What the owner has, from the Library scan: names, descriptions and status only (never paths, commands or env). */
export interface Inventory { servers: InvItem[]; skills: InvItem[]; agents: InvItem[]; plugins: InvItem[]; serversKnown: boolean }

export const EMPTY_INVENTORY: Inventory = { servers: [], skills: [], agents: [], plugins: [], serversKnown: false };

/** Measured on Claude Code 2.1.334: a full personal setup's 1,373 MCP tools added 42,198 tokens at startup even with the
 *  CLI's tool search on, about 31 tokens per tool (names, server instructions and notices). */
export const TOKENS_PER_MCP_TOOL = 31;
/** Measured: Smart startup saved 5,488 tokens of skill descriptions for 191 skills, about 29 each. */
export const TOKENS_PER_SKILL_LINE = 29;
/** The most characters of skills expanded into one message, all chips together (the backend bounds each body too). */
export const SKILL_WIRE_CHARS = 24_000;

const str = (v: unknown): string => (typeof v === "string" ? v : "");

function status(v: unknown): ServerStatus {
  const s = str(v).toLowerCase();
  if (s === "connected") return "connected";
  if (s === "needs_login" || s === "needs_sign_in" || s === "needs-auth") return "needs_sign_in";
  if (s === "failed") return "failed";
  return "unknown";
}

/** Normalizes `library_list`: the Rust shape `{ items: [{ kind, name, description, status, source }] }` or the
 *  Library page's `{ skills, plugins, connectors, agents }`. Only names, descriptions, status and the plugin name
 *  are kept. */
export function toolsInventory(raw: unknown): Inventory {
  if (!raw || typeof raw !== "object") return EMPTY_INVENTORY;
  const o = raw as Record<string, unknown>;
  const inv: Inventory = { servers: [], skills: [], agents: [], plugins: [], serversKnown: false };
  const add = (list: InvItem[], x: Record<string, unknown>, withStatus: boolean) => {
    const name = str(x.name).trim();
    if (!name || list.some((i) => i.name === name)) return;
    const plugin = str(x.source) || str(x.plugin);
    list.push({ name, description: str(x.description).slice(0, 300), ...(withStatus ? { status: status(x.status) } : {}), ...(plugin ? { plugin } : {}) });
  };
  if (Array.isArray(o.items)) {
    for (const x of o.items as Array<Record<string, unknown>>) {
      if (!x || typeof x !== "object") continue;
      if (x.kind === "connector") add(inv.servers, x, true);
      else if (x.kind === "skill") add(inv.skills, x, false);
      else if (x.kind === "agent") add(inv.agents, x, false);
      else if (x.kind === "plugin") add(inv.plugins, x, false);
    }
    // The names are known once any check ran (now or remembered from before), not only after one in this run.
    inv.serversKnown = o.connectors_checked === true || o.connectors_known === true;
    return inv;
  }
  const pick = (k: string, list: InvItem[], withStatus: boolean) => {
    if (!Array.isArray(o[k])) return;
    for (const x of o[k] as Array<Record<string, unknown>>) if (x && typeof x === "object" && x.enabled !== false) add(list, x, withStatus);
  };
  pick("connectors", inv.servers, true);
  pick("skills", inv.skills, false);
  pick("agents", inv.agents, false);
  pick("plugins", inv.plugins, false);
  inv.serversKnown = Array.isArray(o.connectors);
  return inv;
}

/** Slim wins (stronger); then Load everything for this chat; else Smart unless it is turned off in Settings. */
export function startupMode(o: { slim: boolean; smart: boolean; loadAll: boolean }): StartupMode {
  if (o.slim) return "slim";
  if (o.loadAll || !o.smart) return "full";
  return "smart";
}

/** The context sent with `chat_start`. Added servers that are no longer installed are dropped. */
export function contextFor(mode: StartupMode, added: string[], inv: Inventory): ChatContextOpts {
  const known = inv.servers.map((s) => s.name);
  const load = mode === "smart" ? added.filter((a) => known.includes(a)) : [];
  return { startup: mode, load_mcp: load, known_mcp: mode === "smart" ? known : [] };
}

/** The CLI's tool name prefix of a server: `mcp__` and the name with characters outside `A-Za-z0-9_-` as `_`. */
export function mcpPrefix(server: string): string {
  return `mcp__${server.trim().replace(/[^A-Za-z0-9_-]/g, "_")}`;
}

/** Tools per server prefix from a `started` event's tool list (names only), merged into what was seen before. */
export function learnToolCounts(tools: string[], before: Record<string, number> = {}): Record<string, number> {
  const now: Record<string, number> = {};
  for (const t of tools) {
    const m = t.match(/^(mcp__[^_].*?)__/);
    if (m) now[m[1]] = (now[m[1]] ?? 0) + 1;
  }
  return { ...before, ...now };
}

/** Startup tokens a server adds, from its tool count once a chat has seen it; null until then. */
export function serverTokens(name: string, counts: Record<string, number>): number | null {
  const n = counts[mcpPrefix(name)];
  return typeof n === "number" ? n * TOKENS_PER_MCP_TOOL : null;
}

export type ToolFilter = "all" | "servers" | "skills" | "agents" | "plugins";
export type RowAction = "add" | "remove" | "use" | null;
export interface ToolRow {
  key: string;
  kind: "server" | "skill" | "agent" | "plugin";
  name: string;
  /** Plain words: "In this chat", "Ready when called", "Needs sign in", ... */
  state: string;
  loaded: boolean;
  /** "about 9.5k tokens", "about 3.0k tokens when used", or null. */
  cost: string | null;
  action: RowAction;
  detail: string;
}

const k = (n: number) => (n >= 1000 ? `${(n / 1000).toFixed(1)}k` : String(Math.round(n)));

/** The rows of the Tools popover for a search and a filter. Servers, skills, agents, plugins; loaded first in each. */
export function toolRows(inv: Inventory, o: { mode: StartupMode; added: string[]; counts: Record<string, number>; query: string; filter: ToolFilter }): ToolRow[] {
  const q = o.query.trim().toLowerCase();
  const hit = (i: InvItem) => !q || i.name.toLowerCase().includes(q) || i.description.toLowerCase().includes(q);
  const rows: ToolRow[] = [];
  const want = (f: ToolFilter) => o.filter === "all" || o.filter === f;
  if (want("servers")) {
    for (const s of inv.servers.filter(hit)) {
      const loaded = o.mode === "full" || (o.mode === "smart" && o.added.includes(s.name));
      const t = serverTokens(s.name, o.counts);
      const state = loaded ? "In this chat"
        : s.status === "needs_sign_in" ? "Needs sign in"
        : s.status === "failed" ? "Does not start"
        : o.mode === "slim" ? "Off (Slim)" : "Not loaded";
      const action: RowAction = o.mode !== "smart" ? null : o.added.includes(s.name) ? "remove" : s.status === "failed" ? null : "add";
      rows.push({ key: `server:${s.name}`, kind: "server", name: s.name, state, loaded, cost: t === null ? null : `about ${k(t)} tokens`, action, detail: s.description });
    }
  }
  if (want("skills")) {
    for (const s of inv.skills.filter(hit)) {
      rows.push({
        key: `skill:${s.name}`, kind: "skill", name: s.name, loaded: o.mode === "full",
        state: o.mode === "slim" ? "Off (Slim)" : o.mode === "smart" ? "Ready when called" : "Listed",
        cost: o.mode === "smart" ? "loads when used" : `about ${TOKENS_PER_SKILL_LINE} tokens`, action: o.mode === "slim" ? null : "use", detail: s.description,
      });
    }
  }
  if (want("agents")) {
    for (const a of inv.agents.filter(hit)) {
      rows.push({ key: `agent:${a.name}`, kind: "agent", name: a.name, loaded: o.mode !== "slim", state: o.mode === "slim" ? "Off (Slim)" : "Ready", cost: null, action: o.mode === "slim" ? null : "use", detail: a.description });
    }
  }
  if (want("plugins")) {
    for (const p of inv.plugins.filter(hit)) {
      rows.push({ key: `plugin:${p.name}`, kind: "plugin", name: p.name, loaded: o.mode !== "slim", state: o.mode === "slim" ? "Off (Slim)" : o.mode === "smart" ? "On, servers on request" : "On", cost: null, action: null, detail: p.description });
    }
  }
  const order = { server: 0, skill: 1, agent: 2, plugin: 3 } as const;
  return rows.sort((a, b) => order[a.kind] - order[b.kind] || Number(b.loaded) - Number(a.loaded) || a.name.localeCompare(b.name));
}

export interface LoadCount { key: "servers" | "skills" | "agents" | "plugins"; label: string; now: number; all: number; hint: string }

/** "Loaded now" versus "available" for the session card tiles. */
export function loadCounts(mode: StartupMode, added: string[], inv: Inventory): LoadCount[] {
  const servers = inv.servers.length;
  const nowServers = mode === "full" ? servers : mode === "smart" ? added.filter((a) => inv.servers.some((s) => s.name === a)).length : 0;
  const skills = inv.skills.length;
  const off = mode === "slim";
  return [
    { key: "servers", label: "MCP servers", now: nowServers, all: servers, hint: mode === "smart" ? "Servers start only when you add them to this chat (Tools)." : off ? "Slim startup: no MCP servers." : "Every MCP server you have starts with this chat." },
    { key: "skills", label: "skills", now: off || mode === "smart" ? 0 : skills, all: skills, hint: mode === "smart" ? "No skill descriptions at startup. A skill loads when you call it: pick it from / or Tools, or name it." : off ? "Slim startup: only built in skills." : "Every skill is listed by name and description." },
    { key: "agents", label: "agents", now: off ? 0 : inv.agents.length, all: inv.agents.length, hint: "Subagents are listed by name and description (small)." },
    { key: "plugins", label: "plugins", now: off ? 0 : inv.plugins.length, all: inv.plugins.length, hint: mode === "smart" ? "Plugins stay on: their skills, agents and hooks. Their MCP servers start only when added." : "Plugins add skills, commands, agents and hooks." },
  ].filter((c) => c.all > 0) as LoadCount[];
}

const SKILL_WORD = /(?:^|[\s(])(?:the\s+|use\s+|run\s+|with\s+)?(?:skill\s+["'`]?([\w:.-]{3,})["'`]?|["'`]?([\w:.-]{3,})["'`]?\s+skill\b)/gi;

/** Skills the message clearly calls: `/name` at the start, "the X skill", "skill X". Only installed names count. */
export function skillsNamed(text: string, skills: string[]): string[] {
  const lower = new Map(skills.map((s) => [s.toLowerCase(), s]));
  const out: string[] = [];
  const push = (n: string | undefined) => {
    const hit = n ? lower.get(n.toLowerCase()) : undefined;
    if (hit && !out.includes(hit)) out.push(hit);
  };
  const slash = text.match(/^\/([\w:.-]+)(?:\s|$)/);
  if (slash) push(slash[1]);
  for (const m of text.matchAll(SKILL_WORD)) push(m[1] ?? m[2]);
  return out;
}

/** A message that starts with `/<skill>`: the rest of it, so the skill can go in as a chip instead. */
export function stripSlashSkill(text: string, skills: string[]): { text: string; skill: string | null } {
  const m = text.match(/^\/([\w:.-]+)(?:\s+|$)/);
  const hit = m ? skills.find((s) => s.toLowerCase() === m[1].toLowerCase()) : undefined;
  return hit ? { text: text.slice(m![0].length).trim(), skill: hit } : { text, skill: null };
}

const SECRETS: RegExp[] = [
  /-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----/g,
  /\bsk-[A-Za-z0-9_-]{16,}/g,
  /\b(?:ghp|gho|ghu|ghs|ghr|github_pat)_[A-Za-z0-9_]{20,}/g,
  /\bxox[abprs]-[A-Za-z0-9-]{10,}/g,
  /\bAKIA[0-9A-Z]{16}\b/g,
  /\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}/g,
];

/** A second guard after the backend's: hides secret looking values. */
export function hideSecrets(text: string): string {
  let out = text;
  for (const re of SECRETS) out = out.replace(re, "[hidden]");
  return out.replace(/\b([A-Z0-9_]*(?:API[_-]?KEY|SECRET|TOKEN|PASSWORD|PASSWD)[A-Z0-9_]*)(\s*[:=]\s*)[^\s'"]{8,}/gi, "$1$2[hidden]");
}

/** What goes to Claude: each skill's body in a marked block, then the message. Bounded in total. */
export function withSkills(text: string, bodies: Array<{ name: string; body: string }>): string {
  if (!bodies.length) return text;
  let left = SKILL_WIRE_CHARS;
  const blocks: string[] = [];
  for (const b of bodies) {
    const body = hideSecrets(b.body);
    const take = body.slice(0, Math.max(0, left));
    left -= take.length;
    blocks.push(`<skill name="${b.name.replace(/"/g, "")}">\n${take}${take.length < body.length ? "\n[cut to keep the message small]" : ""}\n</skill>`);
    if (left <= 0) break;
  }
  return `${blocks.join("\n\n")}\n\nFollow the skill above for this request.\n\n${text}`;
}

/** What the transcript shows for the person's message: the skill names, then their words. */
export function shownWithSkills(text: string, names: string[]): string {
  return names.length ? `${names.map((n) => `Skill: ${n}`).join("  ")}\n\n${text}` : text;
}

const LACKS = /\b(?:don't|do not|doesn't|does not|cannot|can't|unable to|no)\b[^.\n]{0,60}\b(?:access|tool|tools|connector|integration|server|connected|available)\b/i;

/** "Add <server>?" after a reply that says a tool is missing and names a server that is installed but not in this
 *  chat. Null when the reply does not clearly say so. */
export function missingServerOffer(reply: string, inv: Inventory, added: string[], mode: StartupMode): string | null {
  if (mode !== "smart" || !LACKS.test(reply)) return null;
  const words = reply.toLowerCase();
  const candidates = inv.servers
    .filter((s) => !added.includes(s.name) && s.status !== "failed")
    .map((s) => ({ s, short: s.name.replace(/^claude\.ai\s+/i, "").replace(/^plugin:[^:]+:/i, "").toLowerCase() }))
    .filter(({ short }) => short.length >= 3 && new RegExp(`\\b${short.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`).test(words));
  if (candidates.length === 1) return candidates[0].s.name;
  // The same service from several places (a claude.ai connector and plugin copies): offer the one that works.
  const working = candidates.filter((c) => c.s.status === "connected");
  return working.length === 1 ? working[0].s.name : null;
}
