//! Style stored for real: the brief, references and principles of each project, your
//! personal defaults and one component or page scopes, kept as JSON files in the app data folder.
//!
//! - `<data>/style/personal.json`: your personal defaults (shared by every project).
//! - `<data>/style/projects/<key>.json`: one project's own doc, its component scopes and whether it inherits
//!   your personal defaults. `<key>` is a hash of the normalized project folder.
//!
//! Writes are atomic (temp file, then rename) and refused over [`MAX_STYLE_BYTES`]. Generated direction
//! questions are never stored.
//!
//! [`render_brief`] turns a style into the short plain text block Claude reads in every chat of the project
//! (at most [`MAX_BRIEF_CHARS`]): Sure and Likely principles first, then the vibe, then what to avoid. A Guess
//! is left out unless asked for, and a line that holds anything that looks like a secret is dropped.

use super::{now_ms, project_key, redactor};
use crate::files::atomic::write_atomic;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// The most a project's style file (or the personal file) may hold.
pub const MAX_STYLE_BYTES: usize = 2_000_000;
/// The longest brief a chat or a job gets.
pub const MAX_BRIEF_CHARS: usize = 1200;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct StyleVibe {
    pub text: String,
    pub chips: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct StyleReference {
    pub id: String,
    /// `image` or `url`.
    pub kind: String,
    pub src: String,
    pub title: String,
    /// `like` or `not`.
    pub verdict: String,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct StylePrinciple {
    pub id: String,
    /// One of the Style dimensions (`voice`, `layout`, ...).
    pub dimension: String,
    pub text: String,
    /// How many of your picks back it.
    pub answers: u32,
    /// You wrote or edited it yourself.
    pub stated: bool,
    pub evidence: Vec<String>,
    /// Set when this principle replaces an inherited one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub overrides: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct StyleDoc {
    pub vibe: StyleVibe,
    pub references: Vec<StyleReference>,
    pub principles: Vec<StylePrinciple>,
    /// Question ids already answered or skipped.
    pub asked: Vec<String>,
    /// Dimensions you said to stop asking about.
    pub stopped: Vec<String>,
}

/// One component or page scope.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct StylePart {
    pub id: String,
    pub label: String,
    pub doc: StyleDoc,
}

/// Everything the Style page shows for one project (the shape `style.logic.ts` uses).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct StyleState {
    pub project: StyleDoc,
    pub personal: StyleDoc,
    pub parts: Vec<StylePart>,
    /// The project starts from your personal defaults (off for new projects).
    #[serde(rename = "inheritPersonal")]
    pub inherit_personal: bool,
    /// Direction questions. Generated, never stored: always empty from the backend.
    #[ts(type = "Array<unknown>")]
    pub questions: Vec<serde_json::Value>,
}

/// What `style_brief` returns: exactly the text a chat of this project gets, and how it was made.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StyleBrief {
    pub text: String,
    pub chars: u32,
    pub max_chars: u32,
    /// Principles included.
    pub principles: u32,
    /// Guesses left out (not sure enough to send).
    pub guesses_left_out: u32,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct ProjectFile {
    project: String,
    saved: u64,
    doc: StyleDoc,
    parts: Vec<StylePart>,
    inherit_personal: bool,
}

/// Reads and writes style files under `<data>/style`.
#[derive(Clone, Debug)]
pub struct StyleStore {
    dir: PathBuf,
}

impl StyleStore {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { dir: data_dir.join("style") }
    }

    fn project_path(&self, project: &str) -> Result<PathBuf, String> {
        let key = project_key(project).ok_or_else(|| "Open a project folder first.".to_string())?;
        let hash = hex::encode(Sha256::digest(key.as_bytes()));
        Ok(self.dir.join("projects").join(format!("{}.json", &hash[..20])))
    }

    fn personal_path(&self) -> PathBuf {
        self.dir.join("personal.json")
    }

    /// The style of `project`: its own doc and parts, plus your personal defaults. Empty when nothing was saved.
    pub fn get(&self, project: &str) -> Result<StyleState, String> {
        let path = self.project_path(project)?;
        let file: ProjectFile = read_json(&path)?.unwrap_or_default();
        let personal: StyleDoc = read_json(&self.personal_path())?.unwrap_or_default();
        Ok(StyleState { project: file.doc, personal, parts: file.parts, inherit_personal: file.inherit_personal, questions: vec![] })
    }

    /// Saves `state` for `project` (and the personal defaults it carries). Nothing is written when either
    /// file would be over [`MAX_STYLE_BYTES`].
    pub fn set(&self, project: &str, state: &StyleState) -> Result<(), String> {
        let path = self.project_path(project)?;
        let file = ProjectFile {
            project: project.trim().to_string(),
            saved: now_ms(),
            doc: state.project.clone(),
            parts: state.parts.clone(),
            inherit_personal: state.inherit_personal,
        };
        let project_bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
        let personal_bytes = serde_json::to_vec_pretty(&state.personal).map_err(|e| e.to_string())?;
        if project_bytes.len() > MAX_STYLE_BYTES || personal_bytes.len() > MAX_STYLE_BYTES {
            return Err(format!(
                "This style is too big to save (over {} MB). Remove a few large image references and try again.",
                MAX_STYLE_BYTES / 1_000_000
            ));
        }
        write_atomic(&path, &project_bytes).map_err(|e| format!("Could not save the style: {e}"))?;
        write_atomic(&self.personal_path(), &personal_bytes).map_err(|e| format!("Could not save your personal defaults: {e}"))
    }

    /// The brief a chat of `project` gets, from the saved style.
    pub fn brief(&self, project: &str, include_guesses: bool) -> Result<StyleBrief, String> {
        let state = self.get(project)?;
        Ok(brief_of(&state, include_guesses))
    }
}

/// The plain text brief for a job or a chat in `project`, read from `<data_dir>`. Empty when there is no style
/// or it cannot be read. For the kernel's runs (`style_brief` on a run): the same text a chat gets.
pub fn brief_for_project(data_dir: &Path, project: &str) -> String {
    StyleStore::new(data_dir.to_path_buf()).brief(project, false).map(|b| b.text).unwrap_or_default()
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|e| format!("The saved style could not be read ({e}).")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("The saved style could not be read: {e}")),
    }
}

// ------------------------------------------------------------------------------------------------
// The brief (pure)
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Sureness {
    Guess,
    Likely,
    Sure,
}

/// Same rule as `confidence` in `style.logic.ts`: yours is Sure; fewer than three picks is a Guess.
fn sureness(p: &StylePrinciple) -> Sureness {
    if p.stated || p.answers >= 6 {
        Sureness::Sure
    } else if p.answers >= 3 {
        Sureness::Likely
    } else {
        Sureness::Guess
    }
}

/// The principles that apply to the project: its own, then your personal defaults when it inherits them
/// (minus the ones it overrides). Mirrors `effective` in `style.logic.ts`.
fn effective(state: &StyleState) -> Vec<&StylePrinciple> {
    let own = &state.project.principles;
    let replaced: Vec<&str> = own.iter().filter_map(|p| p.overrides.as_deref()).collect();
    let mut out: Vec<&StylePrinciple> = own.iter().collect();
    if state.inherit_personal {
        for p in &state.personal.principles {
            let gone = replaced.contains(&p.id.as_str()) || p.overrides.as_deref().is_some_and(|o| replaced.contains(&o));
            if !gone {
                out.push(p);
            }
        }
    }
    out
}

/// A rule that says what not to do goes under "Avoid".
fn is_ban(text: &str) -> bool {
    let t = text.trim_start().to_lowercase();
    ["never ", "no ", "don't ", "do not ", "avoid ", "not "].iter().any(|w| t.starts_with(w))
}

/// One line of user text: whitespace folded, no line breaks.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The brief text for `state` (see the module docs). Empty when there is nothing worth sending.
pub fn render_brief(state: &StyleState, include_guesses: bool) -> String {
    brief_of(state, include_guesses).text
}

fn brief_of(state: &StyleState, include_guesses: bool) -> StyleBrief {
    let red = redactor();
    let clean = |s: &str| -> Option<String> {
        let line = one_line(s);
        (!line.is_empty() && !red.contains_secret(&line)).then_some(line)
    };
    let mut principles: Vec<(&StylePrinciple, Sureness)> = effective(state).into_iter().map(|p| (p, sureness(p))).collect();
    let guesses_left_out = if include_guesses { 0 } else { principles.iter().filter(|(_, s)| *s == Sureness::Guess).count() as u32 };
    if !include_guesses {
        principles.retain(|(_, s)| *s != Sureness::Guess);
    }
    // Stable: Sure first, then Likely, then Guess, each in the order you wrote them.
    principles.sort_by_key(|(_, s)| std::cmp::Reverse(*s));

    let mut dos: Vec<(String, bool)> = vec![];
    let mut avoid: Vec<(String, bool)> = vec![];
    for (p, s) in &principles {
        let Some(text) = clean(&p.text) else { continue };
        let word = match s {
            Sureness::Sure => "Sure",
            Sureness::Likely => "Likely",
            Sureness::Guess => "Guess",
        };
        let line = format!("- [{word}] {text}");
        if is_ban(&text) { avoid.push((line, true)) } else { dos.push((line, true)) }
    }
    let doc = &state.project;
    for r in doc.references.iter().filter(|r| r.verdict == "not") {
        let what = clean(&r.title).or_else(|| if r.src.starts_with("data:") { None } else { clean(&r.src) });
        let Some(what) = what else { continue };
        let line = match clean(&r.note) {
            Some(note) => format!("- Not like {what}: {note}"),
            None => format!("- Not like {what}"),
        };
        avoid.push((line, false));
    }
    let mut vibe = vec![];
    let chips: Vec<String> = doc.vibe.chips.iter().filter_map(|c| clean(c)).collect();
    if !chips.is_empty() {
        vibe.push(format!("Vibe: {}.", chips.join(", ")));
    }
    if let Some(t) = clean(&doc.vibe.text) {
        vibe.push(t);
    }

    let mut out = String::new();
    let mut count = 0u32;
    let push = |out: &mut String, line: &str| -> bool {
        let extra = if out.is_empty() { 0 } else { 1 };
        if out.chars().count() + extra + line.chars().count() > MAX_BRIEF_CHARS {
            return false;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
        true
    };
    if !dos.is_empty() && push(&mut out, "Principles:") {
        for (line, is_principle) in &dos {
            if !push(&mut out, line) {
                break;
            }
            count += u32::from(*is_principle);
        }
    }
    for line in &vibe {
        if !push(&mut out, line) {
            break;
        }
    }
    if !avoid.is_empty() && push(&mut out, "Avoid:") {
        for (line, is_principle) in &avoid {
            if !push(&mut out, line) {
                break;
            }
            count += u32::from(*is_principle);
        }
    }
    // A heading with nothing under it says nothing.
    while let Some(heading) = ["Principles:", "Avoid:"].into_iter().find(|h| out.ends_with(h)) {
        out.truncate(out.len() - heading.len());
        while out.ends_with('\n') {
            out.pop();
        }
    }
    let text = red.apply(&out);
    StyleBrief { chars: text.chars().count() as u32, text, max_chars: MAX_BRIEF_CHARS as u32, principles: count, guesses_left_out }
}
