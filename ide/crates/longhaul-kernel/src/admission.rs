//! Plan admission: drafts become obligations only through here (DESIGN 19.1 C-1).
//!
//! Each draft's command oracle must be red on the current commit, give the same answer twice, and have its pinned
//! files hashed ([`longhaul_safety::oracle::admit`]). Panel and owner oracles are not run; they are admitted for the
//! plan gate with `red_on_base = false`. A draft that depends on (or refines) a refused draft is refused too, as is
//! a dependency cycle. Ids are given in a deterministic topological order (input order among equals).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use longhaul_core::*;
use longhaul_safety::oracle::{OracleOutcome, Runner, admit_with_evidence, pins};

use crate::episode::ORACLE_OUTPUT_CHARS;
use crate::util::tail;

/// Where the new obligations come from.
pub(crate) struct AdmitCtx<'a> {
    pub repo: &'a Path,
    /// The commit the oracles must be red on (the base, or the last green commit mid run).
    pub base: &'a str,
    pub runner: &'a Runner,
    /// The episode that wrote the drafts (the planner or a navigator); `None` for the owner.
    pub author: Option<Eid>,
    pub caps: &'a Caps,
    pub root_rank: u8,
    pub now: Ms,
    /// The obligations already in the run (a draft may depend on or refine one by id).
    pub existing: &'a [Obligation],
    /// Ids to hand out, in order. Must hold at least as many ids as drafts.
    pub ids: Vec<Oid>,
    /// Every draft without a parent of its own refines this obligation (a split).
    pub parent: Option<Oid>,
}

/// The admitted obligations (in id order) and the refused drafts (key, reason) in the order they were decided.
#[derive(Debug, Default)]
pub(crate) struct AdmitOut {
    pub obligations: Vec<Obligation>,
    pub rejected: Vec<(String, String)>,
    /// One `OracleRun { phase: Admission }` per admitted command check: its failing run on the base commit (O3), with
    /// the same redaction and cap as every other check run.
    pub red_runs: Vec<Event>,
}

/// The admission run of an obligation's check, as a ledger event.
fn red_run(oid: &Oid, oracle: &OracleId, red: &OracleOutcome) -> Event {
    let output = if red.timed_out { format!("The check timed out.\n{}", red.output) } else { red.output.clone() };
    Event::OracleRun { oid: oid.clone(), oracle: oracle.clone(), phase: OraclePhase::Admission, exit_code: red.exit_code, output: tail(&output, ORACLE_OUTPUT_CHARS), duration_ms: red.duration_ms }
}

// ---------------------------------------------------------------------------------------------------------------------
// Trap checks: red only because a file is missing
// ---------------------------------------------------------------------------------------------------------------------

/// `a/b/../c` to `a/c`, lexically, with forward slashes and the drive or root kept.
fn lexical(p: &Path) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut prefix = String::new();
    for c in p.components() {
        match c {
            std::path::Component::Prefix(x) => prefix = x.as_os_str().to_string_lossy().to_string(),
            std::path::Component::RootDir => prefix.push('/'),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::Normal(n) => out.push(n.to_string_lossy().to_string()),
        }
    }
    format!("{prefix}{}", out.join("/")).replace('\\', "/")
}

/// The repository relative form of `abs`, when it lies inside `repo`.
fn rel_in_repo(abs: &Path, repo: &Path) -> Option<String> {
    let root = std::fs::canonicalize(repo)
        .ok()
        .map(|r| {
            let s = r.to_string_lossy().to_string();
            PathBuf::from(s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s))
        })
        .unwrap_or_else(|| repo.to_path_buf());
    let a = lexical(abs);
    let r = lexical(&root);
    let (ak, rk) = (longhaul_safety::paths::path_key(&a), longhaul_safety::paths::path_key(&r));
    let rest = ak.strip_prefix(&format!("{}/", rk.trim_end_matches('/')))?;
    // Keep the file's own spelling.
    let rel = a.get(a.len().checked_sub(rest.len())?..).filter(|r| path_key_eq(r, rest))?;
    longhaul_safety::paths::normalize_rel(rel).ok()
}

fn path_key_eq(a: &str, key: &str) -> bool {
    longhaul_safety::paths::path_key(a) == key
}

/// The text between `start` and the next `end` after it.
fn between<'a>(text: &'a str, start: &str, end: char) -> Option<&'a str> {
    let i = text.find(start)? + start.len();
    let rest = &text[i..];
    rest.find(end).map(|j| &rest[..j])
}

/// Files a red run says are missing, inside the repository, repository relative: Node's
/// `Cannot find module './x'` (resolved from the requiring file in its `Require stack`), and `ENOENT ... '<path>'`
/// or Python's `No such file or directory: '<path>'`. Package names (no leading `.`) are not files.
fn missing_files(output: &str, repo: &Path, run_dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |abs: PathBuf| {
        if let Some(rel) = rel_in_repo(&abs, repo)
            && !out.contains(&rel)
        {
            out.push(rel);
        }
    };
    if let Some(spec) = between(output, "Cannot find module '", '\'')
        && spec.starts_with('.')
    {
        let from = output
            .split("Require stack:")
            .nth(1)
            .and_then(|s| s.lines().map(str::trim).find_map(|l| l.strip_prefix("- ")))
            .map(Path::new)
            .filter(|p| p.is_absolute())
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| run_dir.to_path_buf());
        let mut abs = from.join(spec);
        if abs.extension().is_none() {
            abs.set_extension("js");
        }
        push(abs);
    }
    for marker in ["no such file or directory, open '", "No such file or directory: '"] {
        if let Some(p) = between(output, marker, '\'') {
            let p = Path::new(p);
            push(if p.is_absolute() { p.to_path_buf() } else { run_dir.join(p) });
        }
    }
    out
}

/// A check that is red only because a file is missing: with an empty file in each missing place it passes, so any stub
/// would satisfy it. Returns the refusal in plain words. The stubs (and any folder made for them) are removed again.
async fn trap_refusal(cmd: &str, cwd: Option<&str>, timeout_s: u32, repo: &Path, red_output: &str, runner: &Runner) -> Option<String> {
    let run_dir = match cwd.map(str::trim).filter(|c| !c.is_empty() && *c != ".") {
        Some(rel) => repo.join(rel),
        None => repo.to_path_buf(),
    };
    let missing = missing_files(red_output, repo, &run_dir);
    if missing.is_empty() {
        return None;
    }
    let mut files: Vec<PathBuf> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for rel in &missing {
        let abs = repo.join(rel);
        if abs.exists() {
            continue;
        }
        // Folders made for a stub, outermost first, so they can be removed innermost first.
        let mut new_dirs = Vec::new();
        let mut p = abs.parent();
        while let Some(d) = p {
            if d.exists() || !d.starts_with(repo) {
                break;
            }
            new_dirs.push(d.to_path_buf());
            p = d.parent();
        }
        new_dirs.reverse();
        if new_dirs.iter().any(|d| std::fs::create_dir(d).is_err()) {
            continue;
        }
        dirs.extend(new_dirs);
        if std::fs::write(&abs, b"").is_ok() {
            files.push(abs);
        }
    }
    if files.is_empty() {
        return None;
    }
    let ran = runner.run(cmd, &run_dir, std::time::Duration::from_secs(u64::from(timeout_s))).await;
    for f in files.iter().rev() {
        let _ = std::fs::remove_file(f);
    }
    for d in dirs.iter().rev() {
        let _ = std::fs::remove_dir(d);
    }
    match ran {
        Ok(o) if o.passed() => Some(format!(
            "the check fails today only because {} is missing: with an empty file there it already passes, so a stub would satisfy it. A check must test what the code does",
            missing.join(", ")
        )),
        _ => None,
    }
}

/// Kahn's order over the drafts' in-batch edges (deps and parent), lowest input index first. Drafts in a cycle are
/// returned separately.
fn order(drafts: &[ObligationDraft]) -> (Vec<usize>, Vec<usize>) {
    let index: HashMap<&str, usize> = drafts.iter().enumerate().map(|(i, d)| (d.key.as_str(), i)).collect();
    let mut indeg = vec![0usize; drafts.len()];
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); drafts.len()];
    for (i, d) in drafts.iter().enumerate() {
        for dep in d.deps.iter().chain(d.parent.iter()) {
            if let Some(&j) = index.get(dep.as_str())
                && j != i
            {
                indeg[i] += 1;
                out[j].push(i);
            }
        }
    }
    let mut done = Vec::new();
    let mut ready: std::collections::BTreeSet<usize> = (0..drafts.len()).filter(|&i| indeg[i] == 0).collect();
    while let Some(i) = ready.pop_first() {
        done.push(i);
        for &k in &out[i] {
            indeg[k] -= 1;
            if indeg[k] == 0 {
                ready.insert(k);
            }
        }
    }
    let cyclic = (0..drafts.len()).filter(|i| !done.contains(i)).collect();
    (done, cyclic)
}

/// Admit `drafts`. Never fails as a whole: every draft is either admitted or refused with a plain reason.
pub(crate) async fn admit_drafts(drafts: &[ObligationDraft], ctx: AdmitCtx<'_>) -> AdmitOut {
    let mut out = AdmitOut::default();
    let mut ids = ctx.ids.into_iter();
    // Key to the obligation it became, or None when refused.
    let mut decided: HashMap<String, Option<(Oid, u8)>> = HashMap::new();
    let existing: HashMap<&str, &Obligation> = ctx.existing.iter().map(|o| (o.id.as_str(), o)).collect();

    let mut seen = std::collections::HashSet::new();
    let mut dup = vec![false; drafts.len()];
    for (i, d) in drafts.iter().enumerate() {
        if d.key.trim().is_empty() || !seen.insert(d.key.clone()) || existing.contains_key(d.key.as_str()) {
            dup[i] = true;
        }
    }
    let (topo, cyclic) = order(drafts);
    for &i in &topo {
        let d = &drafts[i];
        let refuse = |out: &mut AdmitOut, decided: &mut HashMap<String, Option<(Oid, u8)>>, reason: String| {
            out.rejected.push((d.key.clone(), reason));
            decided.entry(d.key.clone()).or_insert(None);
        };
        if dup[i] {
            refuse(&mut out, &mut decided, format!("the key {:?} is empty or used twice", d.key));
            continue;
        }
        if d.title.trim().is_empty() {
            refuse(&mut out, &mut decided, "the obligation has no title".into());
            continue;
        }
        // Resolve dependencies and the parent: an admitted draft of this batch or an existing obligation.
        let resolve = |name: &str| -> Result<(Oid, u8), String> {
            match decided.get(name) {
                Some(Some(x)) => Ok(x.clone()),
                Some(None) => Err(format!("it depends on {name}, whose check was refused")),
                None => match existing.get(name) {
                    Some(o) => Ok((o.id.clone(), o.rank)),
                    None => Err(format!("it depends on {name}, which is not in the plan")),
                },
            }
        };
        let mut deps = Vec::new();
        let mut bad = None;
        for dep in &d.deps {
            match resolve(dep) {
                Ok((oid, _)) => deps.push(oid),
                Err(e) => {
                    bad = Some(e);
                    break;
                }
            }
        }
        let parent = match (&d.parent, &ctx.parent) {
            (Some(p), _) => match resolve(p) {
                Ok(x) => Some(x),
                Err(e) => {
                    bad.get_or_insert(e);
                    None
                }
            },
            (None, Some(p)) => existing.get(p.as_str()).map(|o| (o.id.clone(), o.rank)),
            (None, None) => None,
        };
        if let Some(e) = bad {
            refuse(&mut out, &mut decided, e);
            continue;
        }
        let mut red = None;
        let oracle = match &d.oracle {
            OracleKind::Command { cmd, cwd, timeout_s } => match admit_with_evidence(d, ctx.repo, ctx.base, ctx.runner).await {
                Ok(a) => {
                    if let Some(why) = trap_refusal(cmd, cwd.as_deref(), *timeout_s, ctx.repo, &a.red.output, ctx.runner).await {
                        refuse(&mut out, &mut decided, why);
                        continue;
                    }
                    red = Some(a.red);
                    a.oracle
                }
                Err(e) => {
                    refuse(&mut out, &mut decided, e.to_string());
                    continue;
                }
            },
            OracleKind::PanelRubric { rubric, .. } | OracleKind::Human { prompt: rubric } if rubric.trim().is_empty() => {
                refuse(&mut out, &mut decided, "the check is empty".into());
                continue;
            }
            other => {
                let pinned = match pins::hash_pins(ctx.repo, &d.pinned_paths) {
                    Ok(p) => p,
                    Err(e) => {
                        refuse(&mut out, &mut decided, e.to_string());
                        continue;
                    }
                };
                Oracle {
                    id: OracleId::new(d.key.clone()),
                    tier: d.tier,
                    kind: other.clone(),
                    pinned,
                    admission: Some(Admission { red_on_base: false, stable: false, author: None, base_commit: ctx.base.to_string(), at: ctx.now }),
                    held_out: d.held_out,
                }
            }
        };
        let Some(oid) = ids.next() else {
            refuse(&mut out, &mut decided, "the kernel ran out of ids".into());
            continue;
        };
        let rank = match &parent {
            Some((_, r)) => r.saturating_sub(1),
            None => ctx.root_rank,
        };
        let mut oracle = oracle;
        oracle.id = OracleId::new(format!("{oid}.check"));
        if let Some(a) = oracle.admission.as_mut() {
            a.author = ctx.author.clone();
            a.at = ctx.now;
        }
        if let Some(r) = &red {
            out.red_runs.push(red_run(&oid, &oracle.id, r));
        }
        decided.insert(d.key.clone(), Some((oid.clone(), rank)));
        out.obligations.push(Obligation {
            id: oid,
            parent: parent.map(|(p, _)| p),
            title: d.title.trim().to_string(),
            spec: d.spec.clone(),
            deps,
            rank,
            risk: d.risk,
            oracle,
            role: d.role,
            status: ObStatus::Open,
            budget: Budget {
                reopens_left: ctx.caps.reopens_per_obligation,
                escalations_left: ctx.caps.escalations_per_obligation,
                attempts_left: ctx.caps.attempts_per_obligation,
            },
            session: None,
            notes_for_next: Vec::new(),
            weight: if d.weight.is_finite() { d.weight } else { 0.0 },
        });
    }
    for i in cyclic {
        out.rejected.push((drafts[i].key.clone(), "its dependencies form a cycle".into()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(key: &str, deps: &[&str]) -> ObligationDraft {
        ObligationDraft {
            key: key.into(),
            parent: None,
            title: key.into(),
            spec: String::new(),
            deps: deps.iter().map(|s| s.to_string()).collect(),
            risk: Risk::Low,
            role: Role::Builder,
            oracle: OracleKind::Human { prompt: "ok?".into() },
            tier: Tier::T4,
            pinned_paths: vec![],
            held_out: false,
            weight: 1.0,
        }
    }

    #[test]
    fn order_is_topological_and_stable_and_finds_cycles() {
        let drafts = vec![d("b", &["a"]), d("a", &[]), d("c", &[]), d("x", &["y"]), d("y", &["x"])];
        let (topo, cyc) = order(&drafts);
        assert_eq!(topo, vec![1, 0, 2]);
        assert_eq!(cyc, vec![3, 4]);
    }
}
