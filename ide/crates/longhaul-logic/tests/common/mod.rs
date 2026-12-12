//! Shared builders for the longhaul-logic integration tests. Plain constructors, no logic under test.
#![allow(dead_code)]

use longhaul_core::api::*;
use longhaul_core::*;

pub fn oid(s: &str) -> Oid {
    Oid::new(s)
}

pub fn command_oracle(id: &str, cmd: &str) -> Oracle {
    Oracle {
        id: OracleId::new(format!("OR-{id}")),
        tier: Tier::T0,
        kind: OracleKind::Command { cmd: cmd.to_string(), cwd: None, timeout_s: 60 },
        pinned: vec![],
        admission: None,
        held_out: false,
    }
}

/// An open builder obligation with rank 2 and the default budget (reopens 2, escalations 1, attempts 3).
pub fn ob(id: &str) -> Obligation {
    Obligation {
        id: oid(id),
        parent: None,
        title: format!("Title of {id}"),
        spec: format!("Spec of {id}"),
        deps: vec![],
        rank: 2,
        risk: Risk::Low,
        oracle: command_oracle(id, &format!("cargo test --test {}", id.to_lowercase())),
        role: Role::Builder,
        status: ObStatus::Open,
        budget: Budget { reopens_left: 2, escalations_left: 1, attempts_left: 3 },
        session: None,
        notes_for_next: vec![],
        weight: 1.0,
    }
}

pub fn with_status(mut o: Obligation, status: ObStatus) -> Obligation {
    o.status = status;
    o
}

pub fn with_parent(mut o: Obligation, parent: &str) -> Obligation {
    o.parent = Some(oid(parent));
    o
}

pub fn with_deps(mut o: Obligation, deps: &[&str]) -> Obligation {
    o.deps = deps.iter().map(|d| oid(d)).collect();
    o
}

pub fn with_weight(mut o: Obligation, w: f64) -> Obligation {
    o.weight = w;
    o
}

pub fn with_rank(mut o: Obligation, rank: u8) -> Obligation {
    o.rank = rank;
    o
}

pub fn pin(o: &mut Obligation, path: &str) {
    o.oracle.pinned.push(PinnedFile { path: path.to_string(), sha256: "0".repeat(64) });
}

pub fn caps() -> Caps {
    Caps {
        max_episodes: 40,
        max_tokens: 2_000_000,
        max_wall_minutes: Some(480),
        max_steer_fuel: 4,
        attempts_per_obligation: 3,
        escalations_per_obligation: 1,
        reopens_per_obligation: 2,
    }
}

pub fn spec(provider: ProviderKind, model: &str) -> ModelSpec {
    ModelSpec { provider, model: model.to_string(), effort: None }
}

pub fn routing() -> Routing {
    Routing {
        planner: vec![spec(ProviderKind::Claude, "opus")],
        builder: vec![
            spec(ProviderKind::Claude, "sonnet"),
            spec(ProviderKind::Claude, "opus"),
            spec(ProviderKind::Codex, "gpt-5-codex"),
        ],
        reviewer: vec![spec(ProviderKind::Codex, "gpt-5-codex"), spec(ProviderKind::Claude, "opus")],
        judge: vec![
            spec(ProviderKind::Claude, "opus"),
            spec(ProviderKind::Claude, "fable"),
            spec(ProviderKind::Codex, "gpt-5-codex"),
        ],
        navigator: vec![spec(ProviderKind::Claude, "opus")],
        critic: vec![spec(ProviderKind::Codex, "gpt-5-codex")],
    }
}

pub fn run_config() -> RunConfig {
    RunConfig {
        goal: "Ship the demo shop checkout".to_string(),
        repo_path: "C:/work/demo-shop".to_string(),
        branch: "longhaul/r1".to_string(),
        base_commit: "abc123".to_string(),
        routing: routing(),
        caps: caps(),
        allowed_commands: vec!["cargo test*".to_string()],
        redact: vec![],
        keep_awake: false,
    }
}

pub fn fuel() -> Fuel {
    Fuel { episodes_left: 40, tokens_left: 2_000_000, steer_fuel: 4, wall_ms_left: Some(3_600_000) }
}

pub fn obview(o: Obligation) -> ObligationView {
    ObligationView { obligation: o, children: vec![], attempts_used: 0, last_episode: None, last_failure: None, discharged_commit: None }
}

/// A run view over the obligations, with `children` filled from the `parent` fields. Fuel is the default.
pub fn view(obligations: Vec<Obligation>) -> RunView {
    let mut views: Vec<ObligationView> = obligations.iter().cloned().map(obview).collect();
    for v in &mut views {
        let id = v.obligation.id.clone();
        v.children = obligations.iter().filter(|o| o.parent.as_ref() == Some(&id)).map(|o| o.id.clone()).collect();
    }
    RunView {
        summary: RunSummary {
            run: RunId::new("r1"),
            goal: "Ship the demo shop checkout".to_string(),
            status: RunStatus::Running,
            repo_path: "C:/work/demo-shop".to_string(),
            branch: "longhaul/r1".to_string(),
            base_commit: "abc123".to_string(),
            head_commit: "abc123".to_string(),
            created: 0,
            started: Some(0),
            updated: 0,
        },
        config: Some(run_config()),
        obligations: views,
        episodes: vec![],
        threads: vec![],
        cards: vec![],
        knobs: vec![],
        steering: vec![],
        fuel: Some(fuel()),
        bound: Some(Bound { episodes: 40, tokens: 2_000_000, wall_minutes: Some(480) }),
        violations: 0,
        last_seq: 0,
        pending_plan: None,
    }
}

pub fn view_mut<'a>(v: &'a mut RunView, id: &str) -> &'a mut ObligationView {
    v.obligations.iter_mut().find(|o| o.obligation.id.as_str() == id).expect("obligation in view")
}

pub fn record(seq: u64, event: Event) -> Record {
    Record { seq, ts: 1_000 + seq as i64, prev: String::new(), event, hash: String::new() }
}

pub fn draft(key: &str) -> ObligationDraft {
    ObligationDraft {
        key: key.to_string(),
        parent: None,
        title: format!("Draft {key}"),
        spec: format!("Make {key} true"),
        deps: vec![],
        risk: Risk::Low,
        role: Role::Builder,
        oracle: OracleKind::Command { cmd: format!("cargo test --test {key}"), cwd: None, timeout_s: 60 },
        tier: Tier::T0,
        pinned_paths: vec![],
        held_out: false,
        weight: 1.0,
    }
}

pub fn envelope(mid: &str, kind: MsgKind, from: Party, to: Party) -> Envelope {
    Envelope {
        mid: Mid::new(mid),
        kind,
        from,
        to,
        thread: Tid::new("T1"),
        reply_to: None,
        round: 0,
        body: serde_json::json!({ "note": "short" }),
        claims: vec![],
        refs: vec![],
        ts: 10,
    }
}

pub fn claim(cid: &str, verifier: Verifier) -> Claim {
    Claim { cid: Cid::new(cid), proposition: format!("Proposition {cid}"), evidence: vec![], verifier }
}

pub fn episode(eid: &str, oid_: &str, role: Role, attempt: u32, exit: Option<ExitClass>, summary: Option<&str>) -> EpisodeView {
    EpisodeView {
        eid: Eid::new(eid),
        oid: oid(oid_),
        role,
        model: spec(ProviderKind::Claude, "sonnet"),
        attempt,
        state: if exit.is_some() { EpisodeState::Ended } else { EpisodeState::Running },
        exit,
        started: Some(1),
        ended: Some(2),
        usage: Usage::default(),
        progress: vec![],
        summary: summary.map(str::to_string),
    }
}

pub fn mail_item(mid: &str, author: &str, kind: MsgKind, text: &str) -> longhaul_logic::MailItem {
    longhaul_logic::MailItem {
        mid: Mid::new(mid),
        thread: Tid::new("T1"),
        kind,
        author: author.to_string(),
        text: text.to_string(),
        facts: vec![],
        unverified: vec![],
        ts: 10,
    }
}

pub fn project() -> longhaul_logic::ProjectFrame {
    longhaul_logic::ProjectFrame {
        charter: "Build a small shop. Keep it boring and correct.".to_string(),
        repo_map: "src/cart.rs\nsrc/checkout.rs\ntests/".to_string(),
        style_rules: vec!["No dashes in UI copy".to_string(), "Sentence case".to_string()],
    }
}
