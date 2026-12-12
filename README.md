<p align="center">
  <img src="docs/assets/longhaul-mark.svg" alt="" width="72" height="72">
</p>

<h1 align="center">Longhaul</h1>

<p align="center"><strong>Built for long-horizon agents.</strong></p>

<p align="center">Longhaul plans first, works while you are away, and only keeps work that passed a check it could not edit.</p>

<p align="center">
  <a href="https://github.com/harshil12345000/longhaul/releases/latest">Download for Windows (macOS untested)</a> ·
  <a href="#the-longhaul-skill">Use the Claude Code skill</a> ·
  <a href="#what-is-real-today">What is real today</a>
</p>

<p align="center">
  <img src="docs/screenshots/chat-plan.png" alt="The Longhaul desktop app: a chat with Long-horizon on, showing a plan for a checked job. Each check says 'Fails now, as it should' and the Approve and start button is ready." width="100%">
</p>

<p align="center"><sub>Screenshots show the app's built-in demo, with a made up habit tracker called Tideline.</sub></p>

---

Longhaul comes in two parts. Use either one on its own.

| | What it is | Who it is for |
|---|---|---|
| **[The Longhaul skill](#the-longhaul-skill)** | A Claude Code skill. Type `/longhaul` and Claude Code runs a long job from a full written plan: deep questions first, a runnable check on every task, a debate after each milestone, durable state and a morning report. Plain prompts and Node scripts, nothing to build. | People who already live in Claude Code and want to try long, unattended runs. No full overnight run has been done yet. |
| **[The Longhaul IDE](#the-longhaul-ide)** | A desktop app for Windows, with an untested macOS build (Tauri, Svelte, Rust). A full chat client for Claude Code and Codex, plus a kernel that runs checked jobs: a task counts as done only when a check the model cannot edit passes, and failed work is rolled back. | People who want a calm place to run agents and see exactly what was checked. |

Both share one idea: **"done" is a command that passed, never a model's claim.**

---

## The Longhaul skill

A Claude Code skill for long, unattended work: hours up to a whole night. You spend your attention twice: once to approve the plan, once to read the report.

### Install

Needs Claude Code and Node 20 or newer. The core is plain Node and runs on macOS, Linux and Windows. The overnight helpers were tested on Windows only; see [What is not verified](skills/longhaul/README.md#what-is-not-verified).

```bash
git clone https://github.com/harshil12345000/longhaul.git
mkdir -p ~/.claude/skills
cp -r longhaul/skills/longhaul ~/.claude/skills/longhaul
```

On Windows PowerShell:

```powershell
git clone https://github.com/harshil12345000/longhaul.git
Copy-Item -Recurse longhaul\skills\longhaul $HOME\.claude\skills\longhaul
```

Copying the folder does not register any hook or the watchdog. At the go gate the skill walks you through both, and each needs your yes.

### Run it

Open Claude Code in your project and type:

```
/longhaul build the account settings page end to end, work overnight
```

It is not for small edits or one file fixes. For those, a plain prompt is faster and just as good.

### What it gives you

1. **Deep intake.** It reads your repo and its rules (AGENTS.md, CLAUDE.md, linters), then asks every hard question up front, office hours style. It also asks the run settings: heartbeat interval, autonomy level, budget, models, debate, taste references. After you say go, nothing blocks on you.
2. **A plan with runnable checks.** Parent tasks and subtasks, each with a goal and a command that proves it. A separate reviewer attacks the plan before you see it. You get a readiness score.
3. **Proof, not claims.** Only `lh unit verify` can mark a unit passed, and it records the command, exit code and output hash. Tests are written first and must fail for the right reason.
4. **Parallel design lanes.** UI work runs as several design directions in separate folders outside your repo, judged blind, then handed to one builder.
5. **The debate gate.** After each parent task, two agents on a different model from the builder argue about it from opposite angles, with evidence. A debate can add work. It can never turn a failed check into a pass.
6. **Durable by design.** State lives in files outside your repo (`~/.longhaul/<repo>/<session>/`). A heartbeat checks for stalls, a stop gate and an outside watchdog resume a dead run, and keep awake stops idle sleep (not a lid close).
7. **A morning report.** What was built, what was checked (command and exit code), what was not checked, what was parked for you, and every decision made on your behalf with how to undo it. With diagrams.

It never deploys, sends or spends. Questions only you can answer are parked with a default, and the run moves on.

Full guide, with an example session: [`skills/longhaul/README.md`](skills/longhaul/README.md).

---

## The Longhaul IDE

A desktop app for working with Claude Code and Codex in your own projects, on your own subscription. Day to day it is a complete chat client. When the work is big, it turns your chat into a **checked job**, built to keep going after you leave. Real jobs so far are short; see [What is real today](#what-is-real-today).

### Long-horizon chat

<img src="docs/screenshots/chat-plan.png" alt="A chat with the Long-horizon chip on. Claude proposed a four step plan and a plan card for a checked job lists three checks, each marked Fails now, as it should." width="100%">

New chats start with **Long-horizon** on. Claude reads and plans first. When it proposes a plan, a plan card offers two ways to go:

- **Just do it:** the chat builds it now, like plain Claude Code.
- **Run as a checked job:** Longhaul takes over and works task by task.

Which one leads follows a sizing rule: a checked job is offered first only when at least two of these hold: 4 or more tasks or 6 or more files, an estimate over 30 minutes, you said you will be away, the repo has a test command. Small work stays a plain chat, because that is faster and, on small tasks, better.

Before a job starts, press **Test the checks**. Longhaul runs every check on your current code. Each one must fail now, or it proves nothing. Then **Approve and start**.

### The Job tab and Prove it

<img src="docs/screenshots/job-tab.png" alt="The Job tab in the right panel. The first task is Done and checked. Its proof shows the check failing on the starting code and passing after the work." width="100%">

The Job tab sits beside the chat. Every task shows its check and its state: done and checked, working, waiting for your OK, needs you. **Prove it** shows the receipt: the check failing on the starting code, then passing after the work. "What happened" lists what was kept and what was thrown away, and why.

While a job runs it is the only writer. You can still ask side questions (Enter), steer it (Ctrl+Enter) or pause it.

### How a job works

<img src="docs/assets/how-a-job-works.svg" alt="Diagram: your goal becomes a plan with checks. For each task a fresh agent works in your repo on the job's own branch. Longhaul runs the check. A pass is committed on the job branch. A fail is rolled back and retried with the reason. Questions wait in the Inbox. In the morning a summary lists what was kept." width="100%">

- Each task runs in a **fresh context**, so one task's history does not crowd the next. One builder works at a time, in your project folder, on the job's own branch.
- **Longhaul runs the check itself**, plus your repo's own tests as a regression check. The agent cannot edit the check or the test files it depends on.
- A pass becomes **one commit** on the job's own branch. A fail is **rolled back** to the last good step and retried with the failing output.
- A question only you can answer goes to the **Inbox**, and other tasks continue.
- The job never merges, pushes or deploys. In the morning you choose: keep the branch, open a PR, or throw it away.

The deeper design (an event driven kernel with an append only, hash chained log) is in [`ide/DESIGN.md`](ide/DESIGN.md) and this diagram:

<details>
<summary>Architecture diagram</summary>

<img src="docs/assets/architecture.svg" alt="Architecture: events from you, the operating system and the usage window are appended to a hash chained log in a deterministic kernel. The kernel picks a task, builds its context, runs a stateless model episode on the job branch and runs the check. Only a verified change is committed; anything else is restored." width="100%">

</details>

### Morning summary

<img src="docs/screenshots/inbox.png" alt="The Inbox. A Since you left card says 4 tasks landed and checked, 3 files changed, 2 thrown away, 4 need you. Below, a style question with three directions." width="100%">

The Inbox collects what needs your decision: approvals, answers, style picks. The **Since you left** card sums up the night in one sentence and offers **Approve all checked** and **Keep, PR or throw away**.

### Everything else you expect from a daily driver

<table>
<tr>
<td width="50%"><img src="docs/screenshots/preview.png" alt="The Preview showing a local habit tracker page in pick mode: click an element to quote it to Claude."></td>
<td width="50%"><img src="docs/screenshots/team.png" alt="The Team tab: 10 agents, 3 working, 5 done, 1 waiting, 1 failed, with a card per subagent."></td>
</tr>
<tr>
<td><strong>Claude can use the in-app browser.</strong> Turn on the Claude switch in the Preview tab and Claude gets browser tools for that chat. Local servers open directly; any other site asks first (Allow once, Allow for this chat, Deny). Stop ends access at once. You can <strong>pick</strong> an element or <strong>annotate</strong> a screenshot and quote it in your next message.</td>
<td><strong>Subagents you can see.</strong> The Team tab shows every subagent a chat started: who is working, waiting, done or failed, on which model, for how long and at what cost. Say something to all of them, or tag one with @.</td>
</tr>
<tr>
<td><img src="docs/screenshots/session-card.png" alt="The session card: usage left for the 5 hour and 7 day windows with a forecast, the context breakdown, Smart startup and this chat's switches."></td>
<td><img src="docs/screenshots/model-picker.png" alt="The model and effort picker: Let Longhaul choose, Haiku, Sonnet, Opus, Fable, and an effort slider from Low to Max."></td>
</tr>
<tr>
<td><strong>Cost and usage vitals.</strong> Above the composer: usage left with its reset time, context used, model and effort. Open the session card for the usage windows with a forecast, the context breakdown, and this chat's switches: keep awake, notify me, auto approve safe tools, plan first.</td>
<td><strong>Model and effort.</strong> Haiku, Sonnet, Opus and Fable, with the CLI's own effort levels (Low, Medium, High, Extra high, Max). Or let Longhaul choose.</td>
</tr>
<tr>
<td><img src="docs/screenshots/fork.png" alt="The Fork from here dialog on a past message."></td>
<td><img src="docs/screenshots/smart-startup.png" alt="The Tools popover in Smart startup mode, listing servers and skills that load when called."></td>
</tr>
<tr>
<td><strong>Rewind and fork.</strong> From any of your messages: rewind the conversation, put the files back as they were before it, or fork a new chat from there to try another direction.</td>
<td><strong>Smart startup.</strong> New chats start small. Your MCP servers and skill listings load when a chat needs or calls them, so a simple question does not pay for your whole setup. Hooks, CLAUDE.md and plugins stay on.</td>
</tr>
<tr>
<td><img src="docs/screenshots/style.png" alt="The Style page: dimensions with confidence on the left, a typography question with three directions, and the project's vibe."></td>
<td><img src="docs/screenshots/memory.png" alt="The Memory page: decisions and facts with where they came from, how often agents used them, and a may be out of date warning."></td>
</tr>
<tr>
<td><strong>Style.</strong> A brief per project: the vibe in your words, references marked "like this" or "not this", and principles agents follow. When it is unsure it shows you directions and asks; your reason becomes a principle. Claude reads the brief in every chat of the project.</td>
<td><strong>Memory.</strong> What your agents know about the project: decisions, facts and preferences, each with its source. An item that depends on a file is marked "may be out of date" when that file changes.</td>
</tr>
</table>

Also in the box:

- **Accounts.** Add several Claude Code or Codex accounts and pick one per chat. When a chat hits its usage limit, **Continue on** another account.
- **Dictation.** Talk instead of typing. Speech to text runs on your computer.
- **Right panel per chat:** Job, Changes (with Undo this change per file), Explorer, Terminal, Preview, Team.
- **Search across chats**, a command palette (Ctrl+K), PR and CI status for the job branch, and a short first run tour.

---

## Download

Get the latest build from **[GitHub Releases](https://github.com/harshil12345000/longhaul/releases/latest)**.

| System | File |
|---|---|
| Windows 10 and 11 (x64) | `Longhaul_<version>_x64-setup.exe` or `Longhaul_<version>_x64_en-US.msi` |
| macOS, Apple silicon | `Longhaul_<version>_aarch64.dmg` |
| macOS, Intel | `Longhaul_<version>_x64.dmg` |

You also need **Claude Code** (and, if you want it, **Codex**) installed and signed in. Longhaul finds them on its own.

### The apps are not signed yet

The builds are not code signed, so your system will warn you the first time.

**Windows.** SmartScreen says "Windows protected your PC". Click **More info**, then **Run anyway**.

**macOS.** Gatekeeper says the app "cannot be opened" or "is damaged". Either:

- On macOS 14 and earlier: in Finder, **right click** (or Control click) Longhaul in Applications, choose **Open**, then **Open** again. On macOS 15 and later: try to open the app once, then go to **System Settings, Privacy and Security** and click **Open Anyway**. If macOS says the app "is damaged", use the Terminal command below.
- Or, in Terminal:

  ```bash
  xattr -dr com.apple.quarantine /Applications/Longhaul.app
  ```

Only do this for a build you downloaded from this repository's Releases page.

---

## Build from source

Prerequisites:

- **Node 22** and **pnpm 9 or newer**
- **Rust 1.93 or newer** (stable; the workspace uses edition 2024)
- The [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your system: on Windows, the Microsoft C++ Build Tools and WebView2 (built into Windows 11); on macOS, the Xcode Command Line Tools
- Claude Code installed, to use the app for real

```bash
git clone https://github.com/harshil12345000/longhaul.git
cd longhaul/ide/app
pnpm install
pnpm tauri dev      # run the app in development
pnpm tauri build    # build installers into ide/target/release/bundle/
```

To try the interface without building Rust, run `pnpm dev` and open http://127.0.0.1:1420 in a browser. In a plain browser the app runs its demo on made up data and calls no model.

Checks: `pnpm check` (types), `cargo test --workspace` from `ide/` (kernel and backend).

---

## How it differs from plain Claude Code

Claude Code already plans, keeps a task list, runs tests and checkpoints edits. Longhaul does not replace it: every agent in Longhaul **is** Claude Code (or Codex), on your own subscription.

The difference is one rule. **In a checked job, the model does not decide when a task is done.** A check that was written and proven failing before the work began decides, and Longhaul runs it, not the model. A pass is committed; a fail is rolled back, including edits made through the shell. You get a receipt for every task.

Where that adds nothing, on small and clear tasks, a plain Claude Code session is faster, cheaper and, in our first small test (three tasks), more correct. Longhaul's sizing rule keeps those as plain chats.

---

## What is real today

Longhaul is young. This table says what works, what is still being proven, and what you only see in the demo.

| Part | Status | Notes |
|---|---|---|
| Chat with Claude Code and Codex: tools, diffs, rewind and fork, accounts, dictation, model and effort, Smart startup | **Real** | Used daily on Windows. |
| In-app browser that Claude can drive, pick and annotate | **Real, new** | Tested once, in a development build, with a real Claude Code call. |
| The Longhaul skill (`/longhaul`) | **Real, early** | Over 100 script tests pass. No full overnight run with real agents yet. |
| Checked jobs (the kernel) | **Experimental** | Real runs so far are tiny: the first live job had two tasks and finished in under a minute. A multi hour unattended job has not been run. |
| Checked jobs versus a plain prompt | **Not better yet on small tasks** | In a small head to head on three tasks (two runs each), a plain `claude -p` passed more hidden tests (58 of 62 against 41 of 62) at about a quarter of the cost. Several causes have been fixed since. Details: [`docs/evidence/pilot-benchmark.md`](docs/evidence/pilot-benchmark.md). A larger benchmark kit is in `ide/bench/`; its results will be published here. |
| Style and Memory | **Built, not measured** | They reach the agent's context. Whether they improve results is not measured. |
| Inbox, Team counts, trust numbers in the screenshots | **Demo data** | The screenshots show the built-in demo. Your own app shows your own work. |
| Windows build | **Built** | Built and run locally. |
| macOS build | **Unverified** | Not built or run yet. The release workflow will build it on GitHub's macOS runners at the first tagged release; nobody has run it on a Mac. |
| Code signing | **Not yet** | See [Download](#download). |
| Edits during a task | **Known gap** | While a builder works, do not edit files in the same project. Longhaul checks for outside changes only before a task starts, so an edit made during a task can be committed with it or restored away. |
| Ignored files | **Known gap** | A file that Git ignores is not part of a task's recorded change, so a check that relies on one is not proven by the commit. |

---

## Roadmap

1. **Measure.** Run the benchmark kit: small and medium tasks plus three long jobs, three arms (plain prompt, the skill, the kernel), same model and budget, graded blind. Publish the numbers either way.
2. **One long real job.** At least one unattended job of several hours on a real repository, with a restore and a pause in it.
3. **Design work.** A screenshot critique loop for UI tasks, tested against Claude Code with a design skill, judged by people.
4. **Mac.** Run the macOS build on real hardware; sign and notarize the apps.
5. **Linux.** A Linux build once Windows and macOS are solid.

---

## Security and privacy

- **Local first.** Your code, chats, jobs, Memory and Style stay on your computer, in the app's data folder and your repo.
- **No telemetry.** The app sends no analytics and no usage data. It talks to the internet only through the agents you run (Claude Code, Codex) and the features you turn on.
- **Network features you control:** dictation downloads its small speech model once from Hugging Face, then runs offline; the optional phone ping posts a short message (never code) to a webhook you enter.
- **Accounts are never stored by the app.** Each account is its own Claude Code or Codex sign in folder, managed by that CLI. For an API provider, you give the name of an environment variable, never the key.
- **The in-app browser is opt in per chat.** Claude gets the browser only after you turn on the switch in that chat, sites other than local servers are asked about first, and Stop ends access at once.
- **Jobs are fenced.** A job works on its own branch, stops any task that opens a `.env` or secret file and throws its change away, and never pushes, merges or deploys.

Found a security problem? Please open a private security advisory on GitHub instead of a public issue.

---

## Repository layout

```
skills/longhaul/   the Claude Code skill (SKILL.md, references, scripts, templates, evals)
ide/               the desktop app: Rust crates (core, kernel, store, safety, provider, logic, taste, cli), app/ (Svelte UI, Tauri shell), bench/
website/           the project website (static, no build step)
docs/              screenshots, diagrams, skill evaluation pages
```

## License and credits

MIT. See [LICENSE](LICENSE).

Built on [Claude Code](https://docs.anthropic.com/en/docs/claude-code), [Tauri](https://tauri.app), [Svelte](https://svelte.dev), [CodeMirror](https://codemirror.net), [xterm.js](https://xtermjs.org) and the [Moonshine](https://github.com/usefulsensors/moonshine) speech model. Fonts: Instrument Sans and Commit Mono (SIL Open Font License). The skill borrows ideas, not code, from projects listed in [`skills/longhaul/README.md`](skills/longhaul/README.md#ideas-it-borrows).

Longhaul is an independent project. It is not made by or affiliated with Anthropic or OpenAI.
