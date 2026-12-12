// Library page logic: the item shapes, search, grouping, the New skill template, and the exact change a toggle
// makes to the project's own settings file. Pure functions only (erasable TypeScript).

export type LibKind = "skill" | "plugin" | "connector" | "agent";
/** Where it lives: the project's .claude folder, the owner's ~/.claude, or inside an installed plugin. */
export type Scope = "project" | "user" | "plugin";
export type ConnectorStatus = "connected" | "needs_sign_in" | "failed" | "unknown";

export interface LibItem {
  /** Unique per kind: the skill or agent name, `plugin@marketplace`, or the MCP server name. */
  id: string;
  kind: LibKind;
  name: string;
  description: string;
  scope: Scope;
  /** The file Open shows: SKILL.md, the agent .md, the plugin's plugin.json, or the MCP config file. */
  path: string;
  /** On for this project. */
  enabled: boolean;
  /** Plugin that ships it (scope "plugin"). */
  plugin?: string;
  version?: string;
  /** Plugins: what they contain, for example "3 skills, 2 commands". */
  contents?: string;
  /** Connectors: "stdio" or "http", the command or URL, and whether it answers. */
  transport?: "stdio" | "http";
  endpoint?: string;
  status?: ConnectorStatus;
  /** Agents: the model it runs on, and how many tools it may use ("all" when unrestricted). */
  model?: string;
  tools?: string;
}

export interface Library {
  project: string;
  /** Plain words about anything that could not be read or checked (from the backend). */
  notes?: string[];
  /** Connector states come from a check in this run of the app. */
  connectorsChecked?: boolean;
  /** When the shown connector states were checked (epoch ms), null when never. */
  checkedMs?: number | null;
  /** How long the backend took and where the file part came from (`memory`, `disk`, `scan`). */
  tookMs?: number;
  cache?: string;
  /** Absolute project folder and home folder, to show paths short ("~/.claude/..."). */
  root: string;
  home: string;
  /** Absolute path of the project's personal settings file (.claude/settings.local.json), the only file a toggle writes. */
  settingsPath: string;
  skills: LibItem[];
  plugins: LibItem[];
  connectors: LibItem[];
  agents: LibItem[];
}

export type TabId = "skills" | "plugins" | "connectors" | "agents";
export const TAB_KIND: Record<TabId, LibKind> = { skills: "skill", plugins: "plugin", connectors: "connector", agents: "agent" };

export const SCOPE_LABEL: Record<Scope, string> = { project: "This project", user: "All my projects", plugin: "From a plugin" };
export const SCOPE_SHORT: Record<Scope, string> = { project: "Project", user: "You", plugin: "Plugin" };

export const STATUS_WORDS: Record<ConnectorStatus, string> = {
  connected: "Connected",
  needs_sign_in: "Needs sign in",
  failed: "Not reachable",
  unknown: "Not checked",
};

export const KIND_WORD: Record<LibKind, string> = { skill: "skill", plugin: "plugin", connector: "connector", agent: "agent" };

/** Every word of the query must appear in the name, description, plugin or endpoint. */
export function matchesQuery(it: LibItem, query: string): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return true;
  const hay = [it.name, it.description, it.plugin ?? "", it.endpoint ?? "", it.model ?? ""].join(" ").toLowerCase();
  return words.every((w) => hay.includes(w));
}

export interface Group {
  scope: Scope;
  label: string;
  items: LibItem[];
}

/** Project first (it is what this project adds), then the owner's, then plugin provided; names A to Z inside. */
export function groupByScope(items: readonly LibItem[]): Group[] {
  const order: Scope[] = ["project", "user", "plugin"];
  return order
    .map((scope) => ({ scope, label: SCOPE_LABEL[scope], items: items.filter((i) => i.scope === scope).sort((a, b) => a.name.localeCompare(b.name)) }))
    .filter((g) => g.items.length > 0);
}

// ---------------------------------------------------------------- New skill

/** A skill name as Claude Code expects it: lowercase letters, digits and single hyphens, up to 64 characters. */
export function skillNameError(name: string, taken: readonly string[] = []): string | null {
  if (!name) return "Give it a name.";
  if (name.length > 64) return "Keep it under 64 characters.";
  if (!/^[a-z][a-z0-9-]*$/.test(name)) return "Use lowercase letters, numbers and hyphens, starting with a letter.";
  if (/--/.test(name) || name.endsWith("-")) return "No double or trailing hyphens.";
  if (taken.includes(name)) return "A skill with this name already exists here.";
  return null;
}

/** "Review Checkout copy!" to "review-checkout-copy". */
export function slugify(text: string): string {
  return text
    .toLowerCase()
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .replace(/[^\p{L}\p{N}]+/gu, "-")
    .replace(/[^a-z0-9-]/g, "")
    .replace(/-+/g, "-")
    .replace(/^-|-$/g, "")
    .replace(/^[0-9-]+/, "")
    .slice(0, 64)
    .replace(/-$/, "");
}

const YAML_NEEDS_QUOTES = /[:#{}[\],&*!|>'"%@`]|^\s|\s$|^(true|false|null|yes|no)$/i;

function yamlString(s: string): string {
  const one = s.replace(/\s+/g, " ").trim();
  return YAML_NEEDS_QUOTES.test(one) ? JSON.stringify(one) : one;
}

/** The starting body the dialog shows. */
export function skillTemplate(title: string): string {
  return [
    `# ${title || "My skill"}`,
    "",
    "## When to use",
    "",
    "Describe the situations where an agent should load this skill.",
    "",
    "## Steps",
    "",
    "1. First thing to do.",
    "2. How to check it worked.",
    "",
    "## Rules",
    "",
    "- Something the agent must always or never do.",
    "",
  ].join("\n");
}

/** The SKILL.md file: YAML front matter with name and description, then the body. */
export function skillFile(name: string, description: string, body: string): string {
  const text = body.replace(/\r\n/g, "\n").trimEnd();
  return `---\nname: ${name}\ndescription: ${yamlString(description)}\n---\n\n${text}\n`;
}

/** Folder of a new skill. `home` and `root` are absolute; the result uses forward slashes. */
export function skillDir(scope: "project" | "user", name: string, root: string, home: string): string {
  const base = (scope === "project" ? root : home).replace(/\\/g, "/").replace(/\/+$/, "");
  return `${base}/.claude/skills/${name}`;
}

/** Reads `name` and `description` from a SKILL.md or agent .md front matter (simple `key: value` lines). */
export function frontMatter(text: string): Record<string, string> {
  const m = /^---\r?\n([\s\S]*?)\r?\n---/.exec(text);
  if (!m) return {};
  const out: Record<string, string> = {};
  for (const line of m[1].split(/\r?\n/)) {
    const kv = /^([A-Za-z][\w-]*):\s*(.*)$/.exec(line);
    if (!kv) continue;
    let v = kv[2].trim();
    if ((v.startsWith('"') && v.endsWith('"')) || (v.startsWith("'") && v.endsWith("'"))) {
      try {
        v = v.startsWith('"') ? JSON.parse(v) : v.slice(1, -1).replace(/''/g, "'");
      } catch {
        v = v.slice(1, -1);
      }
    }
    out[kv[1]] = v;
  }
  return out;
}

// ---------------------------------------------------------------- the project settings change

/** The permission rule that switches an item off for one project (plugins use enabledPlugins instead). */
// Rule formats checked against the Claude Code docs on 2026-12-11 (code.claude.com/docs/en/permissions):
// "`mcp__puppeteer` matches any tool provided by the `puppeteer` server", "Use `Agent(AgentName)` deny rules to
// control which subagents Claude can use", and "A `Skill(skill:<name>)` deny rule instead matches the skill under
// any of its names". Plugins: settings-reference, `enabledPlugins` "keyed by `plugin-name@marketplace-name`".
export function denyRule(it: Pick<LibItem, "kind" | "id">): string | null {
  if (it.kind === "connector") return `mcp__${it.id}`;
  if (it.kind === "skill") return `Skill(skill:${it.id})`;
  if (it.kind === "agent") return `Agent(${it.id})`;
  return null;
}

type Json = Record<string, unknown>;

/**
 * The new contents of the project's .claude/settings.local.json (personal, kept out of git) after turning `it` on or off. Keeps every other key.
 * Plugins: `enabledPlugins["name@marketplace"] = on`. Everything else: add or remove one `permissions.deny` rule.
 */
export function applyToggle(settings: Json, it: Pick<LibItem, "kind" | "id">, on: boolean): Json {
  const next: Json = { ...settings };
  if (it.kind === "plugin") {
    const ep = { ...((settings.enabledPlugins as Json | undefined) ?? {}) };
    ep[it.id] = on;
    next.enabledPlugins = ep;
    return next;
  }
  const rule = denyRule(it)!;
  const perms: Json = { ...((settings.permissions as Json | undefined) ?? {}) };
  const deny = ((perms.deny as string[] | undefined) ?? []).filter((r) => r !== rule);
  if (!on) deny.push(rule);
  if (deny.length) perms.deny = deny;
  else delete perms.deny;
  if (Object.keys(perms).length) next.permissions = perms;
  else delete next.permissions;
  return next;
}

/** One line describing the change, shown in the confirm dialog, for example `"permissions.deny" gets "mcp__github"`. */
export function changeLine(it: Pick<LibItem, "kind" | "id">, on: boolean): string {
  if (it.kind === "plugin") return `"enabledPlugins": { "${it.id}": ${on} }`;
  const rule = denyRule(it)!;
  return on ? `remove "${rule}" from "permissions.deny"` : `"permissions": { "deny": ["${rule}"] }`;
}

/** Counts for the tab badges. */
export function counts(lib: Library | null): Record<TabId, number> {
  return {
    skills: lib?.skills.length ?? 0,
    plugins: lib?.plugins.length ?? 0,
    connectors: lib?.connectors.length ?? 0,
    agents: lib?.agents.length ?? 0,
  };
}

// ---------------------------------------------------------------- the backend answer

const s = (v: unknown): string => (typeof v === "string" ? v : "");
const RUST_STATUS: Record<string, ConnectorStatus> = { connected: "connected", needs_login: "needs_sign_in", failed: "failed", not_configured: "failed", unknown: "unknown" };
const SCOPES: Scope[] = ["project", "user", "plugin"];

/** One Rust `LibraryItem` as a page row (commands are left to the `/` menu). */
export function rowFromRust(x: Record<string, unknown>, counts: Map<string, string> = new Map()): LibItem | null {
  const kind = x.kind;
  if (kind !== "skill" && kind !== "plugin" && kind !== "connector" && kind !== "agent") return null;
  const name = s(x.name).trim();
  if (!name) return null;
  // Already a page row (the demo mock answers in the page shape).
  if (!("source" in x) && typeof x.id === "string" && typeof x.enabled === "boolean") return x as unknown as LibItem;
  const scope = SCOPES.includes(x.scope as Scope) ? (x.scope as Scope) : "user";
  const plugin = s(x.source) || undefined;
  const it: LibItem = {
    id: s(x.id) || name,
    kind,
    name,
    description: s(x.description) || (kind === "connector" && x.status === "not_configured" ? "Not configured" : ""),
    scope: kind === "plugin" ? "user" : scope,
    path: s(x.path),
    enabled: x.enabled !== false,
    ...(plugin && kind !== "plugin" ? { plugin } : {}),
  };
  if (kind === "connector") it.status = RUST_STATUS[s(x.status)] ?? "unknown";
  if (kind === "plugin") {
    it.path = it.path ? `${it.path.replace(/\/+$/, "")}/.claude-plugin/plugin.json` : "";
    const c = counts.get(name);
    if (c) it.contents = c;
  }
  return it;
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** The page's Library from `library_list`: the Rust `{ items, ... }` answer, or already the page shape (the demo
 *  mock). `project` names the project in plain words. */
export function toPageLibrary(raw: unknown, project: string): Library {
  const o = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  if (Array.isArray(o.skills)) return { ...(o as unknown as Library), project: s(o.project) || project };
  const items = Array.isArray(o.items) ? (o.items as Array<Record<string, unknown>>).filter((x) => x && typeof x === "object") : [];
  // "3 skills, 2 commands" per plugin, from the items it ships.
  const per = new Map<string, Record<string, number>>();
  for (const x of items) {
    const src = s(x.source);
    if (!src || x.kind === "plugin" || x.kind === "connector") continue;
    const m = per.get(src) ?? {};
    m[s(x.kind)] = (m[s(x.kind)] ?? 0) + 1;
    per.set(src, m);
  }
  const counts = new Map([...per].map(([k, m]) => [k, Object.entries(m).map(([kind, n]) => plural(n, kind)).join(", ")]));
  const rows = items.map((x) => rowFromRust(x, counts)).filter((x): x is LibItem => !!x);
  const root = s(o.root);
  return {
    project,
    root,
    home: s(o.home),
    settingsPath: s(o.settings_path) || (root ? `${root}/.claude/settings.local.json` : ""),
    skills: rows.filter((r) => r.kind === "skill"),
    plugins: rows.filter((r) => r.kind === "plugin"),
    connectors: rows.filter((r) => r.kind === "connector"),
    agents: rows.filter((r) => r.kind === "agent"),
    notes: Array.isArray(o.notes) ? o.notes.filter((n): n is string => typeof n === "string") : [],
    connectorsChecked: o.connectors_checked === true,
    checkedMs: typeof o.connectors_checked_ms === "number" ? o.connectors_checked_ms : null,
    tookMs: typeof o.took_ms === "number" ? o.took_ms : undefined,
    cache: s(o.cache) || undefined,
  };
}

/** "Checked 4 min ago", "Not checked yet". */
export function checkedWords(ms: number | null | undefined, now: number): string {
  if (!ms) return "Not checked yet";
  const min = Math.max(0, Math.round((now - ms) / 60_000));
  if (min < 1) return "Checked just now";
  if (min < 60) return `Checked ${min} min ago`;
  const h = Math.round(min / 60);
  if (h < 48) return `Checked ${h} h ago`;
  return `Checked ${Math.round(h / 24)} days ago`;
}

/** The real reason in plain words, without the owner's home folder. */
export function plainError(e: unknown): string {
  const m = (e instanceof Error ? e.message : typeof e === "string" ? e : JSON.stringify(e ?? "")) || "No reason was given.";
  return m.replace(/[A-Z]:[\\/]Users[\\/][^\\/\s"']+/gi, "~").slice(0, 300);
}

/** Relative project path for display:"C:/dev/demo-shop/.claude/x" with root "C:/dev/demo-shop" gives ".claude/x". */
export function displayPath(path: string, root: string, home: string): string {
  const p = path.replace(/\\/g, "/");
  const r = root.replace(/\\/g, "/").replace(/\/+$/, "");
  const h = home.replace(/\\/g, "/").replace(/\/+$/, "");
  if (r && p.startsWith(r + "/")) return p.slice(r.length + 1);
  if (h && p.startsWith(h + "/")) return "~/" + p.slice(h.length + 1);
  return p;
}
