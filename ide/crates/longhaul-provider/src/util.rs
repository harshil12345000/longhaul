//! Small helpers shared by the adapters: argument safety, display paths, truncation.

use std::path::Path;

use crate::ArgError;

/// Refuse any argument vector that could weaken permissions. Checked on every built command line.
pub(crate) fn check_safe(args: &[String]) -> Result<(), ArgError> {
    for a in args {
        let l = a.to_ascii_lowercase();
        let bad_flag = l.starts_with('-')
            && (l.contains("dangerous")
                || l.contains("bypass")
                || l == "--bare"
                || l == "--full-auto");
        let bad_value = l == "bypasspermissions" || l == "danger-full-access";
        if bad_flag || bad_value {
            return Err(ArgError::Unsafe(a.clone()));
        }
    }
    Ok(())
}

/// A value placed after a flag. It must not look like a flag itself.
pub(crate) fn flag_value(flag: &str, v: &str) -> Result<String, ArgError> {
    if v.trim().is_empty() || v.starts_with('-') {
        return Err(ArgError::BadValue {
            flag: flag.into(),
            value: v.into(),
        });
    }
    Ok(v.to_string())
}

/// A path for a progress label: relative to `cwd` with forward slashes, or only the file name when it
/// is outside `cwd` (so home folders never reach the UI).
pub(crate) fn display_path(p: &str, cwd: &Path) -> String {
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_string();
    let path = norm(p);
    let base = norm(&cwd.to_string_lossy());
    if !base.is_empty() {
        let (pl, bl) = if cfg!(windows) {
            (path.to_ascii_lowercase(), base.to_ascii_lowercase())
        } else {
            (path.clone(), base.clone())
        };
        if let Some(rest) = pl.strip_prefix(&bl)
            && let Some(rel) = rest.strip_prefix('/')
        {
            return path[path.len() - rel.len()..].to_string();
        }
    }
    let looks_relative = !path.starts_with('/') && !path.contains(':') && !path.contains("..");
    if looks_relative {
        return path;
    }
    path.rsplit('/').next().unwrap_or(&path).to_string()
}

/// At most `max` characters, with `...` when cut.
pub(crate) fn short(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    s.chars().take(max).collect::<String>() + "..."
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_flags_are_refused() {
        for bad in [
            "--dangerously-skip-permissions",
            "bypassPermissions",
            "--bare",
            "danger-full-access",
            "--dangerously-bypass-approvals-and-sandbox",
        ] {
            assert!(check_safe(&[bad.to_string()]).is_err(), "{bad}");
        }
        assert!(
            check_safe(&[
                "--permission-mode".into(),
                "dontAsk".into(),
                "never be dangerous".into()
            ])
            .is_ok()
        );
    }

    #[test]
    fn display_paths() {
        let cwd = Path::new("C:\\Work\\Repo");
        assert_eq!(display_path("C:\\Work\\Repo\\src\\a.rs", cwd), "src/a.rs");
        assert_eq!(display_path("C:\\Users\\me\\secret.txt", cwd), "secret.txt");
        assert_eq!(display_path("src/b.rs", cwd), "src/b.rs");
        assert_eq!(display_path("/home/me/x.txt", Path::new("/work")), "x.txt");
        assert_eq!(display_path("/work/y/z.txt", Path::new("/work")), "y/z.txt");
    }

    #[test]
    fn short_cuts_on_chars() {
        assert_eq!(short("héllo wörld", 5), "héllo...");
        assert_eq!(short("ok", 5), "ok");
    }
}
