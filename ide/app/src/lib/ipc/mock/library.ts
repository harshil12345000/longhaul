// Browser mock for the Library page. Answers `library_list`, `library_set_enabled` and
// `library_new_skill` with a realistic set for the made up Tideline project: personal and project skills,
// skills that come with plugins, installed Claude Code plugins, MCP connectors and subagent definitions.
// Scenarios from `?mock=`: `empty` (nothing installed), `error` (every call fails), anything else is the demo.
// The real backend reads the same folders read only.
import { isTauri, registerMock } from "../index";
import { MOCK_REPO } from "./shell";
import { applyToggle, skillDir } from "../../../views/library/library.logic";
import type { LibItem, LibKind, Library } from "../../../views/library/library.logic";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
function fail(): never {
  throw new Error("The Longhaul backend did not answer.");
}

const ROOT = MOCK_REPO;
const HOME = "C:/Users/you";
const CACHE = `${HOME}/.claude/plugins/cache`;

const skill = (name: string, description: string, scope: LibItem["scope"], plugin?: string): LibItem => ({
  id: name,
  kind: "skill",
  name,
  description,
  scope,
  plugin,
  path:
    scope === "plugin"
      ? `${CACHE}/${plugin}/skills/${name}/SKILL.md`
      : `${skillDir(scope === "project" ? "project" : "user", name, ROOT, HOME)}/SKILL.md`,
  enabled: true,
});

const SKILLS: LibItem[] = [
  skill("time-zone-rules", "Streaks count the user's local day and dates are stored in UTC. Use before touching dates or streaks.", "project"),
  skill("plan-a-night-run", "Turn a goal into tasks with a runnable check each, ready for a long unattended run.", "project"),
  skill("ui-checks", "Screenshot a page at phone and desktop widths and check spacing, contrast and clipped text.", "project"),
  skill("verify", "Run the real checks (npm run check) before saying a change is done.", "project"),
  skill("review-a-diff", "Read a diff for bugs, missing tests and unclear names, and say what to fix first.", "project"),
  skill("frontend-design", "Build distinctive, production grade interfaces that avoid generic AI looks.", "user"),
  skill("write-tests-first", "Write a failing test that shows the bug before changing code, then make it pass.", "user"),
  skill("commit-message", "Write a short, specific commit message from the staged diff.", "user"),
  skill("explain-like-a-teammate", "Explain a change to a non engineer in five sentences or fewer.", "user"),
  skill("pdf", "Read, fill and merge PDF files, and pull tables out of them.", "user"),
  skill("code-review", "Review a diff for bugs, missing tests and unclear names before it ships.", "plugin", "pr-review-toolkit"),
  skill("security-review", "Check a change for secrets, injection and unsafe input handling.", "plugin", "security-guidance"),
];

const plugin = (name: string, market: string, description: string, version: string, contents: string, enabled = true): LibItem => ({
  id: `${name}@${market}`,
  kind: "plugin",
  name,
  description,
  scope: "user",
  version,
  contents,
  path: `${CACHE}/${name}/.claude-plugin/plugin.json`,
  enabled,
});

const PLUGINS: LibItem[] = [
  plugin("pr-review-toolkit", "claude-plugins-official", "Review agents for comments, tests, types and silent failures.", "1.4.0", "2 skills, 6 agents"),
  plugin("commit-commands", "claude-plugins-official", "Commit, push and open a pull request in one step.", "1.1.2", "3 commands"),
  plugin("security-guidance", "claude-plugins-official", "Warns about risky patterns while the agent edits files.", "0.9.0", "1 skill, 1 hook"),
  plugin("feature-dev", "claude-plugins-official", "A guided feature workflow: explore, plan, build, review.", "2.0.1", "1 command, 3 agents"),
  plugin("frontend-design", "claude-plugins-official", "Design guidance for interfaces that look made with care.", "1.0.3", "1 skill"),
  plugin("explanatory-output-style", "claude-plugins-official", "Agents explain their choices as they work.", "1.0.0", "1 hook", false),
];

const connector = (name: string, description: string, scope: LibItem["scope"], transport: "stdio" | "http", endpoint: string, status: LibItem["status"], enabled = true): LibItem => ({
  id: name,
  kind: "connector",
  name,
  description,
  scope,
  transport,
  endpoint,
  status,
  path: scope === "project" ? `${ROOT}/.mcp.json` : `${HOME}/.claude.json`,
  enabled,
});

const CONNECTORS: LibItem[] = [
  connector("playwright", "Drive a real browser: open pages, click, type and take screenshots.", "project", "stdio", "npx @playwright/mcp@latest", "connected"),
  connector("sqlite-dev", "Read only queries against the local data/dev.db with made up users.", "project", "stdio", "npx -y mcp-server-sqlite data/dev.db", "connected"),
  connector("github", "Issues, pull requests and code search on GitHub.", "user", "http", "https://api.githubcopilot.com/mcp/", "connected"),
  connector("linear", "Read and update issues in Linear.", "user", "http", "https://mcp.linear.app/sse", "needs_sign_in"),
  connector("sentry", "Look up errors and stack traces. Not set up: nothing is deployed yet.", "user", "http", "https://mcp.sentry.dev/mcp", "failed", false),
  connector("context7", "Up to date docs for libraries, fetched on demand.", "user", "stdio", "npx -y @upstash/context7-mcp", "connected"),
];

const agent = (name: string, description: string, scope: LibItem["scope"], model: string, tools: string, plugin?: string): LibItem => ({
  id: name,
  kind: "agent",
  name,
  description,
  scope,
  model,
  tools,
  plugin,
  path: scope === "project" ? `${ROOT}/.claude/agents/${name}.md` : scope === "plugin" ? `${CACHE}/${plugin}/agents/${name}.md` : `${HOME}/.claude/agents/${name}.md`,
  enabled: true,
});

const AGENTS: LibItem[] = [
  agent("test-writer", "Writes and runs Vitest cases for one module at a time, red first.", "project", "Sonnet", "Read, Edit, Bash"),
  agent("ui-judge", "Looks at screenshots blind and says whether the page reads clearly at every width.", "project", "Opus", "Read"),
  agent("date-checker", "Checks date and time zone code against the rules in docs/decisions.", "project", "Opus", "Read, Grep, Bash"),
  agent("code-reviewer", "Reviews a diff for bugs and missing tests; never edits.", "user", "Opus", "Read, Grep"),
  agent("researcher", "Finds facts in docs and the codebase and cites where each came from.", "user", "Haiku", "Read, Grep, WebFetch"),
  agent("type-design-analyzer", "Checks new types for invariants and clear names.", "plugin", "Sonnet", "all", "pr-review-toolkit"),
];

let lib: Library = {
  project: "tideline",
  root: ROOT,
  home: HOME,
  settingsPath: `${ROOT}/.claude/settings.local.json`,
  skills: scenario === "empty" ? [] : SKILLS,
  plugins: scenario === "empty" ? [] : PLUGINS,
  connectors: scenario === "empty" ? [] : CONNECTORS,
  agents: scenario === "empty" ? [] : AGENTS,
};
/** What the project's .claude/settings.local.json would hold after the toggles. */
let settings: Record<string, unknown> = { permissions: { deny: ["mcp__sentry"] }, enabledPlugins: { "explanatory-output-style@claude-plugins-official": false } };

const LIST: Record<LibKind, keyof Pick<Library, "skills" | "plugins" | "connectors" | "agents">> = { skill: "skills", plugin: "plugins", connector: "connectors", agent: "agents" };

queueMicrotask(() => {
  if (isTauri) return; // the real app never answers from this file
  registerMock("library_list", async (a): Promise<Library> => {
    // `?mock=slow` holds the answer so the loading skeleton can be seen and tested.
    await wait(scenario === "slow" ? 2500 : 20);
    if (scenario === "error") fail();
    return { ...lib, project: String(a.project || lib.project) };
  });
  registerMock("library_set_enabled", async (a): Promise<LibItem> => {
    await wait(160);
    if (scenario === "error") fail();
    const kind = a.kind as LibKind;
    const key = LIST[kind];
    const it = lib[key].find((i) => i.id === a.id);
    if (!it) throw new Error("That item is no longer installed.");
    settings = applyToggle(settings, it, !!a.enabled);
    const next = { ...it, enabled: !!a.enabled };
    lib = { ...lib, [key]: lib[key].map((i) => (i.id === it.id ? next : i)) };
    return next;
  });
  registerMock("library_new_skill", async (a): Promise<LibItem> => {
    await wait(200);
    if (scenario === "error") fail();
    const scope = a.scope === "user" ? "user" : "project";
    const name = String(a.name);
    if (lib.skills.some((s) => s.id === name)) throw new Error(`A skill named ${name} already exists.`);
    const it = skill(name, String(a.description), scope);
    lib = { ...lib, skills: [...lib.skills, it] };
    return it;
  });
});
