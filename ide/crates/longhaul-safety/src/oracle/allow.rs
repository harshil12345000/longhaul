//! The command allowlist for build roles (DESIGN 19.1 C-3).
//!
//! - [`matches`]: does a command line fit a pattern? `*` matches any run of ordinary characters
//!   but never a shell metacharacter, so `cargo test*` allows `cargo test -p x` and refuses
//!   `cargo test; rm -rf /`, `cargo test && curl ..`, `cargo test $(..)` and a second line.
//! - [`to_claude_allowed_tools`]: turns patterns into Claude Code `--allowedTools` entries:
//!   `cargo test*` becomes `Bash(cargo test:*)`, `pnpm check` becomes `Bash(pnpm check)`.
//! - [`cd_root_forms`] and [`claude_cd_root_rules`]: the only compound commands ever allowed, the literal
//!   `cd <episode folder> && <declared check>` and its quoted twin, as exact rules.
//! - Check launchers: [`launcher_file_name`], [`launcher_script`], [`launcher_command`] and
//!   [`claude_launcher_rules`]. A check the builder cannot type as one plain command (an inline `node -e '...'`, a
//!   pipe, a quoted path) is written by the kernel into a launcher file outside the repository, and the builder may run
//!   exactly that file, as one fixed command, never a blanket shell allow. The launcher runs the declared check in the
//!   repository root through the same platform shell as the oracle runner.
//! - [`claude_git_file_rules`]: `git rm` and `git mv`, so a builder can delete and move tracked files. Git
//!   itself refuses paths outside the repository; the kernel's guard throws away any change to a pinned file.
//! - Secrets: [`secret_path_reason`], [`progress_secret_reason`] and [`claude_secret_deny_rules`]: no
//!   episode may open `.env*`, `.secrets/`, `.ssh/`, `*.pem` or key files.

/// Characters that let one command line run more than one command, redirect, or expand.
const META: &[char] = &[';', '&', '|', '<', '>', '`', '$', '(', ')', '%', '^', '!', '\n', '\r'];

fn is_meta(c: char) -> bool {
    META.contains(&c)
}

/// True when `command` fits `pattern`. Literal characters must match exactly (no trimming, case
/// sensitive); `*` matches zero or more characters that are not shell metacharacters.
pub fn matches(pattern: &str, command: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }
    let p: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = command.chars().collect();
    let (mut pi, mut si) = (0usize, 0usize);
    // The last `*` seen and how much of the command it has absorbed so far.
    let mut star: Option<(usize, usize)> = None;
    while si < s.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some((pi, si));
            pi += 1;
        } else if pi < p.len() && p[pi] == s[si] {
            pi += 1;
            si += 1;
        } else if let Some((sp, ss)) = star {
            // Let the star absorb one more character, unless that character is a metacharacter.
            // Refusing here can only refuse more commands, never allow more.
            if is_meta(s[ss]) {
                return false;
            }
            star = Some((sp, ss + 1));
            pi = sp + 1;
            si = ss + 1;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// Claude Code `--allowedTools` entries for the patterns, in order, without duplicates. A pattern
/// with a trailing `*` becomes a prefix rule; one without `*` an exact rule. Patterns that are
/// empty, contain a shell metacharacter, or have a `*` anywhere but the end are dropped, so the
/// builder is denied rather than over-allowed.
pub fn to_claude_allowed_tools(patterns: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in patterns {
        let t = raw.trim();
        if t.is_empty() || t.chars().any(is_meta) {
            continue;
        }
        let entry = match t.strip_suffix('*') {
            Some(prefix) => {
                let prefix = prefix.trim_end();
                if prefix.is_empty() || prefix.contains('*') {
                    continue;
                }
                format!("Bash({prefix}:*)")
            }
            None if t.contains('*') => continue,
            None => format!("Bash({t})"),
        };
        if !out.contains(&entry) {
            out.push(entry);
        }
    }
    out
}

/// A folder name that may be put after `cd` in an allowed command: not empty, no shell metacharacter, no quote,
/// no wildcard, no `..` component.
fn plain_root(root: &str) -> bool {
    !root.trim().is_empty()
        && root == root.trim()
        && !root.chars().any(|c| is_meta(c) || c == '"' || c == '*' || c == '\'')
        && !root.split(['/', '\\']).any(|part| part == "..")
}

/// A check command that may follow `cd <root> &&`: not empty, no shell metacharacter, no wildcard.
fn plain_check(check: &str) -> bool {
    !check.trim().is_empty() && check == check.trim() && !check.chars().any(|c| is_meta(c) || c == '*')
}

/// The literal command lines `cd <root> && <check>` and `cd "<root>" && <check>`, for each episode folder in
/// `roots` and each declared check (D3: builders run their own check, and models like to `cd` first). The unquoted
/// form only for a folder without spaces. A root or a check holding a shell metacharacter, a quote, a wildcard or a
/// `..` component gets no form at all. These are exact strings: [`matches`] allows nothing more than each one.
pub fn cd_root_forms(roots: &[String], checks: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for root in roots.iter().filter(|r| plain_root(r)) {
        for check in checks.iter().filter(|c| plain_check(c)) {
            let mut forms = Vec::new();
            if !root.chars().any(char::is_whitespace) {
                forms.push(format!("cd {root} && {check}"));
            }
            forms.push(format!("cd \"{root}\" && {check}"));
            for f in forms {
                if !out.contains(&f) {
                    out.push(f);
                }
            }
        }
    }
    out
}

/// Claude Code `--allowedTools` entries for [`cd_root_forms`]: each form as an exact `Bash(...)` rule (never a `:*`
/// prefix rule), plus `cd <root>` alone as an exact rule, for a permission check that looks at each part of a
/// compound command. Nothing when no check qualifies.
pub fn claude_cd_root_rules(roots: &[String], checks: &[String]) -> Vec<String> {
    let forms = cd_root_forms(roots, checks);
    if forms.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = forms.iter().map(|f| format!("Bash({f})")).collect();
    for root in roots.iter().filter(|r| plain_root(r)) {
        let mut alone = Vec::new();
        if !root.chars().any(char::is_whitespace) {
            alone.push(format!("Bash(cd {root})"));
        }
        alone.push(format!("Bash(cd \"{root}\")"));
        for a in alone {
            if !out.contains(&a) {
                out.push(a);
            }
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------------------------
// Check launchers
// ------------------------------------------------------------------------------------------------------------------

/// The launcher file name of obligation `oid`'s check: `lh-check-<oid>.cmd` on Windows, `lh-check-<oid>.sh`
/// elsewhere. `None` when the id holds anything but ASCII letters, digits, `-` and `_`.
pub fn launcher_file_name(oid: &str) -> Option<String> {
    if oid.is_empty() || !oid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    Some(if cfg!(windows) { format!("lh-check-{oid}.cmd") } else { format!("lh-check-{oid}.sh") })
}

/// The launcher's text: change into `dir` (the repository root, or the check's own folder in it) and run `check`
/// through the platform shell exactly as the oracle runner does (`cmd /D /S /C "<check>"` on Windows, `sh -c` elsewhere).
/// Refused when the check is empty or spans more than one line, or the folder holds a quote or a line break.
pub fn launcher_script(dir: &std::path::Path, check: &str) -> Result<String, String> {
    if check.trim().is_empty() {
        return Err("the check is empty".into());
    }
    if check.contains(['\n', '\r', '\0']) {
        return Err("the check spans more than one line".into());
    }
    let d = dir.to_string_lossy().to_string();
    if d.contains(['"', '\'', '\n', '\r', '\0', '%']) {
        return Err(format!("the folder {d} holds a character a launcher cannot quote"));
    }
    if cfg!(windows) {
        let d = d.replace('/', "\\");
        // In a batch file `%` starts a variable; doubled, it reaches the inner shell as typed.
        let c = check.replace('%', "%%");
        Ok(format!("@echo off\r\ncd /d \"{d}\" || exit /b 1\r\ncmd /D /S /C \"{c}\"\r\nexit /b %errorlevel%\r\n"))
    } else {
        let c = check.replace('\'', "'\\''");
        Ok(format!("#!/bin/sh\ncd '{d}' || exit 1\nexec sh -c '{c}'\n"))
    }
}

/// The command line a builder types to run the launcher at `path`: the path in double quotes, with forward slashes.
pub fn launcher_command(path: &std::path::Path) -> String {
    format!("\"{}\"", path.to_string_lossy().replace('\\', "/"))
}

/// Exact Claude Code rules that allow running the launcher at `path` and nothing else: the quoted path with forward
/// slashes, the quoted path as written, and the bare path when it has no space. Never a `:*` prefix rule, so no
/// argument and no second command can follow. Nothing when the path holds a shell metacharacter, a quote or `*`.
pub fn claude_launcher_rules(path: &std::path::Path) -> Vec<String> {
    let raw = path.to_string_lossy().to_string();
    if raw.chars().any(|c| is_meta(c) || c == '"' || c == '\'' || c == '*') {
        return Vec::new();
    }
    let fwd = raw.replace('\\', "/");
    let mut out = Vec::new();
    for form in [format!("\"{fwd}\""), format!("\"{raw}\""), fwd.clone(), raw.clone()] {
        if (form.starts_with('"') || !form.chars().any(char::is_whitespace)) && !out.contains(&format!("Bash({form})")) {
            out.push(format!("Bash({form})"));
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------------------------
// Delete and move
// ------------------------------------------------------------------------------------------------------------------

/// The Claude Code rules that let a builder delete and move tracked files: `git rm` and `git mv` with any paths.
/// Git refuses a path outside the repository; Claude Code checks every part of a compound command on its own, so
/// nothing can follow them; the guard throws away a change that touches a pinned file.
pub fn claude_git_file_rules() -> Vec<String> {
    vec!["Bash(git rm:*)".into(), "Bash(git mv:*)".into()]
}

// ------------------------------------------------------------------------------------------------------------------
// Secrets
// ------------------------------------------------------------------------------------------------------------------

/// `.env` files that hold no secret by convention, and may be read.
const ENV_EXAMPLES: &[&str] = &[".env.example", ".env.sample", ".env.template", ".env.dist"];

/// Why an episode may not open `path` (repository relative or absolute, either slash), or `None` when it may.
/// Refused: any `.env` or `.env.*` file (but `.env.example`, `.env.sample`, `.env.template`, `.env.dist`), anything
/// under a `.secrets` or `.ssh` folder, `*.pem`, `*.key`, `*.p12`, `*.pfx`, and private SSH keys (`id_rsa`,
/// `id_dsa`, `id_ecdsa`, `id_ed25519`, without `.pub`). Case insensitive.
pub fn secret_path_reason(path: &str) -> Option<String> {
    let p = path.trim().trim_matches(|c| c == '"' || c == '\'' || c == '`').replace('\\', "/").to_lowercase();
    if p.is_empty() {
        return None;
    }
    let parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
    let name = parts.last().copied().unwrap_or("");
    let folder = parts.iter().rev().skip(1).find(|c| **c == ".secrets" || **c == ".ssh" || **c == "~/.ssh");
    let why = if let Some(f) = folder {
        Some(format!("it is inside a {f} folder"))
    } else if (name == ".env" || name.starts_with(".env.")) && !ENV_EXAMPLES.contains(&name) {
        Some("it is an environment file (.env)".to_string())
    } else if [".pem", ".key", ".p12", ".pfx"].iter().any(|x| name.ends_with(x)) {
        Some("it is a key or certificate file".to_string())
    } else if ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].iter().any(|k| name.starts_with(k)) && !name.ends_with(".pub") {
        Some("it is a private SSH key".to_string())
    } else if name == ".secrets" || name == ".ssh" {
        Some(format!("it is the {name} folder"))
    } else {
        None
    };
    why.map(|w| format!("Longhaul never lets an episode open secrets: {} was refused because {w}.", path.trim()))
}

/// The secret an episode's progress label shows it touching (`Read .env`, `Edit config/.env.local`,
/// `Bash git diff .env`, `Grep .secrets/`), as a plain reason, or `None`.
pub fn progress_secret_reason(label: &str) -> Option<String> {
    let (tool, target) = label.trim().split_once(' ').unwrap_or((label.trim(), ""));
    if target.is_empty() {
        return None;
    }
    match tool {
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => secret_path_reason(target),
        "Bash" | "Glob" | "Grep" => target
            .split(|c: char| c.is_whitespace() || matches!(c, '=' | ';' | '|' | '&' | '(' | ')' | '<' | '>' | ','))
            .find_map(|tok| {
                let t = tok.trim_matches(|c| c == '"' || c == '\'' || c == '`' || c == '*');
                secret_path_reason(t).or_else(|| {
                    // A pattern that names a secret anywhere: `**/.env*`, `.secrets/**`.
                    let l = t.to_lowercase();
                    (l.contains(".env") && !ENV_EXAMPLES.iter().any(|e| l.contains(e)) || l.contains(".secrets") || l.contains(".ssh"))
                        .then(|| format!("Longhaul never lets an episode open secrets: {t} was refused because it names secrets files."))
                })
            }),
        _ => None,
    }
}

/// Claude Code deny rules (`--disallowedTools`) for every secret above, for Read, Edit and Write. A provider that
/// passes these refuses the tool call before it runs.
pub fn claude_secret_deny_rules() -> Vec<String> {
    let patterns = [
        "**/.env",
        "**/.env.*",
        "**/.secrets/**",
        "**/.ssh/**",
        "~/.ssh/**",
        "**/*.pem",
        "**/*.key",
        "**/*.p12",
        "**/*.pfx",
        "**/id_rsa",
        "**/id_dsa",
        "**/id_ecdsa",
        "**/id_ed25519",
    ];
    let mut out = Vec::new();
    for tool in ["Read", "Edit", "Write"] {
        for p in patterns {
            out.push(format!("{tool}({p})"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_rules() {
        assert!(matches("*", "anything at all"));
        assert!(!matches("*", "a; b"));
        assert!(matches("a*b*c", "axxbyyc"));
        assert!(!matches("a*b*c", "axxbyy"));
        assert!(matches("cargo test*", "cargo test"));
        assert!(!matches("", ""));
    }

    #[test]
    fn interior_star_is_dropped_from_claude_rules() {
        assert!(to_claude_allowed_tools(&["npx * --run".to_string()]).is_empty());
    }
}
