# Skill chain and the install registry

## Purpose

This file says which skills and tools Longhaul calls for which kind of task, who wins when two of them disagree, how third party tools are installed and tracked, and who owns each hook point. Load it at intake (to build the toolchain list) and when a unit starts that needs a design, marketing or copy helper. Longhaul works without any of the third party tools. Each one only adds a stronger check or a better start.

**Assumption this encodes:** the listed tools do their jobs well and conflict in known ways, which were found by reading their rules, not by running them together. Re test the conflicts when versions change.

## 1. Precedence (highest first)

1. **The user's brief, the frozen charter, and the repo's own design system and rules.** Pinned fonts, palettes and banned looks win. A repo's rules file (`AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, linter config) wins over Longhaul defaults. Keep the stricter rule.
2. **The project's own `PRODUCT.md`, `DESIGN.md` and the run's taste profile.**
3. **Deterministic gates.** They veto every generator and cannot be waived by a model: the detector, the copy rules, axe, the repo's formatter and linter, the render gate. A waiver needs a written reason and appears in the report.
4. **Surface class decides the generator.**
   - **App UI and dashboards:** use **impeccable** to steer, if installed.
   - **Marketing or company site with no design system:** use **taste-skill** to classify and deal, and impeccable to judge. Its page kind limits (for example no effects for a cafe) stay as a veto.
   - **Not taste-skill for app UI.** Its kit is tied to its own HTML classes and its rules (one section per screen, no captions, a very neutral palette) clash with a dense product.
5. **Copy** follows its own order: truth of claims first (no invented stats, reviews or figures), then the repo's writing rules, then the product marketing context voice, then the generator's copy lint, then marketing skill style. If a repo bans dashes as punctuation, that is stricter than the marketing skills' own dash rule, so the repo rule wins and Longhaul's own small lint enforces it.

## 2. Chains by task type

**UI work**
intake, load taste profile, lanes with seeds from real sources (`design-lanes.md`), a direction contract in the brief (thesis, own world, story, first viewport, form, finish; kept in the brief, never in shipped files), lane build with typeset, layout and colorize helpers as needed, detector on source and on the served URL, a critic pass (judge A), a different family judge on screenshots only (judge B), pairwise, integrator, a polish pass, a copy pass over every state (errors, empty, success) plus the detector copy rules, the gate, then the debate gate.

**Marketing site**
product marketing context first (auto drafted from the repo, assumptions marked), taste-skill classify and deal (one layout and palette per lane), then copywriting and copy-editing, SEO audit, schema, site architecture and CRO by routing, then detector and critique, judges, debate gate. See `marketing.md`.

**Marketing work with no design** (an SEO audit, copy for an existing page)
Marketing skills only. Run the detector only if a page is touched.

**Backend or code**
The builder prompt carries the lean code ladder (section 5). The style gate runs after every unit. Reviewers use the review format in `code-quality.md`: matches existing patterns, formatter and linter and typecheck and tests green, diff inside task scope. No design tools load.

**Research**
Read only: browser research rules in `design-research.md`, optional teardown in `teardown.md`. Output is notes with sources. No tool installs.

"Impeccable copy": impeccable has no command named `copy`. The working assumption here is its `clarify` command (rewrites unclear copy) plus the detector's copy rules. If the user meant something else, they say so at intake.

## 3. The install registry

Rules for every row:

- **Ask at init. Never install silently.** Installs run in an interactive session, before the go, after an explicit yes. Nothing is installed during an unattended run.
- Record each one in `state.json` `toolchain`: tool, version, path and a hash of the entry file (`lh.mjs config set toolchain '[{"tool":"...","version":"...","path":"...","entry_sha256":"..."}]'`, allowed before the charter freeze only). `scripts/toolchain-check.mjs` compares at the start of each epoch, because plugin updates and `@latest` can change behaviour mid run.
- Pin a version. Never run `@latest` unattended.
- Commands below are from reading each project's README. Recheck against the README before running, since these projects change fast.

| Tool | Command | Init rule |
|---|---|---|
| diagram-design | `npx skills add cathrynlavery/diagram-design`, or in Claude Code `/plugin marketplace add cathrynlavery/diagram-design` then `/plugin install diagram-design@diagram-design` | Optional. Ask. The method is already in `diagrams.md`, so the report works without it. Its checks need Python and Playwright with Chromium |
| marketingskills | `npx skills add coreyhaines31/marketingskills --skill product-marketing seo-audit copywriting cro` (a subset; list with `--list`). Plugin form: `claude plugin marketplace add coreyhaines31/marketingskills` then `claude plugin install marketing-skills@marketingskills` | Ask. Install a subset only, since all 53 skills crowd the skill listing. Pin a version, since v2.0 renamed 17 skills |
| taste-skill | `/plugin marketplace add Leonxlnx/taste-skill` then `/plugin install taste-skill@taste-skill`, or `npx skills add https://github.com/Leonxlnx/taste-skill --skill "design-taste-frontend"` | Ask only if the task includes a marketing site. Needs Node 22 or newer and Chrome or Edge. Do not enable its Stop hook. Call its `gate.mjs` explicitly |
| impeccable | `npx impeccable install --providers=claude --scope=project`, or `/plugin marketplace add pbakaus/impeccable`, then `/impeccable init` and `/impeccable hooks on` | Ask. Project scope only. Run `init` during intake with answers inferred from the repo and labelled as inferred. `npx impeccable detect <dir>` can run alone with a pinned version |
| ponytail | `/plugin marketplace add DietrichGebert/ponytail` then `/plugin install ponytail@ponytail`. Uninstall: `node scripts/uninstall.js` then `/plugin remove ponytail` | Not installed by default. Its rules are copied into builder briefs. If the user already has it, set `PONYTAIL_SUBAGENT_MATCHER` so only builder agents get it |
| paperclip | `npx paperclipai@latest onboard --yes` (first run), `npx paperclipai run` (later) | Ask only if the dashboard answer is yes. Replace `@latest` with a pinned version. Node 24.11 or newer. Telemetry off. Loopback only. See `dashboard.md` |

## 4. Hook ownership: one owner per hook point

Plugins can add hooks. Two owners on one hook point can block each other or loop. Longhaul owns these points for the whole run:

| Hook point | Owner | Script | What it does |
|---|---|---|---|
| PostToolUse | Longhaul | `heartbeat-hook.mjs` | Writes `heartbeat.json` only |
| Stop | Longhaul | `stop-gate.mjs` | Blocks stopping unless the run is in a terminal state (never twice in a row, capped) |
| PreToolUse | Longhaul | `guard.mjs` | Enforces autonomy level, frozen paths and outward action rules |
| PreCompact and SessionStart (compact) | Longhaul | `precompact-note.mjs` | Prints the resume capsule |

Rules for plugin hooks:

- **Do not let a plugin own Stop.** Do not enable taste-skill's Stop hook. Call its gate script explicitly as a unit check. Impeccable's own Stop pass and post edit reminders are off by default in the run, because its post edit hooks remind rather than block, and a second Stop hook can fight Longhaul's stop gate. Whether the two can coexist is **unverified**.
- A plugin may add a PostToolUse hook only if it never writes `heartbeat.json`, never blocks, and finishes fast. Prefer calling the tool as a unit check over hooking it.
- A plugin PreToolUse hook may only add blocks, never allow what `guard.mjs` blocks.
- At init, `toolchain-check.mjs` lists every hook from every installed plugin and the user's settings. If two hooks share a point with Longhaul's, show the user and ask. The default is to disable the other one for the run.
- The repo's own hooks (for example a repo guard) stay. They are another gate. Longhaul never assumes it is the only one.

## 5. The lean code ladder (for builder prompts)

About 15 lines, in Longhaul's own words, derived from the ponytail idea. Read the task and the affected code. List every place the change must reach (callers, tests, fixtures, config, exports). Then climb: does it need to exist, reuse a helper, use the standard library, use an installed dependency, a one liner, else the minimum code. Stop at the first rung that fully works. Never cut: validation at trust boundaries, error handling that prevents data loss, security, accessibility, and anything the user asked for. Deliberate shortcuts get a `shortcut: <limit>, <when to upgrade>` comment. The report collects them as a debt ledger. Every builder reply ends with "Skipped or not checked".
