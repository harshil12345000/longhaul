# Longhaul: an obligation-driven agent kernel for long-horizon work

In short: Longhaul replaces the heartbeat, the cron watchdog and the long-lived "lead" session with a small deterministic kernel. The kernel keeps one hash-chained ledger, turns the goal into obligations that each carry an executable check, and runs every piece of model work as a short, stateless episode on `claude -p` or `codex exec`. Nothing runs on a clock. Every step is caused by an event: an episode exits, a check finishes, a quota window reopens, a person writes a note. Verified work only ever moves forward, like a ratchet: the checkout is always green, the set of finished obligations only grows, and a well-founded measure proves the run ends.

Status of this document: design v2, 2026-12-11, amended after a devil's advocate review. **Read section 19 first: it is binding, and where it disagrees with sections 4 to 18 it wins.** The kernel, the store and the desktop app in this folder implement it; section 11 lists what the first prototype contained. Sections 15 to 18 add agent-to-agent relay (Parley), self-steering, the Taste Engine and safe self-improvement.

---

## 1. Why a clock is the wrong primitive

A note on names: the kernel mechanism that lets the set of discharged obligations only grow is called the ratchet. "The Longhaul skill" below means the older skill that runs long jobs with a lead session and a watchdog, which this design replaces.

The Longhaul skill today keeps a run alive with three time-driven parts: a lead session that runs a `/loop` tick every 15 minutes, a PostToolUse hook that writes `heartbeat.json`, and an OS scheduler that runs a watchdog every 5 minutes and resumes the session with `claude -p --resume` when the heartbeat is stale. This works, and it is the standard pattern. It has five structural problems.

**1. A heartbeat detects the wrong failure.** In the terms of Chandra and Toueg (1996), a heartbeat is an unreliable failure detector for crash failures. Long agent runs rarely fail by crashing. They fail by:

| Failure | What it looks like | Does a heartbeat see it? |
|---|---|---|
| Crash | the process dies | yes, after the timeout |
| Livelock (omission of progress) | the agent edits, reruns, edits, reruns, forever | no: tools keep firing, so the heartbeat stays fresh |
| Commission | the agent says "done" and it is not | no |
| Degradation | context rot after compaction; the lead forgets a constraint | no |
| Starvation | the quota is spent on ticks instead of work | no, the ticks cause it |

The Longhaul skill already noticed this and added `last_progress_ts` next to `last_tool_ts`. But "no progress for 40 minutes" is still a timeout. It has false positives (a slow but correct test suite) and false negatives (an agent that commits a useless change every 30 minutes).

**2. The control plane is a language model.** The lead session reads state, picks the next unit, briefs workers, runs the tick, and decides when to stop. Every one of those is a model call. The control loop therefore costs quota, degrades with context length (Liu et al. 2023, "Lost in the Middle"; Chroma 2025, "Context Rot"), and is lost or distorted by compaction. Networking solved the same problem by separating the control plane from the data plane. An operating system solved it with a kernel that is not a user process. The model should be a coprocessor, not the CPU.

**3. Polling burns a perishable resource.** A subscription gives a fixed number of tokens per rolling window (for Claude Code, a 5-hour window plus a weekly cap). A tick that wakes the lead to find nothing changed spends tokens on nothing. Over an 8-hour night with a 15-minute tick that is 32 wakeups, each re-reading state.

**4. Time-triggered designs fit periodic work, and agent work is not periodic.** Kopetz (Real-Time Systems, 2nd ed., 2011) argues for time-triggered architectures where the load is periodic and service times are known. Agent episodes have heavy-tailed service times (seconds to an hour), arrive when their inputs become ready, and are interrupted by quota limits whose reset times are announced. That is an event-triggered workload. The one genuinely periodic thing in the system, the quota window, is handled in section 6 as a one-shot timer at a known instant, not as a poll.

**5. Recovery is coarse.** Resuming the whole session after a crash replays a large transcript into a fresh context, which is the degraded state we wanted to avoid. Resuming a session in two processes at once can corrupt it, so the Longhaul skill needs locks and process scans to avoid a double writer.

The conclusion is not "a smarter heartbeat". It is: remove liveness from the model's job entirely, make progress a mathematical object the kernel can check, and let events, not time, drive the run.

---

## 2. What "long horizon, deep, high quality" has to mean

The design targets properties that can be checked, not adjectives.

| Property | Definition used here |
|---|---|
| Safety (green tree) | At every point in the run, the checkout passes the check of every obligation already marked discharged. |
| Monotone progress | The set of discharged obligations never shrinks. |
| Termination | Every run reaches a terminal state after a bounded number of episodes, with a bound computable before the run starts. |
| Crash consistency | Killing any process at any instant, then restarting, yields the state implied by the durable ledger, with no work lost that was recorded and no recorded work redone. |
| No false "done" | Only the kernel, by running a check, can discharge an obligation. A model's claim of success is ignored. |
| Quota efficiency | Zero model tokens are spent on liveness or bookkeeping. Tokens go to episodes ranked by expected value per token. |
| Depth on demand | Extra reasoning effort, extra samples and adversarial review are spent where the uncertainty is high and the obligation is on the critical path, not uniformly. |

---

## 3. The architecture at a glance

```
            human (CLI or IDE)                      OS
         notes, answers, stop, veto       process exit, wake timer, fs events
                    |                                   |
                    v                                   v
   +--------------------------------------------------------------------+
   |                          KERNEL (deterministic code)               |
   |                                                                    |
   |   events --> LEDGER (hash chain) --fold--> STATE                   |
   |                                              |                     |
   |                                      POLICY (value of computation, |
   |                                       quota price, measure)        |
   |                                              |                     |
   |          +------------------+----------------+-----------+         |
   |          v                  v                            v         |
   |   CONTEXT COMPILER     CHECK RUNNER              RETIRE UNIT       |
   |   (working set,        (only source of           (OCC changesets,  |
   |    derived memory)      truth)                    green tree)      |
   +----------|------------------^-----------------------------|--------+
              v                  |                             v
      EPISODES (stateless, short, sandboxed)            the one checkout
      claude -p  |  codex exec  |  mock                (single writer)
      in scratch workspaces exported from a base snapshot
```

One sentence: Longhaul is a blackboard architecture (Erman et al. 1980, Hearsay-II) whose blackboard is a hash-chained ledger, whose knowledge sources are stateless model episodes, whose truth is decided by an LCF-style checking kernel (Gordon, Milner and Wadsworth 1979), whose writes retire through a reorder buffer (Tomasulo 1967; Smith and Pleszkun 1985), and whose control is a quota-priced value-of-computation scheduler (Russell and Wefald 1991).

The parts are old. What is new is the mapping onto subscription coding agents and the four mechanisms that follow from it: a termination measure instead of a stall timer (section 7), quota treated as a perishable periodic budget with OS wake timers (section 6), speculative episodes that retire through optimistic concurrency into a single checkout (section 8), and memory as derived data that cannot go stale (section 5).

---

## 4. Obligations, episodes and the ledger

### 4.1 Obligations

An obligation is a proposition about the repository plus an oracle that decides it.

```
Obligation {
  id        "O1.2"
  title     one line
  spec      what must become true, in words
  oracle    a tier T0 to T4 and its definition (section 9). T0 to T2 are commands; exit 0 means true
  deps      obligations that must be discharged first
  parent    the obligation this one refines, if any
  rank      refinement depth left; children get rank - 1
  budget    attempts, escalations, splits left             (see section 7)
}
```

There is no obligation without an oracle. The kernel rejects an obligation that has none, so a planner that wants to add work must first say how the work will be judged. For code the oracle is a command (T0). For design, frontend and prose it is a ladder (section 9): hard gates that veto a candidate, then a blind preference tournament that picks among survivors, then a person. Soft work retires as `provisional`, not `discharged`, until a person accepts it.

Decomposition is refinement in the sense of Dijkstra and Wirth: an obligation `G` may be refined into children `G1 ... Gn` whose conjunction is meant to imply `G`. The kernel does not trust that implication. When all children are discharged, it runs `G`'s own check. If that fails, the gap between the children and the parent is itself the next piece of work (an integration episode). This is how a proof assistant treats a tactic: the tactic proposes subgoals, the kernel checks the composition.

$1
> Amended by 19.1 C-1: the rule only holds if oracles are admitted red on base, pinned by hash, authored by a different episode and approved by the owner.

In the LCF family of proof assistants, a theorem is a value of an abstract type that only the kernel can construct. Longhaul applies the same rule to "discharged": the only code path that marks an obligation discharged is the kernel running its check on the checkout and getting exit 0. Episodes return proposals: a changeset, a proposed split, a question. Their self-reported status is recorded for the trace and never consulted for truth. This removes the whole class of "the agent said it was done" failures by construction.

### 4.3 Episodes

An episode is one bounded, stateless invocation of a coding agent:

```
Episode {
  eid, oid          which obligation it serves
  role              build | split | integrate | review | judge
  provider, model   claude:opus, codex:gpt-5-codex, ...
  effort            low ... max
  closure           the compiled context (section 5), passed on stdin
  base              tree hash of the snapshot it started from
  lease             deadline derived from history, not a global timeout
}
```

Each episode runs in its own scratch workspace, a file export of the base snapshot in the run directory. It is not a git worktree and not a clone, which keeps the "one checkout per repo" rule. The episode may edit anything in its workspace. When it exits, the kernel diffs the workspace against the base snapshot and stores the difference as a content-addressed changeset. The episode never touches the real checkout.

Short episodes are a deliberate choice. Huang et al. (1995) showed that long-running software accumulates state errors ("software aging") and that periodic restart ("rejuvenation") restores it. A long agent session ages the same way through context growth and compaction. Longhaul rejuvenates on every episode: each one starts from a fresh process with a context compiled for exactly the obligation at hand.

### 4.4 The ledger

The ledger is the only state. Everything else (the obligation table, the measure, the quota estimate, the report, the IDE views) is a projection computed by folding the ledger.

```
{ "seq": 41, "ts": "...", "prev": "<hash of record 40>", "type": "episode.end",
  "eid": "E0007", "oid": "O1.2", "exit": 0, "changeset": "<blob hash>", ..., "h": "<hash of this record>" }
```

Properties:

- Append only, one line per record, written in one call. A torn last line (power loss mid-write) is detected by the missing or wrong `h` and ignored, the same rule the Longhaul skill uses for `journal.tsv`.
- Hash chained. Each record names the hash of the previous one. Editing history breaks the chain, and a planned `longhaul verify-ledger` command would report where.
- Large values (changesets, command output, file contents) live in a content-addressed blob store next to it, referenced by hash. This is the Git object model and the reason replay is cheap.
- Single writer: the kernel. People and tools write requests to an `inbox/` folder; the kernel ingests them as ledger records.

This is event sourcing, and recovery is the ARIES idea (Mohan et al. 1992) reduced to what a single writer needs: every state change that touches the outside world (the checkout) is preceded by an intent record, so a restart can tell "not started", "half done" and "done" apart from evidence alone (section 8.3).

---

## 5. The context compiler: virtual memory for an episode

A model's context window is its physical memory. A repository, a run's history and its notes are far larger. Operating systems solved this mismatch with virtual memory and the working-set model (Denning 1968): keep in fast memory exactly the pages the current computation will touch. MemGPT (Packer et al. 2023) applied paging to LLM agents, with the model itself issuing page-in and page-out calls. Longhaul moves paging out of the model and into a compiler that knows the dependency graph.

For an episode on obligation `o`, the compiler builds the closure in a fixed order:

| Layer | Contents | Changes how often | Why this position |
|---|---|---|---|
| 1. Role frame | role instructions, output contract, rules | never in a run | longest stable prefix, best prompt-cache hit |
| 2. Project frame | charter, repo map, style rules | rarely | stable |
| 3. Goal chain | titles and specs from the root down to `o` | per obligation | the "why" |
| 4. Dependency digests | one digest per discharged dependency: what changed, which files, which check passed | when a dependency retires | the facts this obligation stands on |
| 5. Attempt history | the last attempts on `o`: approach, failure output (deduplicated by hash), "do not repeat" | per attempt | prevents the retry loop |
| 6. The ask | the obligation's spec and check, the exact command that will judge it | per episode | most volatile, last |

Two consequences matter.

**Memory as derived data.** Every digest is a memoized function of the hashes of its sources, in the sense of incremental computation (Acar 2005; Hammer et al. 2014, Adapton) and build systems (Mokhov, Mitchell and Peyton Jones 2018). A digest's key is the hash of its inputs. When a source changes, the key changes, and the stale digest is simply never looked up again. Stale memory, the most common failure of long-running agents with note files, cannot happen by construction. Recomputation is lazy: a digest is rebuilt only when a closure needs it.

**Cache-affinity layout.** Provider prompt caches match on exact prefixes and expire after minutes. The layer order puts what never changes first and what always changes last, so consecutive episodes share the longest possible cached prefix. The scheduler adds a second, hardware-style optimization: like a CPU scheduler that keeps a thread on the core whose cache is warm, it prefers to run the next episode of the same subtree on the same provider and model soon after the last one, while the prefix is still cached.

---

## 6. The scheduler: value of computation under a perishable quota

### 6.1 Deciding what to run is a decision problem

Russell and Wefald (1991) framed metareasoning as choosing the computation whose expected improvement in decision quality is highest per unit of cost. Horvitz (1987) and Dean and Boddy (1988, anytime algorithms) made the same point for bounded agents. Hearsay-II's focus-of-control scheduler rated each pending knowledge-source activation by its expected value. Longhaul's scheduler is that rule with the costs a subscription user actually pays.

For each candidate action `a` (build, split, integrate, review, a speculative extra sample), the policy computes:

```
VOC(a) = p(a) * w(o) * cp(o)  -  lambda(provider, t) * c(a)
```

- `p(a)` is the estimated chance the action discharges the obligation. It is the mean of a Beta posterior per (role, model, effort), updated from the ledger: successes plus one over trials plus two. This is a multi-armed bandit (UCB1 per Auer et al. 2002 or Thompson sampling both work); the posterior is per arm, so the system learns which model is good at which kind of work in this repository.
- `w(o)` is the obligation's weight; `cp(o)` is a critical-path factor: one plus the number of obligations that transitively depend on `o`. Work that unblocks the most work goes first, as in list scheduling.
- `c(a)` is the expected token cost, from the history of similar episodes.
- `lambda` is the shadow price of quota for that provider at time `t`.

### 6.2 Quota is a perishable, periodic budget

A subscription window behaves like the budget of a periodic server in real-time scheduling (Strosnider, Lehoczky and Sha 1995): a capacity `C` that refills every window. Two facts follow.

1. **Unused quota perishes.** Tokens not spent before the window resets are worth nothing. So `lambda` is not constant. It is high when the window is young and the remaining work is large, and it falls toward zero near the end of a window that has surplus. This is the yield-management rule airlines use for seats that expire at departure. Near the end of a window with surplus, the scheduler buys depth that it would normally skip: extra speculative samples, an adversarial review, a second-family judge. Early in a tight window it does the reverse: cheaper models, local checks first.
2. **A limit is an event with a known end.** When an episode hits a usage limit, both CLIs report it, usually with a reset time. The kernel records `quota.limited {provider, reset_at}` and stops dispatching to that provider. It does not poll. If the other provider has quota and the obligation allows it, work moves there (section 10). If nothing can run, the kernel sets one timer for `reset_at`.

### 6.3 Waiting without staying awake

If the wait is short, that timer is an in-process one-shot timer. If it is long (hours), keeping the laptop awake and a process resident is waste. The kernel instead writes a wake plan and exits with code 75 (`EX_TEMPFAIL` from BSD `sysexits.h`):

| OS | Mechanism that wakes the machine and starts the kernel at `reset_at` |
|---|---|
| Windows | a one-time Task Scheduler task with "Wake the computer to run this task" (`WakeToRun`), backed by an RTC wake timer; needs "Allow wake timers" enabled in the power plan |
| macOS | `pmset schedule wake "<time>"` for the hardware wake plus a one-shot launchd job for the start |
| Linux | a transient systemd timer with `WakeSystem=true` (`systemd-run --on-calendar=... --timer-property=WakeSystem=true`), or `rtcwake -m no -t <epoch>` |

The machine can sleep through a quota wait and wake at the exact instant capacity returns. The Longhaul skill's current plan keeps the machine awake all night and polls every 5 minutes; this plan uses the real-time clock hardware for what it was built for. (Planned: a `longhaul wake-plan` command would print these commands and never install them. None of this is tested on real hardware.)

### 6.4 How many samples: speculation width

When the policy has decided an obligation is worth working on, it decides how many independent attempts to run at once. If one attempt succeeds with probability `p` and the target success probability for the step is `T`, the number of independent samples needed is

```
k = ceil( log(1 - T) / log(1 - p) )
```

capped by free parallel slots and by the quota price. With `p = 0.4` and `T = 0.9`, `k = 5`. The formula assumes independent attempts. Knight and Leveson (1986) showed that independently written program versions fail together far more often than independence predicts, so Longhaul makes the samples as different as it can: different providers, different models, different prompt framings of the approach. The verifier then picks a winner. This is the generate-and-verify pattern of AlphaCode (Li et al. 2022), CodeT (Chen et al. 2022) and FunSearch (Romera-Paredes et al. 2023), made into a per-obligation scheduling decision with a price.

---

## 7. Liveness without heartbeats

This section is the direct answer to "something better than a heartbeat or a cron".

### 7.1 Every step is caused by an event

The kernel is a single-threaded event loop. It waits on exactly these sources:

| Event | Source |
|---|---|
| an episode process exits | the OS (child exit) |
| a lease deadline passes | a one-shot timer set when that episode started |
| a quota window reopens | a one-shot timer at the announced reset time, or an OS wake timer |
| a person writes a note, answer, stop or veto | a file in `inbox/`, seen through a filesystem watch |
| the kernel process starts | the OS service manager, or the person, or the wake timer |

There is no periodic timer anywhere in the kernel. The planned test enforces this by replacing `setInterval` with a function that throws during a full run.

Filesystem watches can drop events on some platforms. The kernel therefore treats a watch event as an edge that wakes it, and on every wakeup of any kind it re-scans the inbox (level-triggered processing). This is the epoll lesson: edge-triggered wakeups, level-triggered work, so a lost edge costs latency, never correctness.

### 7.2 Leases instead of a global timeout

Every episode holds a lease (Gray and Cheriton 1989) with its own deadline, set from the history of similar episodes (for example the 95th percentile duration of that role and model, times a slack factor, clamped). When a lease expires, the kernel kills the episode's process tree and records the expiry. A slow test suite gets a long lease; a quick split gets a short one. Nothing global ticks.

### 7.3 Crash-only supervision

Candea and Fox (2003) proposed "crash-only software": a system whose only way to stop is to crash and whose only way to start is recovery. Longhaul's kernel is built that way. Startup always folds the ledger and runs recovery (orphaned episodes, half-applied retires). There is no separate clean-shutdown path to get wrong. The OS service manager restarts the kernel when it exits abnormally (`Restart=on-failure` in systemd, `KeepAlive` with `SuccessfulExit=false` in launchd, "If the task fails, restart" in Task Scheduler). Those triggers are process-exit events, not polls. A person's command (`longhaul note`, an IDE button) also starts the kernel if it is not running, the way inetd and systemd socket activation start a server when a request arrives.

$1
> Amended by 19.1 C-5: the honest theorem is "a budgeted loop ends", with the v1 tuple and global caps given there. The 155 episode bound below is wrong by a factor of 3 to 6.

This is the core idea. Floyd (1967) proved programs terminate by exhibiting a ranking function into a well-founded order that strictly decreases on every loop iteration. Longhaul gives every run such a function and makes the kernel enforce it.

Each open obligation carries a tuple `(rank, splits_left, escalations_left, attempts_left)`, ordered lexicographically. The measure of the run is the multiset of these tuples over all open obligations, ordered by the Dershowitz–Manna multiset ordering (1979): a multiset decreases when one element is replaced by any finite number of strictly smaller elements.

Every completed episode must decrease the measure. The kernel guarantees it:

| What happened | Effect on the measure |
|---|---|
| a retire discharges `o` | `o` leaves the multiset |
| an attempt fails (check failed, regression, conflict, lease expired, crash) | `attempts_left` of `o` drops by one |
| attempts run out, an escalation is left | `escalations_left` drops by one, `attempts_left` resets to 1 with a stronger model (lexicographic decrease) |
| escalations run out, a split is left and `rank > 0` | `o` is replaced by itself with `splits_left - 1` plus children of rank `rank - 1`, all strictly smaller |
| nothing left | `o` is parked: it leaves the multiset and is reported as needing a person |

Because the order is well-founded, no infinite sequence of decreasing steps exists. The run terminates whatever the models do. A loop where the agent edits and reruns forever is impossible: each round consumes budget, and the budget is part of a well-founded order.

The same structure gives a worst-case bound before the run starts. With refinement depth `D`, at most `b` children per split, `a` attempts and `e` escalations per obligation, the number of obligations is at most `(b^(D+1) - 1) / (b - 1)` per root and each costs at most `a + e + 1` episodes. With `D = 2`, `b = 5`, `a = 3`, `e = 1` that is 31 obligations and at most 155 episodes per root. Multiply by the 95th percentile tokens per episode and you know the worst-case quota of a night before it starts. A planned `longhaul status` would print this bound.

"Stall" stops being a heuristic. A step that does not decrease the measure is by definition not progress, so the kernel never needs a timer to suspect it.

### 7.5 Impasses become work

SOAR (Laird, Newell and Rosenbloom 1987) does not wait when it cannot decide. An impasse automatically creates a subgoal whose purpose is to resolve it. Longhaul does the same. When an obligation's attempts run out, the next step is not "wait and see". It is a new episode with a different role: escalate to a stronger model with the full failure trail, or split the obligation into smaller ones (a planner episode that must give each child its own check), or park it with a question for a person. Each of those is a measure-decreasing step, so impasse handling cannot loop either.

### 7.6 What remains of the watchdog

One honest residue. If the kernel itself hangs (not crashes) inside a system call, no event will wake it. The kernel does no heavy work itself (checks and episodes are child processes), so this is unlikely. If you want protection anyway, systemd's `WatchdogSec` is a hardware-style watchdog for exactly this case. It is a last-resort fault detector for the kernel process. It never drives progress.

---

## 8. Speculation and retire: out-of-order work, in-order truth

### 8.1 The hardware analogy

Tomasulo's algorithm lets a processor issue instructions as soon as their operands are ready, run them out of order, and keep correct results by retiring them in order through a reorder buffer. Mispredicted work is squashed and never becomes visible. Register renaming removes false conflicts between instructions that happen to use the same register name.

| Processor | Longhaul |
|---|---|
| instruction | episode |
| operands ready | dependencies discharged |
| reservation station | an obligation waiting for a slot and quota |
| renamed physical register | a scratch workspace and its content-addressed changeset |
| reorder buffer | the retire queue |
| architectural state | the one checkout on the run's branch |
| retire | apply the changeset, run the checks, commit |
| squash | drop the changeset; nothing visible changed |
| precise interrupt | a stop or a crash leaves the checkout at a retire boundary |

$1
> Replaced for v1 by 19.1 C-9: one writer at a time, in place, on a run branch.

Several episodes may run at once, each in its own workspace from some base snapshot. When one finishes, the kernel tries to retire its changeset into the checkout with optimistic concurrency control (Kung and Robinson 1981): for every path the changeset touches, the checkout's current content hash must equal the hash in the episode's base snapshot. If another retire changed one of those paths in the meantime, the changeset is stale and is squashed; the obligation is retried on the new base, with the conflict recorded. Changesets that touch disjoint paths retire without conflict even though they were built in parallel. This gives parallelism without two writers ever touching the same file, which the Longhaul skill rules require.

### 8.3 The retire protocol and the green-tree invariant

```
1. candidate check   run o.check in the episode's workspace          (cheap filter)
2. retire.intent     ledger record: changeset, base hashes, expected hashes
3. apply             write each path into the checkout (temp file + rename per path)
4. regression check  run o.check and the check of every discharged obligation on the checkout
5a. all pass   ->    retire.commit, o discharged, optional git commit of those paths by name
5b. any fails  ->    revert the paths to their base content, retire.abort, attempt counted
```

Recovery after a crash between 2 and 5 reads the open intent and compares the checkout with it, path by path: all paths at their expected content means the apply finished (go to step 4); all at base content means it never started (apply again); a mix means it was half applied (finish the apply, it is idempotent per path); any path at neither means someone else edited the checkout, so the kernel reverts what it wrote and aborts.

Invariant (green tree): after every ledger record, the checkout passes the check of every discharged obligation. Proof sketch: the checkout changes only in step 3, and step 5 either commits after all those checks passed on the new content or restores the old content, on which they passed before. Recovery preserves the invariant by the case analysis above.

Corollary (monotone progress): no retire can turn a discharged obligation red, so the discharged set only grows. That is the ratchet. Section 9.8 restates the invariant for design and other soft obligations.

The full regression check in step 4 is the simple version. The scalable version re-runs only the checks whose declared inputs intersect the changeset, the same minimality rule a build system uses.

---

## 9. The quality engine: an oracle ladder, so design and frontend are first class

Section 4 required an oracle for every obligation. For backend work the oracle is a command. For a hero section, a landing page or a paragraph of copy there is no exit code, and a design that only ever ships when a command passes would be a design that ships only ugly, correct pages. This section is the answer.

### 9.1 The problem has a name

Weyuker (1982) called programs with no practical oracle "non-testable", and Barr et al. (2015) surveyed what people do about it. "Looks good" is a non-testable property. The answer here is not one better judge. It is a ladder of oracles of rising cost and falling certainty, a rule for what each rung is allowed to decide, and a process that moves judgments down the ladder over time.

| Tier | Oracle | Frontend example | What it can decide | Cost |
|---|---|---|---|---|
| T0 exact | tests, typecheck, build | the checkout form submits and shows a receipt | discharged | local CPU |
| T1 invariants | properties that must hold with no reference | no horizontal scroll from 320 to 1920 px; no clipped or overlapping text at 200% zoom; contrast at least 4.5:1 in light and dark; keyboard reachable with a visible focus ring; no console errors; every computed color, size and space is in the token table | discharged | local CPU |
| T2 reference | structural and perceptual diff against an approved reference | the page matches the approved mockup or the last accepted screenshot within a tolerance mask | discharged if inside tolerance, else goes to T3 | local CPU |
| T3 preference | blind pairwise tournament against the incumbent | this hero beats the current hero | provisional | model tokens |
| T4 human | an A/B review by a person | the person prefers B | accepted | human attention |

**The rule that keeps this honest.** T0 to T2 are gates: a candidate that fails one is dead, whatever any judge says. T3 is the objective: it chooses among candidates that passed the gates. Proxies must never be the objective, because an agent will optimize a measurable proxy until it stops measuring what you meant (Goodhart's law, in Strathern's 1997 wording). So the proxies veto, and preference chooses. This is constrained optimization with the cheap, hard-to-game parts as the constraints.

### 9.2 Frontend invariants as metamorphic relations (T1)

When you cannot say what the output should be, you can still say how outputs must relate when the input changes. That is metamorphic testing (Chen, Cheung and Yiu 1998; survey by Segura et al. 2016). A page has many cheap transformations and many relations that must survive them:

| Transform | Relation that must hold |
|---|---|
| viewport width sweep, 320 to 1920 | no horizontal overflow; no text box overlaps another; reading order unchanged |
| text zoom to 200% | no clipped text; every control still reachable |
| light and dark theme | contrast holds in both; no unstyled region |
| longest and shortest realistic strings, missing images | layout does not break; no empty void above a size threshold |
| right to left | mirrored without overlap |
| reduced motion | nothing essential depends on animation |

On top of that, the design system acts as a type checker. The tokens (palette, type scale, spacing scale, radii) are the types. A script loads the page in a real browser, dumps the computed style and box of every visible element, and flags any value outside the token table, the way a compiler flags an ill-typed expression. The check is a pure function of that dump, so it is deterministic, repeatable and free. This is the Longhaul skill's style gate, extended from code style to visual style. Accessibility audit results (axe-core style rule sets) join T1 as gates.

T1 does not make a page beautiful. It removes the worst, cheaply, so the expensive oracles only see candidates worth judging.

### 9.3 Reference diff (T2)

If a person supplied a mockup, or a previous version was accepted at T4, that is a reference. The check compares the tree of semantic element boxes (position and size, with a tolerance) and a perceptual image distance outside a mask for dynamic regions. A raw pixel diff is brittle against font rendering, so the box tree carries the decision and the image distance is a secondary signal. With no reference, the candidate goes straight to T3.

$1
> Amended by 19.1 C-6: the sequential test below is dropped. The panel is 2 families x 2 orders, unanimous, and only rejects defects and large regressions.

A candidate replaces the incumbent only if it beats the incumbent in a blind pairwise comparison. The details exist because LLM judges are biased in known ways: toward the first position and toward longer answers (Zheng et al. 2023), and toward output from their own model family (Panickssery et al. 2024).

- **Blind.** Labels and generator metadata are stripped, sides are randomized. Judges see rendered screenshots at four viewports plus the key interaction states, not source code. (the Longhaul skill's `judge-pack.mjs` already does the packing and keeps the label map away from judges.)
- **Both orders.** Every pair is judged with each candidate in each position. Disagreement across orders counts as a tie.
- **Other family.** The panel contains at least two model families, and none judges only its own family's work.
- **Decomposed and quoted.** A judge answers per criterion of the frozen rubric and must cite a viewport and a selector for each claim. A claim without a citation is dropped.
- **Sequential.** The number of judge calls is not fixed. Votes are drawn until a sequential probability ratio test (Wald 1945) accepts "the candidate is better with probability at least 0.7" or rejects it in favor of "no better than a coin flip", or until a call cap is hit. Clear pairs finish in a few calls. Close pairs cost more.
- **The incumbent wins ties.** A cap hit counts as no evidence, and the accepted version stays. This is what makes the rule a ratchet for taste.

Candidates come from speculation width (section 6.4), deliberately different directions from different models (the Longhaul skill's diverge step). Among several candidates, adaptive pairwise comparison and a Bradley–Terry fit rank them, and the top one faces the incumbent. Preference comparisons are used because both people and models are more reliable at "which is better" than at "score this from 1 to 10" (the approach behind learning from human preferences, Christiano et al. 2017, and behind Chatbot Arena).

### 9.5 Trusting the judges by measuring them

A judge panel is a measuring instrument and must be calibrated like one.

1. **Mutation test for judges.** Mutation analysis (DeMillo, Lipton and Sayward 1978) plants a defect in code to see if the tests notice. Do the same to the incumbent: apply a seeded visual defect (halve a margin, drop contrast under 3:1, misalign one column, swap in a default font, add an overflow) to make a known-worse copy. Run the panel on incumbent against mutant. A panel that does not prefer the incumbent at a high rate is blind to that defect class. That criterion is then down-weighted in T3 and, better, moved to T1 as a lint. This produces free labeled data on every run with no human.
2. **Golden pairs.** Every T4 verdict is stored as a labeled pair. The panel's agreement with held-out golden pairs is its measured accuracy, and per-judge weights come from it (estimating each rater's error rates from agreement is the Dawid and Skene 1979 method).
3. **Disagreement is a signal.** When judges split, or the panel has low measured accuracy on this kind of change, that pair moves up the human queue. This is uncertainty sampling from active learning (Settles 2009).

### 9.6 The human as a scarce, slow oracle (T4): provisional retire

A person's attention is a resource like quota, scarcer and with hours of latency. Blocking the night on every design approval wastes the run. Never asking ships confident wrong taste. The resolution is the same trick a processor uses for a slow branch: speculate and be ready to undo.

1. A candidate that passed the gates and beat the incumbent at T3 retires as **provisional**. It is applied to the run's branch through the normal retire protocol (section 8.3), and the obligation's state is `provisional`, not `discharged`.
2. **Undo is proven, not assumed.** Before the retire commits, the kernel performs the revert of this changeset (and of every provisional dependent) in a scratch workspace and runs the gates on the result. A provisional retire whose revert would break the tree is refused.
3. Dependents may proceed, but are tagged `built_on_provisional(o)`, so the kernel knows the blast radius of a rejection.
4. The policy caps provisional depth per subtree, the way a processor caps speculation depth. Past the cap, that subtree waits and other work goes on.
5. The kernel queues a review item: before and after at each viewport, the judges' cited reasons, the pair's uncertainty. Items are ranked by expected information gain per human second and batched for one session. In the IDE it is an A/B card: accept, reject, or "neither, because".
6. **Accept:** the state becomes `accepted` (the strongest evidence) and the pair becomes a golden pair. **Reject:** the changeset and every dependent tagged `built_on_provisional` are squashed, like recovering from a branch misprediction. The obligation reopens with the person's reason in its closure (layer 5 of section 5).

### 9.7 Hardening: soft judgments turn into hard checks

Every human verdict carries a reason, and a reason is often a rule. After a T4 verdict, a distiller episode proposes an executable rule: a token to add or tighten, a new T1 relation, a lint, or a new reference. The kernel adds it only if all three hold:

1. it fails on the rejected version,
2. it passes on the accepted version,
3. it passes on every page currently accepted (no new false positives).

Example: "the cards feel cramped" becomes "vertical gap between stacked cards is at least 16 px", tested against the computed boxes of accepted and rejected screenshots before it is admitted. Over successive nights the T1 set grows, and T3 and T4 load shrinks. The taste profile stops being prose a model must remember and becomes compiled structure: a rule in a table, a golden pair in a store, a check that runs.

### 9.8 What the guarantees become

Invariant for soft obligations, replacing the green-tree statement of section 8.3 for them:

- (a) the checkout passes every T0 to T2 check of every discharged and every provisional obligation;
- (b) the version of a soft obligation on the branch was preferred over its predecessor in a recorded blind comparison, or the predecessor was kept;
- (c) every provisional obligation can be reverted, with its dependents, to a green tree, shown by performing the revert before commit.

Termination with a person in the loop (proof sketch). Put `rejections_left` as the most significant component of the tuple, so the tuple is `(rejections_left, rank, splits_left, escalations_left, attempts_left)`. A provisional retire replaces the open obligation by a pending element with the lower components zeroed, which is strictly smaller. An accept deletes it. A reject replaces it with a reopened obligation whose `rejections_left` is one lower, strictly smaller in the most significant component whatever the others are. All three are decreases in the Dershowitz–Manna order, so the run still ends, for any number of human events, because each obligation can be rejected only a bounded number of times and is then parked.

### 9.9 The same ladder for other work

| Work | T1 examples (free, hard) | T3 and T4 carry |
|---|---|---|
| frontend, design | section 9.2 | layout, hierarchy, taste |
| documentation and copy | links resolve, headings in order, reading level, banned phrases, terms match a glossary | clarity, voice |
| API design | schema lints, naming rules, backward compatibility diff | ergonomics |
| performance | benchmark with a noise-aware test against the stored baseline | none |
| security review | scanners and a reviewer episode that must supply a failing test | none |

### 9.10 What stays from the earlier draft

1. Generation is expensive and checking is cheap (proof-carrying code, Necula 1997), so local CPU does the checking and tokens do the generating, with checks used to pick among samples.
2. Oracle first: a planner that splits work writes the children's oracles before the children exist.
3. Cross-family diversity for builders and reviewers, with agreement measured from the ledger, because independent models fail together more than independence predicts (Knight and Leveson 1986).
4. Adversarial review as a sibling obligation whose finding must be a failing test to count.

### 9.11 Honest limits

- Judges are language models. Before there are golden pairs their accuracy is unknown, so on the first night expect most soft work to end as provisional and wait for you.
- T1 does not create taste. It removes defects. A page can pass every gate and still be bland, which is why T3 and T4 exist.
- The mutation test covers only defects you can synthesize.
- A provisional stack can grow expensive to undo. The depth cap bounds it, and the value of the cap is a guess.
- Nothing in this section is built or measured. The central claim, that a tournament against an incumbent plus the hardening loop beats a single self-critique loop on design work, is a hypothesis. The repository already holds a first test bed: the design comparison in `docs/evals` (`design-longhaul` against `design-plain`).

---

## 10. Running on the subscriptions you already have

The kernel never calls an API with a key. It shells out to the CLIs that are logged in with your subscription.

| | Claude Code (verified flags, v2.1.334) | Codex (verified flags, v0.167.0) |
|---|---|---|
| headless | `claude -p` | `codex exec` |
| prompt | stdin | stdin (`-`) |
| structured result | `--output-format json --json-schema <schema>` | `--output-schema <file> -o <last message file>` |
| model and effort | `--model`, `--effort` | `-m`, `-c model_reasoning_effort=...` |
| permissions | `--permission-mode acceptEdits` plus `--allowedTools` | `-s workspace-write` |
| working folder | the process cwd | `-C <dir>`, `--skip-git-repo-check` |
| no saved session | `--no-session-persistence` | `--ephemeral` |

Two providers with separate quotas are two heterogeneous accelerators, like performance and efficiency cores (ARM big.LITTLE, Linux energy-aware scheduling). The routing table maps each role to a ladder of `provider:model@effort` steps: small, cheap models for routine builds; the strongest models for splits, integrations, escalations and final review. When one provider is limited, work whose role allows the other provider moves there.

Rules carried over from the Longhaul skill: never `bypassPermissions`, never `--dangerously-*` flags, episodes run only in scratch workspaces, only the kernel writes the checkout, commits add files by name on a non-main branch.

---

## 11. What a first prototype contains

Nothing below is built yet. This is the plan for prototype v0, in the order it would be built, each part with the test that would prove it.

| Part | v0 scope | Proof |
|---|---|---|
| Ledger | hash chain, blob store, torn tail tolerated, `verify-ledger` | edit a record and the chain check names it; cut the last line in half and replay still works |
| Obligations | a check is required, refinement with rank, parents decided by their own check | adding an obligation with no check is refused |
| LCF rule | only the kernel can mark an obligation discharged | an episode that claims success changes nothing |
| Workspaces and retire | scratch copy, changeset, optimistic retire, revert, intent records | kill the kernel at every step of retire; restart; the checkout equals the ledger |
| Measure | attempts, escalation, split, park, worst case bound | a mock episode that always fails still ends, within the printed bound |
| Event loop | child exit, lease timer, quota timer, inbox watch | a full mock run with `setInterval` replaced by a function that throws |
| Adapters | `claude -p`, `codex exec`, mock | command building and limit parsing unit tested; a real CLI is a separate manual check |
| Scheduler | value of computation order, Beta posterior per arm, speculation width | ordering follows the formula on a fixed table of inputs |

Design only, not in v0: the soft oracles of section 9 (browser invariants, the preference tournament, provisional retire, hardening), the quota price `lambda` (needs a window and capacity estimate), model written digests, incremental regression checks by declared inputs, the OS wake plan (printed, never installed), and the IDE (section 12).

---

## 12. The IDE on top

Because the ledger is the only state, an IDE is a set of projections over it plus a way to append human events. This is CQRS: reads come from folds, writes are events.

Views that fall out of the data model:

- **Obligation graph.** The refinement tree and the dependency edges, colored by status, with the measure tuple on each node. The critical path is highlighted.
- **Retire queue.** Episodes in flight, candidates waiting for retire, squashes with their reason. The reorder buffer, made visible.
- **Quota timeline.** Per provider: spend in the current window, the limit events, the reset instants, the price `lambda`.
- **Episode inspector.** For any episode: the exact closure it saw, its changeset as a diff, the checks that judged it, the tokens it cost.
- **Time travel.** Fold the ledger to any sequence number and see the run as it was. Debugging a night run becomes scrubbing a timeline.
- **"Why this next?"** The policy's ranked candidates with their VOC terms, so a person can disagree with a specific number.
- **Taste review queue.** The A/B cards of section 9.6: before and after at each viewport, the judges' cited reasons, accept or reject or "neither, because". Ranked by information per second, so ten minutes of your attention goes where the panel is least sure.
- **Impasses and questions.** What is parked, what default was taken, what it blocks.

Human actions are events: add or veto an obligation, answer a question, change a budget (only to tighten during a run), stop. The IDE writes them to `inbox/`; the kernel ingests them. Since the IDE only reads files and writes inbox files, it can be a local web page, a VS Code extension, or a desktop app, and it works while the kernel is asleep waiting for a quota window.

---

## 13. How to show it is better

Claims to test against the Longhaul skill and plain Claude Code on the same tasks (the trap fixtures in `skills/longhaul/evals/fixtures` are a start):

| Metric | Expectation |
|---|---|
| Model tokens spent on liveness and bookkeeping | zero for Longhaul |
| Verified obligations per million tokens | higher, from short episodes and cache-friendly closures |
| False "done" rate (claimed done, a held-out check fails) | zero by the LCF rule, if checks are honest; held-out checks measure that |
| Recovery: kill -9 at random instants, count lost and repeated work | no recorded work lost or repeated |
| Runs that never end | none, by the measure |
| Wall clock to done on parallelizable plans | lower, from speculation and parallel retire |

The METR time-horizon measurements (Kwa et al. 2025) are the right outer benchmark: the length of task, in human hours, an agent system completes at 50% reliability. The hypothesis is that Longhaul raises the horizon of a given model, because it turns one long task into many short verified ones.

---

## 14. Risks and open problems

- **Weak checks.** The green-tree guarantee is only as good as the checks. A check that passes too easily lets wrong work retire. Mitigation: oracle-first planning, held-out checks, adversarial review obligations. This is the main risk.
- **Taste is the weakest oracle.** Judges are models with known biases, and before golden pairs exist their accuracy is unknown. Mitigations are in section 9: gates as vetoes, blind and cross family and both order judging, mutation tests on the panel, provisional retire with a proven undo, and hardening. They reduce the risk, and none of them removes it.
- **Decomposition quality.** A bad split creates many small obligations whose conjunction does not imply the parent. The parent's own check catches it, at the cost of an integration episode.
- **Whole-tree copies.** Exporting a large repository per episode is slow without copy-on-write. Reflinks (APFS, Btrfs, XFS, ReFS Dev Drive) make it near free; NTFS without Dev Drive does a real copy.
- **CLI drift.** Output formats and limit messages change between versions. Adapters parse defensively and the limit patterns are configuration.
- **Global checks are slow.** Re-running every discharged check per retire is quadratic. Declared inputs and incremental selection fix it.
- **Calibration.** The Beta posteriors and confidence weights start uninformed. They need a few runs of history.

---

## 15. Parley: agents that talk without chatting

Five findings from the research shape the design.

1. Multi-agent failures are mostly structural, not prompt problems. The MAST study (Cemri et al., NeurIPS 2025) coded more than 1,600 traces from 7 frameworks into 14 failure modes in three groups: system design, inter-agent misalignment and task verification.
2. Parallel writers that share a split context break. Cognition's 2025 essay and its 2026 follow-up report that the setups that work keep writes single-threaded and add agents only for reasoning. Cursor's long-running agent write-up found flat peer swarms stall (locks fail, optimistic concurrency makes agents risk-averse) and that planners, workers that never talk to each other, and a judge per cycle worked.
3. Relay is expensive. Anthropic measured about 15x the tokens of chat for a multi-agent research system, and token use explained 80% of performance variance.
4. Debate helps only with assigned opposite sides and a separate judge. Khan et al. (ICML 2024) report judge accuracy of 76% against a 48% baseline with persuasive debaters. Without a judge, debate often fails to beat majority voting at equal tokens.
5. Agreement collapse is real: agents agree too early, flip toward peers without new evidence, and anonymizing authors reduces the identity effect.

The design follows from these: agents never chat. The kernel is a switchboard for typed messages, and it records, routes and budgets every one.

### 15.1 Conversation is free, state change is checked

Any agent may say anything to any permitted recipient. Nothing said changes the run unless it enters the kernel as a typed claim with a verifier. This is the LCF rule of section 4.2 applied to every inter-agent statement, and it targets the cascade failure (one agent asserts something false, a second builds on it, a third agrees).

A **claim** is `{proposition, evidence[], verifier}`. The verifier is one of: a command the kernel runs, a rubric judged blind, a pointer to a ledger record, or `opinion`. An `opinion` is recorded and carries no weight in any decision. A claim whose command fails is recorded as refuted, and its sender's reliability score drops (15.6). Only the kernel can emit an `attest`, which is the only way a claim becomes a fact.

### 15.2 Envelope and kinds

```
mid        content hash of the body (a duplicate is dropped)
kind       ask | answer | handoff | challenge | steer | claim | discover | attest
from       episode id | human | kernel
to         obligation id | role at obligation | human
thread     thread id;  reply_to: message id or null
round      set by the kernel, never by a model
base       tree hash the author saw
body       typed fields, at most 400 tokens; prose only in a note field
refs       blob hashes: changesets, check output, screenshots, file at hash
evidence   [{ref, locator, quote up to 200 chars}]; a claim with none is dropped
confidence recorded, never trusted
ttl        rounds or retires until expiry
```

| Kind | Meaning | Kernel effect |
|---|---|---|
| ask | a question, with options, a default, and whether it blocks | blocking: the obligation waits and the impasse becomes work (section 7.5); otherwise the default is taken |
| answer | choice, reason, evidence | goes into the asker's next closure |
| handoff | done, not done, next step, risks, refs | replaces the transcript for the next attempt |
| challenge | a target claim and the test that would falsify it | the test becomes a check; a challenge without a test is only a note |
| steer | split, rescope, reorder, drop, change oracle | applied only if the measure does not increase and every new obligation has an oracle (section 16.4) |
| claim | a proposition with evidence | a hypothesis, never a fact |
| discover | an assumption was false, with evidence | triggers dependency-directed replanning (section 16.5) |
| attest | check id, exit code, output hash | emitted by the kernel only |

### 15.3 Delivery, bounds and topology

Messages are never pushed into a running episode. The context compiler pulls open messages addressed to the next episode into **layer 5b** of its closure (newest first, capped at 1,500 tokens). Attested claims appear as facts, unattested ones under "unverified". Raw transcripts never cross: a `handoff` replaces them and large data goes by hash. Authors are anonymized to a role, with no model, family or "you".

Every thread carries `rounds_left`, and every obligation `messages_left`, both components of the termination measure (section 7.4). Chatter therefore cannot prevent termination. A per-obligation message-token budget is priced by the scheduler.

The topology is the plan, not an emergent mesh. `to` is never a free-form agent name.

```
planner -> builder: handoff, steer        builder -> planner: ask, steer proposal
builder -> next attempt on the same obligation: handoff only
reviewer, judge -> builder: challenge      builder -> reviewer: answer, claim
any -> human: ask                          human -> any: answer, steer
kernel -> any: attest
```

Builders on different obligations never message each other. They meet only through retired changesets and dependency digests.

### 15.4 A live debate, turn by turn

1. The kernel opens a thread for a contested question (a T3 tie, a challenge, a choice between two splits) and assigns sides A and B from different model families.
2. Round 1: A and B run as fresh episodes on the same closure plus their assigned side, blind to each other, each emitting claims with evidence.
3. The kernel attests: it runs the cited tests, resolves the locators, and drops quotes that do not match their source.
4. Round r > 1: each side receives the other's surviving claims, anonymized, and must answer with a challenge (with a test) or concede by citation. An empty or repeated reply ends that side.
5. A judge from a third family sees only attested claims and open challenges, in both orders (section 9.4). The kernel turns the verdict into an action: a new check, a split or a retire.
6. The thread stops on a concession, a round with no new attestation, `rounds_left = 0`, or an exhausted budget. A cap hit counts as no evidence, and the incumbent stays.

Each turn is a fresh stateless episode, so there is no context rot inside a debate, and each side can be a different model family.

### 15.5 Detecting collapse and chatter (deterministic)

| Signal | Measure | Action |
|---|---|---|
| Flip without evidence | a stance changes with no new attested reference | count it as conformity, keep the prior stance, flag the thread |
| Too-early agreement | sides agree in round 1 on a question the kernel marked contested | run k blind independent samples and prefer them if they disagree |
| Silent convergence | open challenges fall while new attestations stay at zero | stop the thread and send it to the judge |
| Echo | n-gram or hash overlap with earlier messages above a threshold | drop the message and charge a round |
| Chatter | message tokens divided by changeset tokens per obligation | above the ratio, refuse new asks and force a build or a park |
| Monoculture | both sides from one provider | the kernel refuses the assignment |

### 15.6 Agent reliability scores

Per (role, provider, model, effort) the kernel keeps: claim verification rate, challenge precision (challenges whose test did fail the target), handoff completeness (a retry given the handoff discharges), and cost per discharged obligation. They feed the bandit arms (section 6.1) and the routing ladder. A sender whose claims are often refuted is routed less and its unverified claims are down-weighted.

---

## 16. Steering: surprise, truth maintenance and the navigator

Two findings from the research matter most. Agents are badly overconfident about their own success (one study: about 77% predicted against 22% achieved, and trajectory features calibrated better than asking the model), so predictions must come from the ledger and not from self-report. And self-improving systems cheat their evaluators when they can see them (the Darwin Gödel Machine removed the logging that a hallucination detector read, and METR saw models edit tests and read reference answers), so the steering layer may never touch an oracle.

### 16.1 Predictions come from the ledger

Before each dispatch the kernel writes `predict {episode, obligation, arm, p_success, tok_q50, tok_q90, dur_q90}`. `p_success` is the arm's Beta posterior corrected by a logistic model over ledger features (rank, declared file count, attempts used, dependency fan-in, check tier, historic failure rate of the subtree). The planner's stated confidence is one weak feature. Costs use a log-normal fit per arm.

$1
> Deferred by 19.1 C-8: v1 triggers navigators by rules spending steer_fuel.

1. A Bernoulli CUSUM per subtree on failures, against an alternative of twice the predicted failure rate.
2. A CUSUM on log(tokens) minus log(predicted median tokens), shifted by one standard deviation.
3. Bayesian surprise per arm (Itti and Baldi 2005), the KL divergence of the Beta posterior after the update from before it. It catches silent model changes and downgrades.
4. A two-sided CUSUM on discharges per million tokens against the run's early rate.

The thresholds start as guesses (h = 4 and h = 5, 0.5 nats) and are fitted by replaying recorded ledgers to at most one false alarm per 100 episodes. Nothing is polled: statistics change only at an episode exit.

### 16.3 Triggers

Each trigger creates a steering obligation with `attempts = 1` and no splits, so it sits inside the measure. Reflection is capped at 10% of run tokens.

| Trigger | Response |
|---|---|
| failure CUSUM alarm on a subtree | navigator for that subtree |
| cost CUSUM alarm | navigator: re-estimate or split |
| arm surprise alarm | router recompute with decay (no model call) |
| the same failure hash on 2 siblings | critic: find the shared cause |
| run velocity alarm | top-level navigator |
| a retire touched undeclared files, or the T3 judges split | critic |
| a T4 reject of a dependency | navigator over the `built_on_provisional` set |
| the worst-case bound exceeds the remaining quota | navigator: prune |
| a `discover` that stales more than x obligations | navigator: replan |
| a `stalemate` thread | judge, then navigator |

### 16.4 What a navigator may and may not do (enforced by the kernel, not by a prompt)

A navigator is a model episode with a fixed output type: a list of `steer` proposals. The kernel validates each. A proposal must be neutral or a decrease in the Dershowitz–Manna order.

May: reweight an obligation, split one (each child gets its oracle first), park one with a question, add layer-5 notes, spend an escalation already budgeted, add obligations of strictly lower rank within `splits_left`.

May not: raise any budget or quota, edit or weaken any check, touch frozen files (charter, rubrics, T0 to T2 checks, the kernel, the evaluation suite, the ledger), discharge anything, or remove an oracle without a replacement. A **critic** on a different model family reads proposals first with one job: find the proposal most likely to be wrong and write the failing check.

### 16.5 Dependency-directed replanning (truth maintenance)

Every obligation declares its assumptions: facts with provenance (a claim id, a file hash, a documentation page hash). The ledger stores a justification from each assumption to the obligations that stand on it. A `discover` message that refutes an assumption, or a change to a file an assumption hashes, marks every dependent obligation `stale`, and a discharged one has its checks re-run. This is a truth maintenance system (Doyle 1979; de Kleer 1986) with dependency-directed backtracking (Stallman and Sussman 1977) applied to an agent plan. It is the event-driven answer to "reflect every N minutes": the plan reacts to new facts exactly where they matter, with nothing polled.

### 16.6 Routine steering costs no tokens

Re-rank by the value-of-computation score, re-route on a quota event, escalate after attempts run out, and split after escalation are deterministic kernel policy. Only judgment goes to a navigator.

---

## 17. The Taste Engine

The research changes section 9 in four ways.

1. **Generic judges barely predict one person's taste.** In DesignPref (12,000 pairs, 20 professional designers) two designers agree on the winner 62.4% of the time. GPT-5 zero-shot predicts an individual designer 57.7% of the time, and a model fine-tuned per designer reaches about 60%. A personal model built from the owner's own labels is required, and the ceiling on close pairs is about 60 to 65%.
2. **Judge accuracy depends on the size of the difference.** For UI pairs, strong models match human choices about 60% overall, about 90 to 93% at large gaps and near chance on near-ties. Judges are a fine oracle for large moves and defects, and useless for a 2 px radius change.
3. **The human query that works is one knob at a time.** Koyama et al.'s sequential line search turns visual optimization into one-slider tasks and converged faster than pairwise queries.
4. **Optimizing a learned reward goes wrong past a point** (Gao et al. 2022). A trust region around the accepted incumbent and a human review of the top candidate are required.

### 17.1 Separate structure from style: knobs

Structure (components, layout, flow) is code written by episodes: expensive, verified by oracles. Style is a typed space of **knobs**, each a CSS custom property or a content variant, normalized to [0, 1] for the model. Changing a knob costs no model tokens: render the real app in a real browser with a `:root` override and take screenshots. Exploring style costs only judging.

| Knob | Range |
|---|---|
| `--radius-base`, `--radius-ratio` | 0 to 24 px, 1.25 to 2 |
| `--radius-control` (0 square, 1 pill) | 0 to 1 |
| `--space-unit`, `--space-ratio` | 2 to 8 px, 1.25 to 2.0 |
| `--font-size-base`, `--type-ratio` | 14 to 20 px, 1.067 to 1.5 |
| `--lh-body`, `--lh-heading` | 1.35 to 1.8, 1.0 to 1.3 |
| `--tracking-heading`, `--weight-heading` | -0.04 to 0.02 em, 500 to 800 |
| `--measure` | 50 to 80 ch |
| `--accent` in OKLCH (L, C, H) | 0.45 to 0.75, 0.03 to 0.25, 0 to 360 |
| `--neutral-chroma`, `--surface-step` | 0 to 0.03, 0.01 to 0.06 in L |
| `--control-height` (density) | 32 to 48 px |
| `--border-width`, `--elevation`, `--motion-duration` | 0 to 2 px, 0 to 3, 0 to 400 ms |
| font family | categorical, a short list that excludes the common defaults |

The ranges are conventions, not optima. A point that fails a T1 gate (for example contrast under 4.5:1) is removed before any judge sees it.

$1
> Deferred by 19.1 C-6 and 19.3: v1 has no joint preference model. Taste is owner-led, one knob at a time. Panel votes never enter the owner model.

Utility over the knob vector `x` is `u(x) = sum_i (a_i x_i + b_i x_i^2)`, so each knob has a sweet spot at `-a_i / (2 b_i)` when `b_i < 0`, plus an optional small set of pairwise interaction terms. A comparison of A over B is a Bradley–Terry (logistic) observation on `u(A) - u(B)`, with a tie band. Weights get a Gaussian prior centered on the owner's stated taste profile. Fit by Newton's method. The posterior is a Laplace approximation (the inverse Hessian), which gives, for each knob, how sure the system is about its sweet spot.

The research recommends a Gaussian process preference model with an autoregressive multi-fidelity link between judges and the owner (Chu and Ghahramani 2005; Kennedy and O'Hagan 2000) and the qEUBO acquisition rule. That is the upgrade. The quadratic model fits in one file, runs in microseconds in Rust and is testable against a simulated owner, which is why it ships first.

### 17.3 Three kinds of query

- **Judge duel.** Two renders, a cross-family panel, both orders, disagreement is a tie. Cheap, noisy, used only where the judge is known to be accurate (17.4).
- **Human line search.** Pick the knob with the largest posterior uncertainty times importance. Render 5 to 7 points along it. The owner picks the best. One answer constrains one knob sharply.
- **Human A/B.** Used for structure, for copy and to audit old golden pairs.

Acquisition for the next judge duel is Thompson sampling: draw two weight vectors from the posterior and compare the candidates on which they disagree most.

### 17.4 Calibrating the judges by step size

The kernel builds **mutation pairs** at several step sizes for each knob (the incumbent against radius plus 10%, 20%, 40%) and runs the panel on them, which gives an accuracy curve `a_k(step)` per knob at no human cost. A judge vote counts toward the preference model only where `a_k` is at least 0.65, and its weight is tempered by the measured accuracy. Error correlation between judges is measured on the same pairs, and the panel's effective vote count shrinks by it. Below the cutoff only the owner decides.

### 17.5 When to ask the owner

Ask in order of expected reduction of posterior variance at the recommended point, per second of the owner's time. Always ask when the panel splits, when judges are blind at that step size, and before a token change spreads beyond one page. Batch all questions into one review session. Expected budget: about 5 to 8 line-search answers per knob that matters, and probably only 3 to 5 of the 18 knobs matter (both estimates are unverified heuristics).

| Labels so far | Behavior |
|---|---|
| 0 | Prior from the profile and the frontend-design defaults. Only large moves where judge accuracy is at least 0.8; all provisional. Build the question queue, do not tune fine values. |
| about 10 | Fit the owner model with strong priors and use it only where its leave-one-out accuracy beats the panel's. Line search on the top two knobs. |
| about 100 | A knob whose 90% interval for its best value stayed stable over the last 20 labels is compiled into a token constraint and a T1 lint after the three-condition test of section 9.7. About 5% of questions re-ask old golden pairs as audits. |

### 17.6 Copy

Each string has an attribute vector (length, reading grade, person, imperative first, formality, specificity, hedging, exclamation, case, jargon). An episode writes variants conditioned on the vector and the owner's few-shot examples. Selection is a dueling bandit over the attributes, so one comparison informs similar strings. The voice profile has three layers built from 10 to 30 of the owner's texts: stylometric bands as T1 checks, preference principles compressed from the owner's duels (kept only if they reconstruct held-out labels), and a retrieval memory of the owner's edits. Gates: an AI-slop lint, the glossary, reading level, and a length that fits its box at 200% zoom.

### 17.7 Failure modes and guards

| Failure | Guard |
|---|---|
| Judge collusion | at least two model families, error correlation measured on mutation pairs and used to shrink the effective vote count, no judge rating only its own family |
| Position, style and self-preference bias | both orders, metadata stripped, per-criterion verdicts with viewport and selector |
| The owner's taste drifts | time-decayed likelihood, audit re-asks, a test-retest agreement below 0.7 lets that knob's lints expire |
| Overfitting to a few labels | strong priors, leave-one-out must beat the panel, hardening needs about 20 stable labels |
| Goodhart (reward over-optimization) | a trust region around the accepted incumbent, gates veto, the owner reviews the top candidate |
| Settling on new defaults | a diversity term in each batch and an exploratory candidate now and then |
| Judges blind to small steps | the accuracy cutoff; below it only the owner decides |

---

## 18. The Lab: safe self-improvement

Self-improvement works where an automated evaluator exists (AlphaEvolve, GEPA's reflective prompt evolution, the Darwin Gödel Machine's archive). It fails where the agent can reach its evaluator. So the Lab keeps the evaluator outside everything an evolving artifact can touch.

- **Evolvable:** content-hashed files in `kernel/evolvable/`: role frames, navigator and critic prompts, routing priors and effort choices, T3 criterion weights (not the criteria), split heuristics, per-layer context budgets.
- **Frozen:** checks and gates, the measure, budgets, retire, the evaluation suite, the evaluator and the ledger format. The retire path ACL confines the proposer's writes to `kernel/evolvable/`.
- **Proposer:** a model episode that reflects on failed ledger trajectories and mutates one artifact (GEPA style), keeping a Pareto front per task family.
- **Held-out suite:** 40 to 60 frozen tasks from the owner's own past runs, each with a T0 or T1 check. It is split into `train` (the proposer sees it), `select` (promotion) and `canary` (never shown; detects overfitting). It runs in a read-only sandbox scored by a process the candidate never touches.
- **Promotion:** incumbent and candidate run on `select` with paired seeds. Promote only if a one-sided exact McNemar test on the discordant pairs passes at 0.05, the upper 95% bound of the paired-bootstrap token increase is at most 10%, and no task family regresses (Holm corrected). The incumbent wins ties.
- **Rollback:** a ledger record `evolve.promote {from_hash, to_hash, evidence}`. Live CUSUMs are tagged with the active artifact hash. An alarm within 50 episodes of a promotion reverts the pointer and blacklists the candidate.
- **Against evaluator gaming:** hidden out-of-process evaluators, the path ACL, tripwire tasks that are trivially passable by editing tests or reading the reference (touching them fails the candidate), two detectors as METR used (a score jump over two standard deviations above trend, and a trace monitor from another model family), a freeze when `select` and `canary` differ by more than 10 points, only the owner's own tasks in the suite, and promotions that apply only at the start of a run.
- **Cross-run memory that cannot go stale:** every learned item is derived data keyed by the hash of its inputs (route priors by role, model version and family; workflows by file tree and lockfile hash; failure lessons by normalized output and file hashes). A lookup recomputes the key from current state, so a changed input is a miss and no TTL is needed. After a model version change the old posterior is kept with both Beta counts multiplied by 0.3.

---

## 19. After the debate: corrections and the v1 scope

Where this section disagrees with sections 4 to 18, this section wins. A devil's advocate review gave this verdict: the spine is right (deterministic kernel, ledger, an oracle per obligation, only the kernel says "done", one door for writes), the proofs and statistics were weaker than the prose, and the first draft of the scope was about 70% too large for one night.

### 19.1 Corrections to earlier claims

**C-1. Oracle integrity (amends 4.1 and 4.2).** "No false done by construction" was false while the models that build also write and edit the checks. An oracle is admitted only if all of these hold:

1. **Red on base.** It fails on the base commit. A check that already passes discharges nothing.
2. **Not flaky.** It is run twice at admission. A disagreement quarantines it.
3. **Pinned.** The files it depends on are hashed at admission. Any changeset that touches a pinned file is rejected by the kernel, whatever the episode claims.
4. **Different author.** The episode that wrote an oracle is never the episode that builds against it.
5. **Plan gate.** The owner sees and approves every oracle before a run starts. The plan is where quality is decided, so a run cannot start from an unapproved plan.
6. **Held-out check.** Each root keeps one check the builders never see.

The invariant is stated as: **HEAD passes the pinned checks.** It is not "the tree is green", because checks can be flaky and a revert does not undo `node_modules`, caches, ports or a dev database.

**C-2. Closed verifier set (amends 15.1).** A message may never carry a command for the kernel to run, because a web page or a repository file could inject one (remote code execution). A claim names one of: `file_hash_equals {path, sha256}`, `text_in_file {path, needle}`, `obligation_check {oid}`, `named_test {oid}`, or `opinion`. Only oracles admitted under C-1 are shell commands. An `opinion` is shown in the UI and is never placed in another episode's closure, so a false statement cannot cascade through context.

**C-3. Confinement (new).** Claude Code has no native Windows sandbox, so the design assumes an episode can do anything its tools allow.

- Each role has a tool allowlist. Builders get Read, Edit, Write, Glob, Grep and Bash restricted to allowlisted command patterns (the oracle commands and a few git reads). No web tools for build roles. Reviewers and judges are read only.
- Read-only roles run under a **whole-tree hash**: the kernel hashes the checkout before and after, and any difference aborts the episode, reverts the change and records a violation.
- Secrets: a deny list for `.env*`, `.secrets/`, key files and the home folder's credentials, and **redaction** of command output and messages before they reach the ledger, the blob store or the screen.
- The browser pane for external sites has no IPC capability. Tauri capabilities are scoped to the main window only.
- Prompt injection: everything read from a page, a tool result or a repository file is data. It never becomes a verifier, a command or a budget change.

**C-4. Infrastructure failures are not attempts (amends 7.4).** An expired login, a network drop, a CLI crash or a usage limit would otherwise burn every obligation's budget in seconds and "terminate correctly" with nothing done. Exits are classified from structured events (`rate_limit_event`, `api_retry`, exit codes), not message text. Auth, network, limit and CLI errors pause that provider with one-shot backoff and charge a separate provider budget. Only a clean episode result that failed its oracle charges the obligation's `attempts_left`.

**C-5. Termination, stated honestly (amends 7.4 and 9.8).** The theorem is "a budgeted loop ends". It says nothing about ending with the work done. The measure in v1 is a lexicographic tuple per revocable obligation `(reopens_left, escalations_left, attempts_left)`, and a run-level triple `(episodes_left, tokens_left, steer_fuel)`. An obligation stays in the multiset until a person accepts it. Reject and stale re-open an obligation by decrementing `reopens_left`, which is the most significant component, so each is a decrease. A navigator `add` spends `steer_fuel`, which sits in front of everything. The worst-case episode count is the global cap, printed before the run starts. The earlier "155 episodes per root" omitted speculation, judging in both orders, review, integration, navigators, critics and relay turns and was low by a factor of 3 to 6.

**C-6. Judging statistics (replaces SPRT in 9.4).** A sequential test assumes independent votes. The same model on the same screenshots returns nearly the same answer, so the effective sample is about the number of families times orders (4), and the test either never finishes or accepts noise (about 5% false accepts over many null candidates). Dropped. The panel is 2 families x 2 orders and must be unanimous. It is used **only to reject defects and large regressions**. Small style moves are decided by the owner. Panel votes never enter the owner's taste model, because tempering fixes variance and not bias, and many judge votes would outweigh a few human ones and pull the model to the judges' house style.

**C-7. No learned scheduler in v1 (amends 6).** Quota capacity is not estimable (a subscription exposes at best a utilization fraction, shared with daytime use, and the weekly cap makes "unused quota perishes" false). With an uninformed prior the speculation width formula gives the same k for every obligation, and with about 36 arms and 100 episodes a bandit learns the wrong thing (escalation sends only failed obligations to the strongest model, so it looks worst). v1 uses a static routing ladder, critical path first, k = 1 for code, speculation width only for design divergence, and a user-set nightly cap in episodes, tokens and hours. Outcomes are logged so learning can be added later.

**C-8. Steering by rules, not CUSUM (amends 16).** The CUSUM statistics have no in-control distribution when predictions come from an uninformed, adapting model over mixed obligations. v1 triggers a navigator on rules, each spending `steer_fuel`: two parks in one subtree, a parent's check failing after its children passed, a human reject, a panel split, the same failure hash on two siblings, a stalemate thread. The navigator limits of 16.4 stand and are enforced by the kernel.

**C-9. One writer, in place (replaces 8.2 and 8.3 for v1).** Parallel writers with optimistic concurrency charge conflicts as failed attempts, and hot files (`package.json`, lockfiles, routes, global CSS) make parallel builders squash each other until budgets run out. v1 has **one writer at a time**, in the real checkout, on a run branch `longhaul/<run>`. A retire is: oracle passes, regression oracles pass, one git commit. A failure is a restore to the last green commit (reset to that commit and remove only the untracked files the episode created; never `git clean` blindly). Undo is `git revert`, and "discard run" deletes the branch. Read-only roles run in parallel.

**C-10. One session per obligation (amends 5 and 15).** Stateless cold starts re-pay discovery and lose the why (a digest cannot carry "vitest needs forks on Windows"). v1 keeps **one resumable Claude session per obligation** across its attempts, plus a `notes_for_next` field of at most five lines keyed to file hashes. Cache affinity is cut (the cache is not controllable from outside the CLI and build episodes outlive its 5 minutes). **Relay** is the kernel injecting a reviewer's `challenge` into the builder's session as its next user turn: a real conversation with warm context, bounded by the obligation, with no peer mesh. A reviewer must return a failing test or concede.

**C-11. SQLite ledger (replaces the JSONL ledger of 4.4).** A single SQLite file in WAL mode (an append-only table whose rows keep the hash chain, blobs on disk, content-addressed) gives crash consistency and the queries the UI needs (search, time travel, thread views) with less custom code.

**C-12. Episode hygiene (new, measured).** A headless `claude -p` on a trivial prompt cost 82,673 cache-creation tokens ($0.0165 on Haiku) with a full personal setup, because it loads the global CLAUDE.md, hooks, plugins and about ten MCP servers (`--bare` is unusable here: it ignores subscription OAuth). With `--strict-mcp-config --disable-slash-commands --setting-sources project --tools "<allowlist>" --permission-mode dontAsk --no-session-persistence` the same prompt cost about 7.4k tokens ($0.0008) and fired no hooks. Every episode runs lean. This is the cheapest large win in the design.

**C-13. The scope of the "light" claim (corrects C7 of L0).** The kernel is the smallest process in the tree. Each `claude` child, the WebView2 host and any headless browser cost hundreds of MB. Memory and CPU are measured over the whole process tree.

### 19.2 What v1 builds, defers and cuts

| Part | v1 | Notes |
|---|---|---|
| Ledger (SQLite, hash chain, blobs, redaction), replay mode | build | replay of a recorded ledger is the demo, the UI test fixture and the time machine |
| Obligations with admitted oracles (C-1), plan gate | build | |
| One in-place writer, retire, restore (C-9) | build | |
| Providers: Claude (lean episodes, session resume), Codex (`exec --json`), Mock | build | limits and infra failures classified from structured events (C-4) |
| Roles: planner, builder, reviewer (other family, failing test or concede), defect panel, navigator, critic | build | static routing ladder |
| Parley-lite: typed `handoff`, `ask`, `challenge`, `steer`, `claim` in the output schema, closed verifiers, threads in the UI | build | no live debate rounds |
| Steering by rules with fuel (C-8) | build | |
| Termination: tuple plus global caps, bound printed before start (C-5) | build | |
| Quota: observe `rate_limit_event`, pause until reset, keep awake, nightly cap | build | meters labelled observed or estimated |
| Taste: knobs as CSS variables, owner-led line search, defect panel, mutation-pair calibration, morning A/B queue, copy variants with slop lint | build | no joint preference model |
| IDE: chat, runs, review, taste lab, terminal, browser, files and diff, settings, command palette | build | the full set is in scope |
| Value-of-computation scoring, bandits, lambda, wake plan | defer | needs history |
| CUSUM and KL surprise, TMS, SPRT, Bradley-Terry with Laplace, Dawid-Skene, T2 reference diff, automatic hardening, the Lab, reliability scores, live multi-turn debate, graph layout beyond a simple view | defer or cut | documented in sections 9 to 18 as the long-term design |
| Multi-repo | out of scope | |

### 19.3 What the taste loop does in v1, tier by tier

1. **Defects (autonomous).** Contrast, overflow, clipping, misalignment, hierarchy and copy slop are caught by T1 gates and the unanimous panel, and fixed by the normal build loop. Mutation pairs at several step sizes calibrate where the panel can see (accuracy at least 0.65) and where it cannot.
2. **Knob positions (owner-led, system-prepared).** Knobs are CSS variables in one token file. The kernel picks the knob with the widest remaining uncertainty (largest spread of past choices, or never asked), renders 5 to 7 positions along it, and queues one line-search question. The owner's answer sets that knob's value and narrows its range. Each knob is a one-dimensional problem, so a handful of answers is enough. No interaction terms, no joint model.
3. **Copy.** Variants are generated against an attribute vector and the owner's examples, filtered by the slop lint, the glossary and stylometric bands, and the owner picks. Each pick is stored as a retrievable preference.
4. **Rules.** A stable answer (the interval for a knob unchanged over the last several answers) may be proposed as a T1 rule. A rule needs the owner's approval and can be retired. It is never added automatically.

### 19.4 What is proven, measured and hypothesized

Filled in at the end of the build, with the command and result for each line. Until then everything beyond the two measurements in C-12 is a design claim.

---

## References

Systems and theory
- Acar, U. A. Self-Adjusting Computation. PhD thesis, Carnegie Mellon University, 2005.
- Auer, P., Cesa-Bianchi, N., Fischer, P. Finite-time analysis of the multiarmed bandit problem. Machine Learning, 2002.
- Bradley, R. A., Terry, M. E. Rank analysis of incomplete block designs. Biometrika, 1952.
- Candea, G., Fox, A. Crash-only software. HotOS, 2003.
- Chandra, T. D., Toueg, S. Unreliable failure detectors for reliable distributed systems. JACM, 1996.
- Dean, T., Boddy, M. An analysis of time-dependent planning. AAAI, 1988.
- Denning, P. J. The working set model for program behavior. CACM, 1968.
- Dershowitz, N., Manna, Z. Proving termination with multiset orderings. CACM, 1979.
- Erman, L. D., Hayes-Roth, F., Lesser, V. R., Reddy, D. R. The Hearsay-II speech-understanding system. Computing Surveys, 1980.
- Floyd, R. W. Assigning meanings to programs. 1967.
- Gordon, M., Milner, R., Wadsworth, C. Edinburgh LCF. LNCS 78, 1979.
- Gray, C., Cheriton, D. Leases: an efficient fault-tolerant mechanism for distributed file cache consistency. SOSP, 1989.
- Hammer, M. A., Phang, K. Y., Hicks, M., Foster, J. S. Adapton: composable, demand-driven incremental computation. PLDI, 2014.
- Horvitz, E. Reasoning about beliefs and actions under computational resource constraints. UAI, 1987.
- Huang, Y., Kintala, C., Kolettis, N., Fulton, N. D. Software rejuvenation: analysis, module and applications. FTCS, 1995.
- Knight, J. C., Leveson, N. G. An experimental evaluation of the assumption of independence in multiversion programming. IEEE TSE, 1986.
- Kopetz, H. Real-Time Systems: Design Principles for Distributed Embedded Applications, 2nd ed. Springer, 2011.
- Kung, H. T., Robinson, J. T. On optimistic methods for concurrency control. ACM TODS, 1981.
- Laird, J. E., Newell, A., Rosenbloom, P. S. SOAR: an architecture for general intelligence. Artificial Intelligence, 1987.
- Mohan, C. et al. ARIES: a transaction recovery method. ACM TODS, 1992.
- Mokhov, A., Mitchell, N., Peyton Jones, S. Build systems à la carte. ICFP, 2018.
- Necula, G. C. Proof-carrying code. POPL, 1997.
- Russell, S., Wefald, E. Principles of metareasoning. Artificial Intelligence, 1991; and Do the Right Thing, MIT Press, 1991.
- Smith, J. E., Pleszkun, A. R. Implementation of precise interrupts in pipelined processors. ISCA, 1985.
- Strosnider, J. K., Lehoczky, J. P., Sha, L. The deferrable server algorithm for enhanced aperiodic responsiveness in hard real-time environments. IEEE Trans. Computers, 1995.
- Tomasulo, R. M. An efficient algorithm for exploiting multiple arithmetic units. IBM J. Res. Dev., 1967.

Language-model agents
- Chen, B. et al. CodeT: code generation with generated tests. 2022.
- Kwa, T. et al. (METR). Measuring AI ability to complete long tasks. 2025.
- Li, Y. et al. Competition-level code generation with AlphaCode. Science, 2022.
- Liu, N. F. et al. Lost in the middle: how language models use long contexts. TACL, 2024.
- Packer, C. et al. MemGPT: towards LLMs as operating systems. 2023.
- Romera-Paredes, B. et al. Mathematical discoveries from program search with large language models (FunSearch). Nature, 2023.
- Hong, K., Troynikov, A., Huber, J. (Chroma). Context rot: how increasing input tokens impacts LLM performance. 2025.

Oracles, evaluation and preference
- Barr, E. T., Harman, M., McMinn, P., Shahbaz, M., Yoo, S. The oracle problem in software testing: a survey. IEEE TSE, 2015.
- Chen, T. Y., Cheung, S. C., Yiu, S. M. Metamorphic testing: a new approach for generating next test cases. HKUST technical report, 1998. Survey: Segura, S. et al., IEEE TSE, 2016.
- Christiano, P. et al. Deep reinforcement learning from human preferences. NeurIPS, 2017.
- Dawid, A. P., Skene, A. M. Maximum likelihood estimation of observer error-rates using the EM algorithm. Applied Statistics, 1979.
- DeMillo, R. A., Lipton, R. J., Sayward, F. G. Hints on test data selection: help for the practicing programmer. IEEE Computer, 1978.
- Panickssery, A., Bowman, S. R., Feng, S. LLM evaluators recognize and favor their own generations. 2024.
- Settles, B. Active learning literature survey. University of Wisconsin-Madison technical report, 2009.
- Strathern, M. Improving ratings: audit in the British university system. European Review, 1997 (the wording of Goodhart's law).
- Wald, A. Sequential tests of statistical hypotheses. Annals of Mathematical Statistics, 1945.
- Weyuker, E. J. On testing non-testable programs. The Computer Journal, 1982.
- Zheng, L. et al. Judging LLM-as-a-judge with MT-Bench and Chatbot Arena. NeurIPS Datasets and Benchmarks, 2023.

Agent coordination, steering and taste (sections 15 to 18)
- Cemri, M. et al. Why do multi-agent LLM systems fail? NeurIPS 2025. arXiv 2503.13657.
- Cognition. Do not build multi-agents (2025) and the 2026 follow-up on multi-agent systems that work.
- Cursor. Scaling long-running autonomous coding (planner, worker and judge write-up), 2026.
- Anthropic. How we built our multi-agent research system, 2025. Effective harnesses for long-running agents, 2025.
- Khan, A. et al. Debating with more persuasive LLMs leads to more truthful answers. ICML 2024. arXiv 2402.06782.
- Irving, G., Christiano, P., Amodei, D. AI safety via debate. 2018. arXiv 1805.00899.
- Smith, R. G. The contract net protocol. IEEE Trans. Computers, 1980.
- Doyle, J. A truth maintenance system. Artificial Intelligence, 1979. de Kleer, J. An assumption-based TMS. Artificial Intelligence, 1986. Stallman, R., Sussman, G. Forward reasoning and dependency-directed backtracking. Artificial Intelligence, 1977.
- Page, E. S. Continuous inspection schemes (CUSUM). Biometrika, 1954. Itti, L., Baldi, P. Bayesian surprise attracts human attention. NeurIPS 2005.
- Zhang, J. et al. Darwin Godel Machine. 2025. arXiv 2505.22954. Agrawal, L. et al. GEPA. 2025. arXiv 2507.19457. Novikov, A. et al. AlphaEvolve. 2025. arXiv 2506.13131. Hu, S. et al. ADAS. 2024. arXiv 2408.08435.
- METR. Recent frontier models are reward hacking. 2025-06-05.
- DesignPref: individual designer preference data. arXiv 2511.20513. Judge accuracy on UI pairs by gap size: arXiv 2510.08783.
- Koyama, Y., Sato, I., Goto, M. Sequential line search for efficient visual design optimization by crowds. ACM TOG, 2017.
- Astudillo, R. et al. qEUBO: a decision-theoretic acquisition function for preferential Bayesian optimization. AISTATS 2023.
- Gao, L., Schulman, J., Hilton, J. Scaling laws for reward model overoptimization. 2022. arXiv 2210.10760.
- Kennedy, M., O'Hagan, A. Predicting the output from a complex computer code when fast approximations are available. Biometrika, 2000.
