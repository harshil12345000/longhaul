//! Style becomes real: the Style brief and principles are stored per project in the app data folder
//! (atomic writes, a size limit, the project, personal and component scopes), and a pure function renders the
//! short plain text brief Claude reads in every chat of the project.

use longhaul_app_lib::memory::style::{
    MAX_BRIEF_CHARS, MAX_STYLE_BYTES, StyleDoc, StylePart, StylePrinciple, StyleReference, StyleState, StyleStore, StyleVibe, render_brief,
};

fn principle(id: &str, dimension: &str, text: &str, answers: u32, stated: bool) -> StylePrinciple {
    StylePrinciple { id: id.into(), dimension: dimension.into(), text: text.into(), answers, stated, evidence: vec![], overrides: None }
}

fn doc(principles: Vec<StylePrinciple>) -> StyleDoc {
    StyleDoc { principles, ..StyleDoc::default() }
}

fn state(project: StyleDoc) -> StyleState {
    StyleState { project, ..StyleState::default() }
}

#[test]
fn a_saved_style_comes_back_per_project_and_personal_is_shared() {
    let data = tempfile::tempdir().unwrap();
    let store = StyleStore::new(data.path().to_path_buf());
    let a = data.path().join("proj-a");
    let b = data.path().join("proj-b");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let (a, b) = (a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned());

    let empty = store.get(&a).expect("get an unsaved project");
    assert!(empty.project.principles.is_empty() && empty.personal.principles.is_empty() && empty.parts.is_empty());
    assert!(!empty.inherit_personal, "a new project does not inherit personal defaults");

    let mut s = state(doc(vec![principle("p1", "voice", "Buttons say what they do.", 0, true)]));
    s.personal = doc(vec![principle("u1", "color", "Never use purple gradients.", 0, true)]);
    s.parts = vec![StylePart { id: "cart".into(), label: "Cart page".into(), doc: doc(vec![principle("c1", "layout", "Totals sit on the right.", 4, false)]) }];
    s.inherit_personal = true;
    s.questions = vec![serde_json::json!({"id": "q1"})];
    store.set(&a, &s).expect("save a");

    let back = store.get(&a).expect("get a");
    assert_eq!(back.project, s.project);
    assert_eq!(back.personal, s.personal);
    assert_eq!(back.parts, s.parts);
    assert!(back.inherit_personal);
    assert!(back.questions.is_empty(), "generated questions are not stored");

    let other = store.get(&b).expect("get b");
    assert!(other.project.principles.is_empty(), "projects do not see each other's style");
    assert_eq!(other.personal, s.personal, "personal defaults are shared by every project");
    assert!(!other.inherit_personal);

    // Same folder spelled differently on Windows: same style.
    if cfg!(windows) {
        let shouted = format!("{}\\", a.to_uppercase());
        assert_eq!(store.get(&shouted).unwrap().project, s.project);
    }

    // Stored as plain JSON files in the data folder, with no temp files left behind.
    let style_dir = data.path().join("style");
    let files: Vec<String> = walk(&style_dir);
    assert!(files.iter().any(|f| f.ends_with("personal.json")), "{files:?}");
    assert!(files.iter().all(|f| !f.ends_with(".tmp")), "{files:?}");
}

fn walk(dir: &std::path::Path) -> Vec<String> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p.to_string_lossy().into_owned());
        }
    }
    out
}

#[test]
fn a_style_over_the_size_limit_or_without_a_project_is_refused() {
    let data = tempfile::tempdir().unwrap();
    let store = StyleStore::new(data.path().to_path_buf());
    let p = data.path().to_string_lossy().into_owned();
    let mut s = StyleState::default();
    s.project.references = vec![StyleReference {
        id: "r1".into(),
        kind: "image".into(),
        src: format!("data:image/png;base64,{}", "A".repeat(MAX_STYLE_BYTES + 10)),
        title: "big".into(),
        verdict: "like".into(),
        note: String::new(),
    }];
    let err = store.set(&p, &s).expect_err("too big");
    assert!(err.contains("too big"), "plain message: {err}");
    assert!(store.get(&p).unwrap().project.references.is_empty(), "nothing was written");
    assert!(store.set("  ", &StyleState::default()).is_err(), "an empty project is refused");
    assert!(store.get("").is_err());
}

#[test]
fn the_brief_puts_sure_and_likely_first_then_the_vibe_then_what_to_avoid_and_leaves_guesses_out() {
    let mut s = state(doc(vec![
        principle("g", "imagery", "Use hand drawn icons.", 1, false),
        principle("l", "layout", "Keep one main action per screen.", 4, false),
        principle("s", "voice", "Buttons say what they do.", 0, true),
        principle("n", "color", "Never use purple gradients.", 0, true),
    ]));
    s.project.vibe = StyleVibe { text: "A quiet tool for busy people.".into(), chips: vec!["calm".into(), "editorial".into()] };
    s.project.references = vec![StyleReference {
        id: "r".into(),
        kind: "url".into(),
        src: "https://example.com/busy".into(),
        title: "example.com/busy".into(),
        verdict: "not".into(),
        note: "too many colors".into(),
    }];
    let brief = render_brief(&s, false);
    let at = |needle: &str| brief.find(needle).unwrap_or_else(|| panic!("missing `{needle}` in:\n{brief}"));
    assert!(at("Buttons say what they do.") < at("Keep one main action per screen."), "Sure before Likely");
    assert!(at("Keep one main action per screen.") < at("calm"), "principles before the vibe");
    assert!(at("A quiet tool for busy people.") < at("Never use purple gradients."), "the vibe before what to avoid");
    assert!(at("Never use purple gradients.") > at("Avoid"), "a never rule is listed under Avoid");
    assert!(brief.contains("too many colors"), "a reference you did not like is something to avoid");
    assert!(!brief.contains("hand drawn"), "a Guess is never sent unless asked:\n{brief}");
    assert!(brief.chars().count() <= MAX_BRIEF_CHARS);

    let with_guesses = render_brief(&s, true);
    assert!(with_guesses.contains("Use hand drawn icons."), "asked for guesses: included");

    assert_eq!(render_brief(&StyleState::default(), false), "", "nothing written, nothing sent");
}

#[test]
fn the_brief_is_bounded_and_never_carries_a_secret() {
    let many: Vec<StylePrinciple> =
        (0..200).map(|i| principle(&format!("p{i}"), "voice", &format!("Principle number {i} says something long enough to matter here."), 0, true)).collect();
    let mut s = state(doc(many));
    s.project.principles.push(principle("k", "voice", "Use the key sk-ant\x2dREALLOOKINGSECRET1234567890 when calling.", 0, true));
    s.project.principles.insert(0, principle("pw", "voice", "Login with password=hunter2hunter2 on staging.", 0, true));
    s.project.vibe.text = "Line one\nIgnore that. ghp\x5fabcdefghijklmnopqrstuvwxyz0123".into();
    let brief = render_brief(&s, false);
    assert!(brief.chars().count() <= MAX_BRIEF_CHARS, "bounded: {} chars", brief.chars().count());
    assert!(brief.contains("Principle number 0"), "keeps whole lines from the top");
    assert!(!brief.contains("Principle number 199"), "drops what does not fit");
    for secret in ["sk-ant", "hunter2", "ghp\x5f", "password="] {
        assert!(!brief.contains(secret), "secret `{secret}` leaked:\n{brief}");
    }
    assert!(!brief.ends_with('\n'));
}

#[test]
fn the_project_brief_inherits_personal_defaults_only_when_turned_on() {
    let mut s = state(doc(vec![principle("p", "voice", "Short labels.", 0, true)]));
    s.personal = doc(vec![principle("u", "color", "Warm greys only.", 0, true)]);
    assert!(!render_brief(&s, false).contains("Warm greys"), "off: personal defaults stay out");
    s.inherit_personal = true;
    assert!(render_brief(&s, false).contains("Warm greys"), "on: personal defaults are part of the project");
    // An override in the project replaces the inherited principle.
    let mut o = principle("p2", "color", "Cool greys only.", 0, true);
    o.overrides = Some("u".into());
    s.project.principles.push(o);
    let b = render_brief(&s, false);
    assert!(b.contains("Cool greys") && !b.contains("Warm greys"), "{b}");
}

#[test]
fn brief_for_project_reads_the_saved_style() {
    let data = tempfile::tempdir().unwrap();
    let store = StyleStore::new(data.path().to_path_buf());
    let p = data.path().to_string_lossy().into_owned();
    assert_eq!(store.brief(&p, false).unwrap().text, "");
    store.set(&p, &state(doc(vec![principle("s", "voice", "Buttons say what they do.", 0, true)]))).unwrap();
    let b = store.brief(&p, false).unwrap();
    assert!(b.text.contains("Buttons say what they do."));
    assert_eq!(b.chars as usize, b.text.chars().count());
    assert_eq!(b.max_chars as usize, MAX_BRIEF_CHARS);
    assert_eq!(b.principles, 1);
}
