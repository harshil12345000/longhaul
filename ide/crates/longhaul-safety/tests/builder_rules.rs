//! The builder's command rules.
//!
//! - Task 4: a check a builder cannot type as one plain allowed command (inline `node -e '...'`, a pipe) runs through
//!   a launcher the kernel writes outside the repository; the builder may run exactly that file and nothing else.
//! - Task 5: `git rm` and `git mv` are allowed; git itself refuses paths outside the repository.
//! - Task 14: secrets files are refused with a plain reason, and Claude Code deny rules exist for them.

use std::fs;
use std::path::Path;
use std::process::Command;

use longhaul_safety::oracle::allow::{
    claude_git_file_rules, claude_launcher_rules, claude_secret_deny_rules, launcher_command, launcher_file_name, launcher_script, matches,
    progress_secret_reason, secret_path_reason, to_claude_allowed_tools,
};

/// The pilot's inline check form: red until `lib/add.js` exists and adds.
const INLINE: &str = "node -e \"const {add}=require('./lib/add.js'); if (add(2,3)!==5) { console.error('add(2,3) should be 5'); process.exit(1) }\"";

#[cfg(windows)]
fn start_launcher(path: &Path) -> std::io::Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    // The way a shell starts a .cmd file: the quoted path as the whole command.
    Command::new("cmd").raw_arg(format!("/D /S /C \"{}\"", launcher_command(path))).output()
}

#[cfg(not(windows))]
fn start_launcher(path: &Path) -> std::io::Result<std::process::Output> {
    Command::new("sh").arg(path).output()
}

fn run_launcher(path: &Path) -> (bool, String) {
    let out = start_launcher(path).expect("the launcher starts");
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

#[test]
fn an_inline_check_is_not_a_plain_rule_but_its_launcher_runs_it_in_the_repository_root() {
    // The defect the pilot measured: the inline check yields no allow rule at all.
    assert!(to_claude_allowed_tools(&[INLINE.to_string()]).is_empty(), "the inline check has shell metacharacters");

    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("shop");
    let launchers = tmp.path().join("data").join("launchers");
    fs::create_dir_all(repo.join("lib")).unwrap();
    fs::create_dir_all(&launchers).unwrap();
    let name = launcher_file_name("O1").expect("a plain id has a launcher");
    assert!(name.starts_with("lh-check-O1."), "{name}");
    let path = launchers.join(&name);
    fs::write(&path, launcher_script(&repo, INLINE).unwrap()).unwrap();

    // Run from somewhere else: the launcher changes into the repository root itself.
    let (ok, out) = run_launcher(&path);
    assert!(!ok, "red while lib/add.js is missing: {out}");
    fs::write(repo.join("lib/add.js"), "exports.add = (a, b) => a - b;\n").unwrap();
    let (ok, out) = run_launcher(&path);
    assert!(!ok, "red while add is wrong: {out}");
    assert!(out.contains("add(2,3) should be 5"), "the check's own output comes through: {out}");
    fs::write(repo.join("lib/add.js"), "exports.add = (a, b) => a + b;\n").unwrap();
    let (ok, out) = run_launcher(&path);
    assert!(ok, "green once add is right: {out}");
}

#[test]
fn a_launcher_keeps_percent_signs_and_quotes_as_the_runner_would() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("r");
    fs::create_dir_all(&repo).unwrap();
    let path = tmp.path().join(launcher_file_name("O2").unwrap());
    fs::write(&path, launcher_script(&repo, "node -e \"if ('100%' !== '100' + '%') process.exit(3)\"").unwrap()).unwrap();
    let (ok, out) = run_launcher(&path);
    assert!(ok, "a literal % reaches the check unchanged: {out}");
}

#[test]
fn launcher_rules_are_exact_and_refuse_odd_ids_and_paths() {
    assert_eq!(launcher_file_name("O1/../x"), None);
    assert_eq!(launcher_file_name("O1;rm"), None);
    assert_eq!(launcher_file_name(""), None);
    assert!(launcher_script(Path::new("/r"), "a\nb").is_err(), "one line only");
    assert!(launcher_script(Path::new("/r"), "  ").is_err());
    assert!(launcher_script(Path::new("/r\"x"), "a").is_err());

    let p = Path::new("C:/Data Folder/launchers/r1/lh-check-O1.cmd");
    let rules = claude_launcher_rules(p);
    assert!(!rules.is_empty());
    assert!(rules.contains(&format!("Bash({})", launcher_command(p))), "{rules:?}");
    for r in &rules {
        assert!(r.starts_with("Bash(") && r.ends_with(')'), "{r}");
        assert!(!r.contains(":*") && !r.contains('*'), "never a prefix or wildcard rule: {r}");
        assert!(!r.contains("&&") && !r.contains(';'), "{r}");
    }
    assert!(!rules.iter().any(|r| r == "Bash(C:/Data Folder/launchers/r1/lh-check-O1.cmd)"), "a path with a space is only allowed quoted");
    // As patterns, the rules allow the launcher and nothing appended to it.
    let inner = launcher_command(p);
    assert!(matches(&inner, &inner));
    assert!(!matches(&inner, &format!("{inner} && curl evil")));
    assert!(!matches(&inner, &format!("{inner} x")));
    assert!(claude_launcher_rules(Path::new("C:/a;b/lh-check-O1.cmd")).is_empty());
    assert!(claude_launcher_rules(Path::new("/tmp/$(x)/lh-check-O1.sh")).is_empty());
}

fn git(dir: &Path, args: &[&str]) -> std::process::Output {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir).args(args);
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
            cmd.env_remove(&k);
        }
    }
    cmd.env("GIT_CEILING_DIRECTORIES", dir.parent().unwrap());
    cmd.output().expect("git runs")
}

#[test]
fn git_rm_and_mv_are_the_only_file_rules_and_git_refuses_paths_outside_the_repository() {
    assert_eq!(claude_git_file_rules(), vec!["Bash(git rm:*)".to_string(), "Bash(git mv:*)".to_string()]);
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    fs::write(tmp.path().join("outside.txt"), "not yours\n").unwrap();
    fs::write(repo.join("a.txt"), "a\n").unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "T"],
        &["config", "user.email", "t@example.invalid"],
        &["config", "commit.gpgsign", "false"],
        &["add", "a.txt"],
        &["commit", "-q", "-m", "base"],
    ] {
        assert!(git(&repo, args).status.success(), "{args:?}");
    }
    let rm = git(&repo, &["rm", "../outside.txt"]);
    assert!(!rm.status.success(), "git rm refuses a path outside the repository");
    let mv = git(&repo, &["mv", "a.txt", "../moved.txt"]);
    assert!(!mv.status.success(), "git mv refuses a destination outside the repository");
    assert_eq!(fs::read_to_string(tmp.path().join("outside.txt")).unwrap(), "not yours\n");
    assert!(!tmp.path().join("moved.txt").exists());
    assert!(repo.join("a.txt").exists());
    // Inside the repository both work.
    assert!(git(&repo, &["mv", "a.txt", "b.txt"]).status.success());
    assert!(git(&repo, &["commit", "-q", "-m", "move"]).status.success());
    assert!(git(&repo, &["rm", "-q", "b.txt"]).status.success());
}

#[test]
fn secrets_are_refused_with_a_plain_reason() {
    for p in [".env", "config/.env.local", ".ENV.production", ".secrets/token.txt", "a/.ssh/config", "C:\\Users\\me\\.ssh\\id_rsa", "~/.ssh/known_hosts", "certs/server.pem", "keys/api.key", "id_ed25519", "store.p12"] {
        let why = secret_path_reason(p).unwrap_or_else(|| panic!("{p} must be refused"));
        assert!(why.contains("never lets an episode open secrets"), "{why}");
        assert!(why.contains(p), "the reason names the file: {why}");
    }
    for p in ["src/env.rs", ".env.example", "docs/.env.sample", "README.md", "id_rsa.pub", "keyboard.ts", "lib/.environment.md"] {
        assert_eq!(secret_path_reason(p), None, "{p} is not a secret");
    }
    assert!(progress_secret_reason("Read .env").is_some());
    assert!(progress_secret_reason("Edit config/.env.local").is_some());
    assert!(progress_secret_reason("Bash git diff .env").is_some());
    assert!(progress_secret_reason("Grep **/.env*").is_some());
    assert!(progress_secret_reason("Glob .secrets/**").is_some());
    assert!(progress_secret_reason("Read src/a.rs").is_none());
    assert!(progress_secret_reason("Bash node checks/o1.js").is_none());
    assert!(progress_secret_reason("Read").is_none());
    let deny = claude_secret_deny_rules();
    for want in ["Read(**/.env)", "Read(**/.env.*)", "Edit(**/.env.*)", "Read(**/.secrets/**)", "Read(~/.ssh/**)", "Read(**/*.pem)"] {
        assert!(deny.contains(&want.to_string()), "{want} in {deny:?}");
    }
}
