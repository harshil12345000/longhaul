//! The demo ledger: a deterministic, hash chained, made up night job on Tideline, a habit tracking app, that the
//! UI, the screenshots and the browser mock show.
//!
//! - [`demo_config`]: the run's configuration (also handy in tests).
//! - [`demo_records`]: one night, 22:10 to 02:20 (the first record is [`DEMO_EPOCH_MS`], shown as local time by
//!   the UI): 7 tasks (2 discharged, 1 active, 1 provisional with a review card, 1 parked with a question, 2 open),
//!   each command check with its failing run on base recorded at admission (so Prove it can show red then green),
//!   7 episodes across two roles and two providers, two thrown away steps (a failed check and a timeout, each with
//!   a plain reason and its rejected diff in a `kernel.rejected_diff` Ext), 9 files kept, Claude's five hour window
//!   going from 22% to 43% (21% for the night), a challenge thread with a verified and a refuted claim, one applied
//!   and one rejected steering entry, a Codex usage wait from 00:40 to 02:10, one violation.
//!   The thrown away episodes are E8 and E9 (not E6 and E7) because the browser mock's live continuation adds E6;
//!   renumber them once that mock moves on.
//! - [`dump_json`]: `{ "records": [...], "views": [...] }` with the `RunView` after every record; the
//!   example `dump_demo` prints it for `app/src/lib/ipc/mock/demo.json`.
//!
//! All names, paths, hashes and numbers are invented.

use longhaul_core::api::RunView;
use longhaul_core::ids::*;
use longhaul_core::model::*;
use serde::Serialize;
use serde_json::json;

use crate::blob::sha256_hex;
use crate::error::Result;
use crate::fold::Folder;
use crate::ledger::Chain;

/// 2026-12-10 22:10:00 UTC, the demo run's first record: the night runs from 22:10 to 02:20.
pub const DEMO_EPOCH_MS: i64 = 1_796_940_600_000;
/// The demo run's id.
pub const DEMO_RUN: &str = "demo-shop-1";

const BASE_COMMIT: &str = "3f9c2a1e7b4d5c6e8f9a0b1c2d3e4f5a6b7c8d9e";

/// The clock time `hh:mm:ss` of the demo night (22:10 on the first day to the early hours of the next).
fn at(h: i64, m: i64, s: i64) -> i64 {
    let day_minutes = if h >= 12 { h * 60 + m } else { (h + 24) * 60 + m };
    DEMO_EPOCH_MS + ((day_minutes - (22 * 60 + 10)) * 60 + s) * 1_000
}

/// Minutes and seconds after the first record.
fn ms(min: i64, sec: i64) -> i64 {
    DEMO_EPOCH_MS + (min * 60 + sec) * 1_000
}

/// A believable but invented hash for a label.
fn fake_hash(label: &str) -> String {
    sha256_hex(format!("demo-shop:{label}").as_bytes())
}

fn fake_commit(label: &str) -> String {
    fake_hash(label)[..40].to_string()
}

fn claude(model: &str, effort: Effort) -> ModelSpec {
    ModelSpec { provider: ProviderKind::Claude, model: model.into(), effort: Some(effort) }
}

fn codex(effort: Effort) -> ModelSpec {
    ModelSpec { provider: ProviderKind::Codex, model: "gpt-5-codex".into(), effort: Some(effort) }
}

/// The demo run's configuration.
pub fn demo_config() -> RunConfig {
    RunConfig {
        goal: "Streaks should survive a change of time zone".into(),
        repo_path: "C:/dev/tideline".into(),
        branch: format!("longhaul/{DEMO_RUN}"),
        base_commit: BASE_COMMIT.into(),
        routing: Routing {
            planner: vec![claude("opus", Effort::High)],
            builder: vec![claude("sonnet", Effort::Medium), codex(Effort::Medium), claude("opus", Effort::High)],
            reviewer: vec![codex(Effort::High), claude("opus", Effort::High)],
            judge: vec![claude("haiku", Effort::Low), codex(Effort::Low)],
            navigator: vec![claude("opus", Effort::High)],
            critic: vec![claude("sonnet", Effort::Medium)],
        },
        caps: Caps {
            max_episodes: 40,
            max_tokens: 6_000_000,
            max_wall_minutes: Some(480),
            max_steer_fuel: 6,
            attempts_per_obligation: 3,
            escalations_per_obligation: 1,
            reopens_per_obligation: 1,
        },
        allowed_commands: vec![
            "npm test*".into(),
            "npm run judge*".into(),
            "npm run check".into(),
            "git status".into(),
            "git diff*".into(),
        ],
        redact: vec![],
        keep_awake: true,
    }
}

struct ObSpec<'a> {
    id: &'a str,
    parent: Option<&'a str>,
    title: &'a str,
    spec: &'a str,
    tier: Tier,
    kind: OracleKind,
    pinned: &'a [&'a str],
    risk: Risk,
    weight: f64,
}

fn obligation(s: ObSpec<'_>) -> Obligation {
    let admitted = !matches!(s.kind, OracleKind::Human { .. });
    Obligation {
        id: Oid::new(s.id),
        parent: s.parent.map(Oid::new),
        title: s.title.into(),
        spec: s.spec.into(),
        deps: s.parent.map(|p| vec![Oid::new(p)]).unwrap_or_default(),
        rank: if s.parent.is_some() { 1 } else { 2 },
        risk: s.risk,
        oracle: Oracle {
            id: OracleId::new(format!("K{}", &s.id[1..])),
            tier: s.tier,
            kind: s.kind,
            pinned: s
                .pinned
                .iter()
                .map(|p| PinnedFile { path: (*p).into(), sha256: fake_hash(p) })
                .collect(),
            admission: admitted.then(|| Admission {
                red_on_base: true,
                stable: true,
                author: None,
                base_commit: BASE_COMMIT.into(),
                at: at(22, 10, 18),
            }),
            held_out: false,
        },
        role: Role::Builder,
        status: ObStatus::Open,
        budget: Budget { reopens_left: 1, escalations_left: 1, attempts_left: 3 },
        session: None,
        notes_for_next: vec![],
        weight: s.weight,
    }
}

fn cmd(cmd: &str) -> OracleKind {
    OracleKind::Command { cmd: cmd.into(), cwd: None, timeout_s: 300 }
}

const TRAVEL_QUESTION: &str = "When a user changes time zone, should today follow the new zone at once, or keep the old zone until the day ends?";

fn plan() -> Vec<Obligation> {
    vec![
        obligation(ObSpec {
            id: "O1",
            parent: None,
            title: "A check-in counts for the user's local day",
            spec: "A check-in at 23:30 in Lisbon counts for that day in Lisbon, not for the next day in UTC.",
            tier: Tier::T0,
            kind: cmd("npm test -- tests/streaks/local-day"),
            pinned: &["tests/streaks/local-day.test.ts"],
            risk: Risk::Med,
            weight: 3.0,
        }),
        obligation(ObSpec {
            id: "O2",
            parent: None,
            title: "A streak survives a change of time zone",
            spec: "Flying from Lisbon to Tokyo keeps the streak: no day is skipped and no day is counted twice.",
            tier: Tier::T0,
            kind: cmd("npm test -- tests/streaks/timezone"),
            pinned: &["tests/streaks/timezone.test.ts"],
            risk: Risk::High,
            weight: 2.5,
        }),
        obligation(ObSpec {
            id: "O3",
            parent: None,
            title: "The streak resets only after a whole missed local day",
            spec: "A streak ends after one whole local day with no check-in, never at midnight UTC.",
            tier: Tier::T0,
            kind: cmd("npm test -- tests/streaks/reset"),
            pinned: &["tests/streaks/reset.test.ts"],
            risk: Risk::Low,
            weight: 2.0,
        }),
        obligation(ObSpec {
            id: "O4",
            parent: None,
            title: "The streak badge reads clearly on the weekly summary",
            spec: "The AI judges read the streak badge at 375 and 1280 px: the count and the word days, no clipped digits.",
            tier: Tier::T1,
            kind: cmd("npm run judge -- streak-badge"),
            pinned: &["tests/judge/streak-badge.mjs"],
            risk: Risk::Low,
            weight: 1.5,
        }),
        obligation(ObSpec {
            id: "O5",
            parent: None,
            title: "What today's streak does when the user travels",
            spec: "One behaviour for a change of time zone in the middle of a day, chosen by you.",
            tier: Tier::T4,
            kind: OracleKind::Human { prompt: TRAVEL_QUESTION.into() },
            pinned: &[],
            risk: Risk::Low,
            weight: 1.0,
        }),
        obligation(ObSpec {
            id: "O6",
            parent: Some("O4"),
            title: "Every streak change is written to the history table",
            spec: "Each extend or reset writes a history row with the local date and the zone, never the habit name.",
            tier: Tier::T1,
            kind: cmd("npm test -- tests/api/history"),
            pinned: &["tests/api/history.test.ts"],
            risk: Risk::Low,
            weight: 1.0,
        }),
        obligation(ObSpec {
            id: "O7",
            parent: None,
            title: "Streak code never reads the server's time zone",
            spec: "Nothing in src/streaks asks the server for its zone; the zone comes from the user's settings.",
            tier: Tier::T0,
            kind: cmd("npm run lint -- src/streaks"),
            pinned: &["tools/lint-rules/no-server-zone.js"],
            risk: Risk::Low,
            weight: 1.2,
        }),
    ]
}

/// What each command check printed on the base commit, where it failed (recorded at admission).
const RED_ON_BASE: &[(&str, &str)] = &[
    ("O1", "FAIL tests/streaks/local-day.test.ts > a check-in at 23:30 in Lisbon counts for that day\nexpected '2026-03-29' to be '2026-03-28'\nTests: 1 failed, 13 passed"),
    ("O2", "FAIL tests/streaks/timezone.test.ts > a flight from Lisbon to Tokyo keeps the streak\nexpected 0 to be 12\nTests: 2 failed, 4 passed"),
    ("O3", "FAIL tests/streaks/reset.test.ts > the streak survives until the local day is over\nexpected 0 to be 5\nTests: 4 failed"),
    ("O4", "judges: 1 of 4 read the streak badge clearly; the count is clipped at 375 px"),
    ("O6", "FAIL tests/api/history.test.ts > writes one history row per streak change\ntable \"streak_history\" does not exist"),
    ("O7", "src/streaks/count.ts:14 reads the server's time zone with getTimezoneOffset()"),
];

fn planned(eid: &str, oid: &str, role: Role, model: ModelSpec, lease_s: u32) -> Event {
    planned_attempt(eid, oid, role, model, lease_s, 1)
}

fn planned_attempt(eid: &str, oid: &str, role: Role, model: ModelSpec, lease_s: u32, attempt: u32) -> Event {
    Event::EpisodePlanned {
        eid: Eid::new(eid),
        oid: Oid::new(oid),
        role,
        model,
        attempt,
        lease_s,
        closure: fake_hash(&format!("closure:{eid}")),
    }
}

fn progress(eid: &str, label: &str, detail: Option<&str>) -> Event {
    Event::EpisodeProgress { eid: Eid::new(eid), label: label.into(), detail: detail.map(str::to_string) }
}

fn status(oid: &str, status: ObStatus) -> Event {
    Event::Status { oid: Oid::new(oid), status }
}

fn oracle_run(oid: &str, phase: OraclePhase, code: i32, output: &str, duration_ms: u64) -> Event {
    Event::OracleRun {
        oid: Oid::new(oid),
        oracle: OracleId::new(format!("K{}", &oid[1..])),
        phase,
        exit_code: Some(code),
        output: output.into(),
        duration_ms,
    }
}

fn quota(window: &str, utilization: f64, resets_min: i64, status: &str, at: i64) -> Event {
    Event::Quota {
        sample: QuotaSample {
            provider: ProviderKind::Claude,
            window: window.into(),
            utilization: Some(utilization),
            resets_at: Some(ms(resets_min, 0) / 1_000),
            status: status.into(),
            source: QuotaSource::Observed,
            at,
        },
    }
}

/// Tracks the run's fuel so every `BudgetCharged` is consistent with the usage before it.
struct Tank {
    episodes_left: u32,
    tokens_left: u64,
}

impl Tank {
    fn fuel(&self, at: i64) -> Fuel {
        Fuel { episodes_left: self.episodes_left, tokens_left: self.tokens_left, steer_fuel: 6, wall_ms_left: Some(480 * 60_000 - (at - DEMO_EPOCH_MS)) }
    }

    /// One attempt charged to an obligation after a thrown away step (the run's fuel is unchanged).
    fn attempt(&self, oid: &str, attempts_left: u32, at: i64) -> Event {
        Event::BudgetCharged {
            oid: Some(Oid::new(oid)),
            charge: Charge::Attempt,
            budget_left: Some(Budget { reopens_left: 1, escalations_left: 1, attempts_left }),
            fuel_left: self.fuel(at),
        }
    }

    fn charge(&mut self, usage: &Usage, at: i64) -> Event {
        self.episodes_left = self.episodes_left.saturating_sub(1);
        let spent = usage.input_tokens + usage.output_tokens + usage.cache_creation_tokens;
        self.tokens_left = self.tokens_left.saturating_sub(spent);
        Event::BudgetCharged {
            oid: None,
            charge: Charge::Episode,
            budget_left: None,
            fuel_left: Fuel {
                episodes_left: self.episodes_left,
                tokens_left: self.tokens_left,
                steer_fuel: 6,
                wall_ms_left: Some(480 * 60_000 - (at - DEMO_EPOCH_MS)),
            },
        }
    }
}

fn usage(input: u64, output: u64, cache_read: u64, cache_creation: u64, cost: Option<f64>) -> Usage {
    Usage {
        input_tokens: input,
        output_tokens: output,
        cache_read_tokens: cache_read,
        cache_creation_tokens: cache_creation,
        cost_usd: cost,
    }
}

fn ended(eid: &str, summary: &str, handoff: Option<Handoff>, steer: Vec<SteerProposal>, u: Usage) -> Event {
    Event::EpisodeEnded {
        eid: Eid::new(eid),
        exit: ExitClass::Clean,
        result: Some(EpisodeResult { summary: summary.into(), handoff, steer, ..Default::default() }),
        usage: u,
    }
}

fn evidence(reference: &str, locator: &str, quote: &str) -> Evidence {
    Evidence { reference: reference.into(), locator: Some(locator.into()), quote: Some(quote.into()) }
}

fn image(label: &str) -> Vec<String> {
    vec![fake_hash(&format!("shot:{label}:375")), fake_hash(&format!("shot:{label}:1280"))]
}

fn knob(id: &str, label: &str, unit: &str, kind: KnobKind, (min, max): (f64, f64), value: f64, range: (f64, f64)) -> Knob {
    Knob {
        id: KnobId::new(id),
        label: label.into(),
        css_var: format!("--{id}"),
        unit: unit.into(),
        kind,
        min,
        max,
        value,
        range_lo: range.0,
        range_hi: range.1,
        answers: 0,
        importance: 0.5,
    }
}

fn state_library_proposal() -> SteerProposal {
    SteerProposal {
        ops: vec![SteerOp::Add {
            parent: None,
            draft: ObligationDraft {
                key: "n1".into(),
                parent: None,
                title: "Move all date math to a calendar library".into(),
                spec: "Every zone and day calculation goes through one calendar library instead of plain functions.".into(),
                deps: vec![],
                risk: Risk::High,
                role: Role::Builder,
                oracle: cmd("npm test -- tests/streaks"),
                tier: Tier::T0,
                pinned_paths: vec!["src/streaks".into()],
                held_out: false,
                weight: 1.0,
            },
        }],
        rationale: "Zone math is spread over plain functions; a calendar library would keep it in one place.".into(),
    }
}

/// A thrown away step's change, kept so you can see what was rejected (`kernel.rejected_diff`).
fn rejected_diff(oid: &str, eid: &str, files: &[&str], diff: &str) -> Event {
    Event::Ext { kind: "kernel.rejected_diff".into(), data: json!({ "oid": oid, "eid": eid, "files": files, "diff": diff }) }
}

fn events() -> Vec<(i64, Event)> {
    let mut tank = Tank { episodes_left: 40, tokens_left: 6_000_000 };
    let e8_usage = usage(21_400, 3_050, 88_000, 9_200, Some(0.19));
    let e1_usage = usage(48_210, 6_120, 210_400, 18_800, Some(0.41));
    let e2_usage = usage(31_200, 2_940, 96_000, 0, None);
    let e9_usage = usage(18_900, 1_210, 40_100, 0, None);
    let e3_usage = usage(52_800, 7_300, 140_200, 0, None);
    let e4_usage = usage(39_650, 5_480, 188_900, 12_300, Some(0.33));
    let c1 = fake_commit("O1");
    let c2 = fake_commit("O2");
    let c4 = fake_commit("O4");
    let o1 = Oid::new("O1");
    let thread = Tid::new("T1");

    let mut ev: Vec<(i64, Event)> = vec![(at(22, 10, 0), Event::RunCreated { run: RunId::new(DEMO_RUN), config: demo_config() })];
    // Admission: every command check fails on the base commit, as it should; its output is kept for Prove it.
    for (i, (oid, out)) in RED_ON_BASE.iter().enumerate() {
        let i = i as i64;
        ev.push((at(22, 10, 4 + 2 * i), oracle_run(oid, OraclePhase::Admission, 1, out, 1_200 + 150 * i as u64)));
    }
    ev.extend([
        (
            at(22, 10, 18),
            Event::OracleRejected {
                key: "d7".into(),
                reason: "The check `npm test -- tests/reminders/first-day` already passes on the base commit, so it proves nothing.".into(),
            },
        ),
        (at(22, 10, 18), Event::PlanAdmitted { obligations: plan() }),
        (at(22, 10, 40), Event::PlanApproved { by: Actor::Owner }),
        (at(22, 10, 41), Event::RunStarted),
        (at(22, 10, 42), quota("five_hour", 0.22, 300, "allowed", at(22, 10, 42))),
        // E8: the first try at local days is thrown away: its check fails.
        (at(22, 14, 0), planned_attempt("E8", "O1", Role::Builder, claude("sonnet", Effort::Medium), 900, 1)),
        (at(22, 14, 0), status("O1", ObStatus::Active)),
        (at(22, 14, 1), Event::EpisodeStarted { eid: Eid::new("E8"), session: Some("6f0c1d2e-8a4b-4c3d-9e7f-1a2b3c4d5e6f".into()) }),
        (at(22, 16, 10), progress("E8", "Read src/streaks/localDay.ts", None)),
        (at(22, 19, 30), progress("E8", "Edited src/streaks/localDay.ts", Some("+9 -2"))),
        (at(22, 22, 0), ended("E8", "Counted every check-in in the user's current time zone.", None, vec![], e8_usage.clone())),
        (at(22, 22, 1), tank.charge(&e8_usage, at(22, 22, 1))),
        (
            at(22, 22, 20),
            oracle_run(
                "O1",
                OraclePhase::Candidate,
                1,
                "FAIL tests/streaks/local-day.test.ts > a check-in made before a zone change keeps its own day\nexpected '2026-03-29' to be '2026-03-28'\nTests: 1 failed, 13 passed",
                1_880,
            ),
        ),
        (
            at(22, 22, 21),
            rejected_diff(
                "O1",
                "E8",
                &["src/streaks/localDay.ts"],
                "--- a/src/streaks/localDay.ts\n+++ b/src/streaks/localDay.ts\n@@ -4,6 +4,13 @@\n+export function localDay(at: Date, user: User): string {\n+  // uses the zone the user has now, not the zone of the check-in\n+  return formatInTimeZone(at, user.zone, \"yyyy-MM-dd\");\n+}\n",
            ),
        ),
        (
            at(22, 22, 21),
            Event::RetireRestore {
                oid: o1.clone(),
                eid: Eid::new("E8"),
                to_commit: BASE_COMMIT.into(),
                reason: "The check failed: a check-in made before a zone change was moved to the new zone's day.".into(),
            },
        ),
        (at(22, 22, 21), tank.attempt("O1", 2, at(22, 22, 21))),
        (at(22, 22, 21), status("O1", ObStatus::Open)),
        // E1: the second try at local days is kept.
        (at(22, 24, 0), planned_attempt("E1", "O1", Role::Builder, claude("sonnet", Effort::Medium), 900, 2)),
        (at(22, 24, 0), status("O1", ObStatus::Active)),
        (at(22, 24, 1), Event::EpisodeStarted { eid: Eid::new("E1"), session: Some("6f0c1d2e-8a4b-4c3d-9e7f-1a2b3c4d5e6f".into()) }),
        (at(22, 26, 30), progress("E1", "Read tests/streaks/local-day.test.ts", None)),
        (at(22, 31, 40), progress("E1", "Edited src/streaks/localDay.ts", Some("+64 -18"))),
        (at(22, 37, 5), progress("E1", "Ran npm test -- tests/streaks/local-day", Some("14 passed"))),
        (
            at(22, 40, 0),
            ended(
                "E1",
                "Every check-in now counts for the local day of the zone it was made in; a later zone change does not move it.",
                Some(Handoff {
                    done: vec!["Check-ins counted in the local day".into(), "Each check-in keeps the zone it was made in".into()],
                    not_done: vec![],
                    next_step: "Nothing left for this task.".into(),
                    risks: vec!["The zone at check-in time decides the day; the current zone does not.".into()],
                    refs: vec![format!("src/streaks/localDay.ts@{}", &c1[..12])],
                }),
                vec![],
                e1_usage.clone(),
            ),
        ),
        (at(22, 40, 1), tank.charge(&e1_usage, at(22, 40, 1))),
        (at(22, 40, 30), oracle_run("O1", OraclePhase::Candidate, 0, "14 passed (1.9s)", 1_930)),
        (at(22, 40, 50), oracle_run("O1", OraclePhase::Regression, 0, "14 passed (2.0s)", 2_010)),
        (
            at(22, 41, 0),
            Event::RetireCommit {
                oid: o1.clone(),
                eid: Eid::new("E1"),
                commit: c1.clone(),
                files: vec!["src/streaks/localDay.ts".into(), "src/streaks/count.ts".into(), "tests/streaks/count.test.ts".into()],
            },
        ),
        (at(22, 41, 0), status("O1", ObStatus::Discharged)),
        // E2: a reviewer from the other provider challenges the local day change.
        (at(22, 42, 0), planned("E2", "O1", Role::Reviewer, codex(Effort::High), 1_800)),
        (at(22, 42, 1), Event::EpisodeStarted { eid: Eid::new("E2"), session: None }),
        (at(22, 51, 30), progress("E2", "Read src/streaks/count.ts", None)),
        (
            at(23, 5, 0),
            Event::Message {
                envelope: Envelope {
                    mid: Mid::new("M1"),
                    kind: MsgKind::Challenge,
                    from: Party::Episode { eid: Eid::new("E2") },
                    to: Party::RoleAt { role: Role::Builder, oid: o1.clone() },
                    thread: thread.clone(),
                    reply_to: None,
                    round: 1,
                    body: json!({ "note": "Two things the local day test does not pin down." }),
                    claims: vec![
                        Claim {
                            cid: Cid::new("C1"),
                            proposition: "A check-in keeps the zone it was made in.".into(),
                            evidence: vec![evidence("src/streaks/localDay.ts", "L22-L31", "return localDay(checkin.at, checkin.zone ?? user.zone)")],
                            verifier: Verifier::NamedTest { oid: o1.clone() },
                        },
                        Claim {
                            cid: Cid::new("C2"),
                            proposition: "Days are compared as UTC strings, not as local dates.".into(),
                            evidence: vec![evidence("src/streaks/count.ts", "L40", "for (let d = localDay(today, zone); days.has(d); d = previousDay(d))")],
                            verifier: Verifier::TextInFile { path: "src/streaks/count.ts".into(), needle: "toISOString().slice(0, 10)".into() },
                        },
                    ],
                    refs: vec![format!("src/streaks/localDay.ts@{}", &c1[..12])],
                    ts: at(23, 5, 0),
                },
            },
        ),
        (
            at(23, 6, 0),
            Event::Attested {
                cid: Cid::new("C1"),
                outcome: Attestation::Verified,
                evidence: "The test \"a check-in made before a zone change keeps its own day\" passed on the run branch.".into(),
            },
        ),
        (
            at(23, 6, 0),
            Event::Attested {
                cid: Cid::new("C2"),
                outcome: Attestation::Refuted,
                evidence: "src/streaks/count.ts compares local dates from localDay(), not UTC strings.".into(),
            },
        ),
        (
            at(23, 6, 1),
            Event::Message {
                envelope: Envelope {
                    mid: Mid::new("M2"),
                    kind: MsgKind::Attest,
                    from: Party::Kernel,
                    to: Party::Episode { eid: Eid::new("E2") },
                    thread: thread.clone(),
                    reply_to: Some(Mid::new("M1")),
                    round: 1,
                    body: json!({ "note": "C1 verified. C2 refuted: the streak count compares local dates." }),
                    claims: vec![],
                    refs: vec![],
                    ts: at(23, 6, 1),
                },
            },
        ),
        (
            at(23, 7, 20),
            Event::Message {
                envelope: Envelope {
                    mid: Mid::new("M3"),
                    kind: MsgKind::Answer,
                    from: Party::Episode { eid: Eid::new("E2") },
                    to: Party::Obligation { oid: o1.clone() },
                    thread: thread.clone(),
                    reply_to: Some(Mid::new("M2")),
                    round: 2,
                    body: json!({ "note": "The streak count compares local dates, so a UTC midnight does not break a streak." }),
                    claims: vec![],
                    refs: vec![],
                    ts: at(23, 7, 20),
                },
            },
        ),
        (
            at(23, 8, 0),
            ended(
                "E2",
                "Reviewed local days. A check-in keeps its own zone; local dates, not UTC strings, decide a streak.",
                None,
                vec![],
                e2_usage.clone(),
            ),
        ),
        (at(23, 8, 1), tank.charge(&e2_usage, at(23, 8, 1))),
        // E9: the first try at time zone changes runs out of time and is thrown away.
        (at(23, 9, 0), planned_attempt("E9", "O2", Role::Builder, codex(Effort::Medium), 900, 1)),
        (at(23, 9, 0), status("O2", ObStatus::Active)),
        (at(23, 9, 1), Event::EpisodeStarted { eid: Eid::new("E9"), session: None }),
        (at(23, 11, 40), progress("E9", "Read src/streaks/timezone.ts", None)),
        (at(23, 15, 5), progress("E9", "Edited src/streaks/timezone.ts", Some("+11 -0"))),
        (at(23, 24, 1), Event::EpisodeEnded { eid: Eid::new("E9"), exit: ExitClass::Timeout, result: None, usage: e9_usage.clone() }),
        (at(23, 24, 2), tank.charge(&e9_usage, at(23, 24, 2))),
        (
            at(23, 24, 3),
            rejected_diff(
                "O2",
                "E9",
                &["src/streaks/timezone.ts"],
                "--- a/src/streaks/timezone.ts\n+++ b/src/streaks/timezone.ts\n@@ -3,0 +4,11 @@\n+export function bridgeZoneChange(days: string[], from: string, to: string) {\n+  const shift = offsetHours(to) - offsetHours(from);\n+  // unfinished: a flight across the date line that skips a date is not handled yet\n",
            ),
        ),
        (
            at(23, 24, 3),
            Event::RetireRestore {
                oid: Oid::new("O2"),
                eid: Eid::new("E9"),
                to_commit: c1.clone(),
                reason: "The episode ran out of time and was stopped. Its half done change was thrown away.".into(),
            },
        ),
        (at(23, 24, 3), tank.attempt("O2", 2, at(23, 24, 3))),
        (at(23, 24, 3), status("O2", ObStatus::Open)),
        // E3: the second try at time zone changes is kept.
        (at(23, 25, 0), planned_attempt("E3", "O2", Role::Builder, codex(Effort::Medium), 900, 2)),
        (at(23, 25, 0), status("O2", ObStatus::Active)),
        (at(23, 25, 1), Event::EpisodeStarted { eid: Eid::new("E3"), session: None }),
        (at(23, 25, 40), progress("E3", "Read src/streaks/timezone.ts", None)),
        (at(23, 27, 15), progress("E3", "Edited src/streaks/timezone.ts", Some("+58 -12"))),
        (at(23, 28, 30), progress("E3", "Ran npm test -- tests/streaks/timezone", Some("6 passed"))),
        (
            at(23, 29, 0),
            ended(
                "E3",
                "A streak now survives a change of time zone: a flight from Lisbon to Tokyo skips no day and counts none twice.",
                None,
                vec![state_library_proposal()],
                e3_usage.clone(),
            ),
        ),
        (at(23, 29, 1), tank.charge(&e3_usage, at(23, 29, 1))),
        (at(23, 29, 30), oracle_run("O2", OraclePhase::Candidate, 0, "6 passed (0.8s)", 820)),
        (at(23, 29, 50), oracle_run("O1", OraclePhase::Regression, 0, "14 passed (2.0s)", 2_040)),
        (
            at(23, 30, 0),
            Event::RetireCommit {
                oid: Oid::new("O2"),
                eid: Eid::new("E3"),
                commit: c2.clone(),
                files: vec!["src/streaks/timezone.ts".into(), "src/habits/settings.ts".into(), "src/api/checkins.ts".into()],
            },
        ),
        (at(23, 30, 0), status("O2", ObStatus::Discharged)),
        (
            at(23, 30, 5),
            Event::Steered {
                trigger: None,
                by: Some(Eid::new("E3")),
                proposal: state_library_proposal(),
                verdict: SteerVerdict::Rejected {
                    reason: "It adds work outside the goal. New work must sit below an existing task.".into(),
                },
            },
        ),
        // E4: the streak badge, soft work that waits for your review.
        (at(23, 31, 0), planned("E4", "O4", Role::Builder, claude("sonnet", Effort::Medium), 7_200)),
        (at(23, 31, 0), status("O4", ObStatus::Active)),
        (at(23, 31, 1), Event::EpisodeStarted { eid: Eid::new("E4"), session: Some("b71e4c09-2d3f-4a8b-9c6d-0e1f2a3b4c5d".into()) }),
        (at(23, 42, 10), progress("E4", "Read web/components/StreakBadge.tsx", None)),
        (at(0, 5, 30), quota("five_hour", 0.31, 300, "allowed", at(0, 5, 30))),
        (at(0, 11, 50), progress("E4", "Ran npm run judge -- streak-badge", Some("3 problems"))),
        (
            at(0, 12, 0),
            Event::Violation {
                eid: Some(Eid::new("E4")),
                kind: "secret_in_output".into(),
                detail: "A command printed something that looks like a service key. It was redacted before it was stored.".into(),
            },
        ),
        (
            at(0, 40, 0),
            Event::ProviderPaused {
                provider: ProviderKind::Codex,
                until: Some(at(2, 10, 0)),
                reason: "Usage limit reached. It resets at 02:10.".into(),
            },
        ),
        (at(0, 52, 25), progress("E4", "Edited web/components/StreakBadge.tsx", Some("+92 -31"))),
        (at(1, 20, 2), progress("E4", "Ran npm run judge -- streak-badge", Some("0 problems"))),
        (
            at(1, 28, 0),
            ended(
                "E4",
                "Rebuilt the streak badge so the count and the word days fit at every width.",
                None,
                vec![],
                e4_usage.clone(),
            ),
        ),
        (at(1, 28, 1), tank.charge(&e4_usage, at(1, 28, 1))),
        (at(1, 29, 10), oracle_run("O4", OraclePhase::Candidate, 0, "judges: 4 of 4 read the streak badge clearly at 375 and 1280 px", 4_120)),
        (at(1, 30, 20), oracle_run("O1", OraclePhase::Regression, 0, "14 passed (2.1s)", 2_090)),
        (at(1, 30, 40), oracle_run("O2", OraclePhase::Regression, 0, "6 passed (0.8s)", 840)),
        (
            at(1, 31, 0),
            Event::RetireCommit {
                oid: Oid::new("O4"),
                eid: Eid::new("E4"),
                commit: c4.clone(),
                files: vec!["web/components/StreakBadge.tsx".into(), "web/pages/weekly.tsx".into(), "src/api/checkins.ts".into(), "docs/streak-badge.md".into()],
            },
        ),
        (at(1, 31, 0), status("O4", ObStatus::Provisional)),
        (
            at(1, 31, 1),
            Event::CardCreated {
                card: ReviewCard {
                    id: CardId::new("Q1"),
                    kind: CardKind::Provisional { oid: Oid::new("O4") },
                    title: "Does the streak badge read well on the weekly summary?".into(),
                    detail: "The AI judges read the streak badge at two widths. Keep the change, or send it back with a reason.".into(),
                    options: vec![
                        CardOption { id: "after".into(), label: "New badge".into(), images: image("after"), value: None },
                        CardOption { id: "before".into(), label: "Old badge".into(), images: image("before"), value: None },
                    ],
                    priority: 0.8,
                    created: at(1, 31, 1),
                },
            },
        ),
        (
            at(1, 31, 5),
            Event::KnobSet {
                knob: knob("radius-base", "Corner radius", "px", KnobKind::Continuous, (0.0, 16.0), 6.0, (4.0, 10.0)),
            },
        ),
        (
            at(1, 31, 6),
            Event::KnobSet {
                knob: knob("space-unit", "Badge padding", "px", KnobKind::Ordinal { steps: 4 }, (4.0, 12.0), 8.0, (4.0, 12.0)),
            },
        ),
        // What today's streak does when the user travels is a product decision for you.
        (
            at(1, 55, 0),
            Event::Steered {
                trigger: Some(SteerTrigger::PanelSplit { oid: Oid::new("O5") }),
                by: None,
                proposal: SteerProposal {
                    ops: vec![SteerOp::Park { oid: Oid::new("O5"), question: TRAVEL_QUESTION.into() }],
                    rationale: "The judges split two to two on travel days. It is a product choice no check can settle.".into(),
                },
                verdict: SteerVerdict::Applied,
            },
        ),
        (at(1, 55, 0), status("O5", ObStatus::Parked)),
        (
            at(1, 56, 0),
            Event::CardCreated {
                card: ReviewCard {
                    id: CardId::new("Q2"),
                    kind: CardKind::Question { oid: Some(Oid::new("O5")) },
                    title: "What should today's streak do when the user travels?".into(),
                    detail: TRAVEL_QUESTION.into(),
                    options: vec![
                        CardOption { id: "code".into(), label: "Follow the new zone at once".into(), images: vec![], value: None },
                        CardOption { id: "symbol".into(), label: "Keep the old zone until the day ends".into(), images: vec![], value: None },
                    ],
                    priority: 0.6,
                    created: at(1, 56, 0),
                },
            },
        ),
        (at(2, 10, 0), Event::ProviderResumed { provider: ProviderKind::Codex }),
        (at(2, 10, 5), quota("seven_day", 0.75, 6 * 24 * 60, "allowed_warning", at(2, 10, 5))),
        // E5: the streak reset, still running when the recording ends.
        (at(2, 20, 0), planned("E5", "O3", Role::Builder, claude("sonnet", Effort::Medium), 900)),
        (at(2, 20, 0), status("O3", ObStatus::Active)),
        (at(2, 20, 1), Event::EpisodeStarted { eid: Eid::new("E5"), session: Some("0c9d8e7f-6a5b-4c3d-8e2f-1a0b9c8d7e6f".into()) }),
        (at(2, 20, 20), progress("E5", "Read src/streaks/reset.ts", None)),
        (at(2, 20, 30), quota("five_hour", 0.43, 300, "allowed", at(2, 20, 30))),
        (at(2, 20, 40), progress("E5", "Edited src/streaks/reset.ts", Some("+12 -2"))),
        (
            at(2, 20, 50),
            Event::Ext {
                kind: "taste.query".into(),
                data: json!({ "knob": "radius-base", "kind": "line_search", "values": [4, 6, 8], "card": null }),
            },
        ),
    ]);
    ev
}

/// The demo run's records, hash chained from seq 0.
pub fn demo_records() -> Vec<Record> {
    let mut chain = Chain::new();
    for (ts, event) in events() {
        // Hashing serializes the event with serde_json, which cannot fail for these types: every map key is
        // a string and no Serialize impl in the model returns an error.
        chain.push(ts, event).expect("demo events always serialize");
    }
    chain.into_records()
}

#[derive(Serialize)]
struct Dump<'a> {
    records: &'a [Record],
    views: &'a [RunView],
}

/// The demo run as pretty JSON: `{ "records": [...], "views": [...] }`, where `views[i]` is the
/// `RunView` after `records[i]`.
pub fn dump_json() -> Result<String> {
    let records = demo_records();
    let mut folder = Folder::new();
    let mut views = Vec::with_capacity(records.len());
    for r in &records {
        folder.apply(r);
        views.push(folder.view());
    }
    Ok(serde_json::to_string_pretty(&Dump { records: &records, views: &views })?)
}
