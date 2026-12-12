//! Small helpers shared by the kernel modules.

use crate::error::{Error, Result};

/// Run blocking work (SQLite, git, hashing) off the async threads.
pub(crate) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::Task(e.to_string()))
}

/// The last `max` characters of `text`, cut at a character boundary, with a marker when cut.
pub(crate) fn tail(text: &str, max: usize) -> String {
    let n = text.chars().count();
    if n <= max {
        return text.to_string();
    }
    let skip = n - max;
    let mut out = String::from("[...] ");
    out.extend(text.chars().skip(skip));
    out
}

/// The last `n` non empty lines of `text`, each at most 300 characters, joined by line breaks.
pub(crate) fn last_lines(text: &str, n: usize) -> String {
    let all: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    let from = all.len().saturating_sub(n);
    all[from..].iter().map(|l| l.chars().take(300).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// The `O7` style number of an id, if it has one.
pub(crate) fn id_number(id: &str, prefix: char) -> Option<u32> {
    id.strip_prefix(prefix)?.parse().ok()
}

/// Short form of a commit for plain messages.
pub(crate) fn short(sha: &str) -> &str {
    &sha[..sha.len().min(10)]
}

/// Plain name of a role.
pub(crate) fn role_name(role: longhaul_core::Role) -> &'static str {
    longhaul_logic::role_label(role)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_keeps_the_end() {
        assert_eq!(tail("abcdef", 10), "abcdef");
        assert_eq!(tail("abcdef", 2), "[...] ef");
    }

    #[test]
    fn last_lines_skip_blanks_and_keep_the_end() {
        // Indentation is kept (stack traces need it); trailing blanks and empty lines are not.
        assert_eq!(last_lines("\n a \n\n b \nc\n", 2), " b\nc");
        assert_eq!(last_lines("one", 20), "one");
        assert_eq!(last_lines("", 20), "");
    }

    #[test]
    fn id_numbers() {
        assert_eq!(id_number("O12", 'O'), Some(12));
        assert_eq!(id_number("PLAN", 'O'), None);
    }
}
