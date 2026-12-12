// The composer's `/` menu: what it lists, how it ranks, and what choosing an entry does. Pure and
// erasable TypeScript, tested by slash.logic.test.ts.
//
// It lists Longhaul's own commands, the Claude Code commands that pass through, and the owner's skills, commands
// and agents from the Library scan (user, project and plugin). The scan is cached by the backend and warmed when
// the app starts and when a project opens, so the menu is full the moment `/` is typed.
//
// Choosing a skill: in Smart or Slim startup the CLI holds no skill descriptions, so Longhaul puts a chip above the
// input and sends the skill's SKILL.md (bounded, secrets hidden) with the next message. With Load everything the
// CLI knows every skill, so `/name` goes in as text and the CLI runs it itself. Built in commands are never
// treated as skills.
import { CLI_COMMANDS, SLASH_COMMANDS } from "./chat.logic.ts";

export type SlashKind = "longhaul" | "cli" | "skill" | "command" | "agent";
export type StartupMode = "smart" | "slim" | "full";

export interface SlashItem {
  /** The skill, command or agent name. */
  name: string;
  /** What `/` types for the CLI: `plugin:name` for a plugin's skill or command, else the name. */
  insert: string;
  /** One line description. */
  hint: string;
  kind: SlashKind;
  /** Plain words for where it comes from: "Built in", "Yours", "This project", "pstack plugin". */
  where: string;
  takesArg: boolean;
}

export const KIND_LABEL: Record<SlashKind, string> = { longhaul: "Longhaul", cli: "Claude Code", skill: "Skill", command: "Command", agent: "Agent" };
const KIND_RANK: Record<SlashKind, number> = { longhaul: 0, cli: 1, skill: 2, command: 3, agent: 4 };

/** Longhaul's commands and the CLI commands that pass through. */
export function builtins(): SlashItem[] {
  return [
    ...SLASH_COMMANDS.map((c) => ({ name: c.name, insert: c.name, hint: c.hint, kind: "longhaul" as const, where: "Built in", takesArg: c.takesArg })),
    ...CLI_COMMANDS.map((c) => ({ name: c.name, insert: c.name, hint: c.hint, kind: "cli" as const, where: "Built in", takesArg: c.takesArg })),
  ];
}

/** Names `/` must never treat as a skill (`/compact`, `/clear`, ...). */
export const BUILTIN_NAMES: ReadonlySet<string> = new Set(builtins().map((b) => b.name.toLowerCase()));

const str = (v: unknown): string => (typeof v === "string" ? v : "");

function whereOf(scope: string, plugin: string): string {
  if (plugin) return `${plugin} plugin`;
  return scope === "project" ? "This project" : "Yours";
}

/** The owner's skills, commands and agents from `library_list` (the Rust `{ items }` answer or the demo's
 *  `{ skills, agents }`). Items turned off for this project are left out. Names only, never file contents. */
export function slashLibrary(raw: unknown): SlashItem[] {
  if (!raw || typeof raw !== "object") return [];
  const o = raw as Record<string, unknown>;
  const rows: Array<Record<string, unknown>> = Array.isArray(o.items)
    ? (o.items as Array<Record<string, unknown>>)
    : [
        ...((Array.isArray(o.skills) ? o.skills : []) as Array<Record<string, unknown>>).map((x) => ({ ...x, kind: "skill", source: x.plugin })),
        ...((Array.isArray(o.commands) ? o.commands : []) as Array<Record<string, unknown>>).map((x) => ({ ...x, kind: "command", source: x.plugin })),
        ...((Array.isArray(o.agents) ? o.agents : []) as Array<Record<string, unknown>>).map((x) => ({ ...x, kind: "agent", source: x.plugin })),
      ];
  const out: SlashItem[] = [];
  const seen = new Set<string>();
  for (const x of rows) {
    if (!x || typeof x !== "object" || x.enabled === false) continue;
    const kind = x.kind;
    if (kind !== "skill" && kind !== "command" && kind !== "agent") continue;
    const name = str(x.name).trim();
    if (!name || /\s/.test(name)) continue;
    const plugin = str(x.source).trim();
    const insert = plugin && kind !== "agent" ? `${plugin}:${name}` : name;
    const key = `${kind}:${insert}`;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({ name, insert, hint: str(x.description).replace(/\s+/g, " ").trim().slice(0, 300), kind, where: whereOf(str(x.scope), plugin), takesArg: false });
  }
  return out;
}

/** The text after `/` while the menu is open (the whole input is `/word`), else null. */
export function slashQuery(text: string): string | null {
  const m = text.match(/^\/([\w:.-]*)$/);
  return m ? m[1] : null;
}

function score(it: SlashItem, q: string): number | null {
  if (!q) return 0;
  const n = it.name.toLowerCase();
  const ins = it.insert.toLowerCase();
  if (n === q || ins === q) return 0;
  if (n.startsWith(q) || ins.startsWith(q)) return 1;
  if (new RegExp(`[-_:.]${q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`).test(ins)) return 2;
  if (ins.includes(q)) return 3;
  const words = q.split(/[-_:.]+/).filter((w) => w.length > 1);
  const hay = `${ins} ${it.hint.toLowerCase()}`;
  if (words.length && words.every((w) => hay.includes(w))) return 5;
  return null;
}

/** The menu for query `q`: best match first (exact, starts with, word start, contains, description), then built
 *  in before skills, commands and agents, then shorter and A to Z. A library entry with a built in's name is left
 *  out (the built in wins, so `/compact` stays a command). */
export function rankSlash(all: readonly SlashItem[], q: string, max = 60): SlashItem[] {
  const query = q.toLowerCase();
  const scored: Array<{ it: SlashItem; s: number }> = [];
  const seen = new Set<string>();
  for (const it of all) {
    if (it.kind !== "longhaul" && it.kind !== "cli" && BUILTIN_NAMES.has(it.insert.toLowerCase())) continue;
    const key = `${it.kind === "agent" ? "a" : "c"}:${it.insert.toLowerCase()}`;
    if (seen.has(key)) continue;
    const s = score(it, query);
    if (s === null) continue;
    seen.add(key);
    scored.push({ it, s });
  }
  const order = new Map(all.map((it, i) => [it, i]));
  scored.sort((a, b) => {
    const kind = KIND_RANK[a.it.kind] - KIND_RANK[b.it.kind];
    // Nothing typed: built ins in their own order, then the library A to Z.
    if (!query) return kind || (a.it.kind === "longhaul" || a.it.kind === "cli" ? order.get(a.it)! - order.get(b.it)! : a.it.insert.localeCompare(b.it.insert));
    return a.s - b.s || kind || a.it.insert.length - b.it.insert.length || a.it.insert.localeCompare(b.it.insert);
  });
  return scored.slice(0, max).map((x) => x.it);
}

/** The whole menu for the composer text, or null when it is closed. */
export function slashMenu(text: string, library: readonly SlashItem[], max = 60): SlashItem[] | null {
  const q = slashQuery(text);
  return q === null ? null : rankSlash([...builtins(), ...library], q, max);
}

export type SlashAction =
  /** A chip above the input; the SKILL.md goes in with the next message. */
  | { kind: "chip"; skill: string }
  /** Text in the input, the person goes on typing. */
  | { kind: "text"; text: string }
  /** A Longhaul command that runs now. */
  | { kind: "command"; text: string };

/** What choosing `it` does in a chat that starts in `startup` mode. */
export function slashAction(it: SlashItem, startup: StartupMode): SlashAction {
  switch (it.kind) {
    case "skill":
      return startup === "full" ? { kind: "text", text: `/${it.insert} ` } : { kind: "chip", skill: it.name };
    case "agent":
      return { kind: "text", text: `Use the ${it.name} agent: ` };
    case "command":
    case "cli":
      return { kind: "text", text: `/${it.insert} ` };
    case "longhaul":
      return it.takesArg ? { kind: "text", text: `/${it.name} ` } : { kind: "command", text: `/${it.name}` };
  }
}

/** The tag a row shows: "Skill · pstack plugin", "Claude Code". */
export function slashTag(it: SlashItem): string {
  return it.kind === "longhaul" || it.kind === "cli" ? KIND_LABEL[it.kind] : `${KIND_LABEL[it.kind]} · ${it.where}`;
}
