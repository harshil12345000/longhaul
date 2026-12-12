//! P7.7: the pure rules of the browser pane. The child webview itself needs a real window and is only
//! compile checked here (the `generate_handler!` test at the end); the end to end check is P13.2.

use longhaul_app_lib::browser::guard::{ensure_trusted_label, is_browser_label};
use longhaul_app_lib::browser::logic::{
    action_script, check_label, check_script, is_allowed_navigation, normalize, search_url, to_physical, valid_search_template,
    BrowserError, NavUpdate, PaneState, PhysicalRect, MAX_EVAL_LEN,
};
use longhaul_app_lib::browser::BrowserState;
use longhaul_app_lib::dto::{Bounds, BrowserAction};

const DDG: &str = "https://duckduckgo.com/?q={query}";

fn url(input: &str) -> String {
    normalize(input, DDG).unwrap_or_else(|e| panic!("{input:?} should open: {e}")).url
}

fn search(input: &str) -> String {
    let nav = normalize(input, DDG).unwrap_or_else(|e| panic!("{input:?} should search: {e}"));
    assert!(nav.is_search, "{input:?} should be a search, got {nav:?}");
    nav.url
}

fn blocked(input: &str) -> BrowserError {
    normalize(input, DDG).expect_err(&format!("{input:?} must be refused"))
}

// ------------------------------------------------------------------------------------------------
// Addresses
// ------------------------------------------------------------------------------------------------

#[test]
fn a_full_web_address_is_used_as_it_is() {
    assert_eq!(url("https://example.com/a?b=c#d"), "https://example.com/a?b=c#d");
    assert_eq!(url("http://example.com/path"), "http://example.com/path");
    assert_eq!(url("HTTPS://Example.COM"), "https://example.com/");
    assert_eq!(url("  https://example.com  "), "https://example.com/");
    assert!(!normalize("https://example.com", DDG).unwrap().is_search);
}

#[test]
fn text_with_a_dot_and_no_spaces_gets_https() {
    assert_eq!(url("example.com"), "https://example.com/");
    assert_eq!(url("www.rust-lang.org/learn"), "https://www.rust-lang.org/learn");
    assert_eq!(url("example.com:8443/path"), "https://example.com:8443/path");
    assert_eq!(url("example.com?q=1"), "https://example.com/?q=1");
    assert_eq!(url("sub.domain.example.co.uk/a/b.html"), "https://sub.domain.example.co.uk/a/b.html");
    assert!(url("日本語.jp").starts_with("https://xn--"), "international names become punycode");
}

#[test]
fn local_hosts_get_http() {
    assert_eq!(url("localhost"), "http://localhost/");
    assert_eq!(url("localhost:3000"), "http://localhost:3000/");
    assert_eq!(url("localhost:3000/app?x=1"), "http://localhost:3000/app?x=1");
    assert_eq!(url("LOCALHOST:5173"), "http://localhost:5173/");
    assert_eq!(url("127.0.0.1"), "http://127.0.0.1/");
    assert_eq!(url("127.0.0.1:8080/x"), "http://127.0.0.1:8080/x");
    assert_eq!(url("192.168.1.10:5173"), "http://192.168.1.10:5173/");
    assert_eq!(url("[::1]:3000"), "http://[::1]:3000/");
    assert_eq!(url("app.localhost:3000"), "http://app.localhost:3000/");
    // An explicit scheme always wins.
    assert_eq!(url("https://localhost:8443"), "https://localhost:8443/");
}

#[test]
fn text_with_a_space_or_without_a_dot_is_a_search() {
    assert_eq!(search("rust"), "https://duckduckgo.com/?q=rust");
    assert_eq!(search("rust lifetimes"), "https://duckduckgo.com/?q=rust%20lifetimes");
    assert_eq!(search("what is a.b"), "https://duckduckgo.com/?q=what%20is%20a.b");
    assert_eq!(search("localhost help"), "https://duckduckgo.com/?q=localhost%20help");
    assert_eq!(search("c++ & rust?"), "https://duckduckgo.com/?q=c%2B%2B%20%26%20rust%3F");
    assert_eq!(search("日本"), "https://duckduckgo.com/?q=%E6%97%A5%E6%9C%AC");
    // Looks like it has a scheme, but a space makes it a sentence, and it is not a scheme we know.
    assert_eq!(search("rust: the book"), "https://duckduckgo.com/?q=rust%3A%20the%20book");
    // The search text can never break out of the query.
    assert_eq!(search("a&b=c#d"), "https://duckduckgo.com/?q=a%26b%3Dc%23d");
}

#[test]
fn the_search_address_comes_from_the_settings_in_either_placeholder_style() {
    assert_eq!(search_url("https://www.bing.com/search?q=%s", "two words").unwrap(), "https://www.bing.com/search?q=two%20words");
    assert_eq!(search_url("https://example.org/find/{query}/now", "x y").unwrap(), "https://example.org/find/x%20y/now");
    let nav = normalize("rust", "https://www.bing.com/search?q=%s").unwrap();
    assert_eq!(nav.url, "https://www.bing.com/search?q=rust");
    for bad in ["https://example.com/search", "ftp://example.com/?q={query}", "file:///x?{query}", "javascript:{query}", "", "{query}"] {
        assert!(!valid_search_template(bad), "{bad:?}");
        assert_eq!(search_url(bad, "x"), Err(BrowserError::BadSearchTemplate), "{bad:?}");
    }
    // A broken template only matters when a search is needed.
    assert_eq!(normalize("example.com", "nonsense").unwrap().url, "https://example.com/");
    assert_eq!(normalize("two words", "nonsense"), Err(BrowserError::BadSearchTemplate));
}

// The user could not open a local file at all, and the pane itself never started, because the UI
// opens it on `about:blank` and that was refused. Local files the person types (a drive path or a `file:///`
// address) now open; files on another computer (`file://server/...`, `\\server\...`) still never load.
#[test]
fn the_blank_page_opens_the_pane() {
    let nav = normalize("about:blank", DDG).expect("about:blank must open: the pane starts on it");
    assert_eq!((nav.url.as_str(), nav.is_search), ("about:blank", false));
    assert_eq!(url("  ABOUT:BLANK "), "about:blank");
    for other in ["about:srcdoc", "about:config", "about:blank#x", "about:blankx"] {
        assert!(matches!(blocked(other), BrowserError::Blocked(_)), "{other:?}");
    }
}

#[test]
fn a_local_file_path_or_file_address_opens_as_a_file_address() {
    assert_eq!(url("C:\\Users\\me\\site\\index.html"), "file:///C:/Users/me/site/index.html");
    assert_eq!(url("C:/Users/me/site/index.html"), "file:///C:/Users/me/site/index.html");
    assert_eq!(url("\"C:\\Users\\me\\my site\\index.html\""), "file:///C:/Users/me/my%20site/index.html", "quotes from Copy as path are dropped");
    assert_eq!(url("file:///C:/Users/me/site/index.html"), "file:///C:/Users/me/site/index.html");
    assert_eq!(url("FILE:///C:/Users/me/a%20b.html"), "file:///C:/Users/me/a%20b.html");
    assert_eq!(url("file://localhost/C:/x/y.html"), "file:///C:/x/y.html");
    let nav = normalize("C:\\x\\y.html", DDG).unwrap();
    assert!(!nav.is_search);
    // Another computer's files: never (it would send the Windows login to that computer).
    for remote in ["file://server/share/x.html", "\\\\server\\share\\x.html", "//server/share/x.html", "file:////server/share/x.html"] {
        assert!(matches!(blocked(remote), BrowserError::Blocked(_)), "{remote:?}");
    }
    // A relative path is not a file address.
    assert!(!normalize("site\\index.html", DDG).map(|n| n.url.starts_with("file:")).unwrap_or(false), "a relative path is never opened as a file");
}

#[test]
fn a_file_address_must_name_an_existing_file() {
    use longhaul_app_lib::browser::logic::check_local_file;
    let dir = tempfile::tempdir().unwrap();
    let page = dir.path().join("my page.html");
    std::fs::write(&page, "<h1>hi</h1>").unwrap();
    let ok = tauri::Url::from_file_path(&page).unwrap();
    assert!(check_local_file(&ok).is_ok());
    let missing = tauri::Url::from_file_path(dir.path().join("nope.html")).unwrap();
    assert!(matches!(check_local_file(&missing), Err(BrowserError::NoFile(_))));
    // A folder is not a page.
    let folder = tauri::Url::from_file_path(dir.path()).unwrap();
    assert!(matches!(check_local_file(&folder), Err(BrowserError::NoFile(_))));
    // Web addresses are not files and pass untouched.
    assert!(check_local_file(&tauri::Url::parse("https://example.com/").unwrap()).is_ok());
    assert!(BrowserError::NoFile("x".into()).to_string().contains("x"));
}

#[test]
fn a_file_address_loads_only_when_asked_for_or_linked_from_a_local_file() {
    let u = |s: &str| tauri::Url::parse(s).unwrap();
    let mut pane = PaneState::default();
    // A web page can never send the pane to a local file.
    pane.apply("browser-main", NavUpdate::LoadFinished("https://evil.example/".into()));
    assert!(!pane.allows(&u("file:///C:/Users/me/secret.html")));
    // The person asked for this file: it loads.
    pane.request("file:///C:/Users/me/site/index.html");
    assert!(pane.allows(&u("file:///C:/Users/me/site/index.html")));
    assert!(pane.allows(&u("FILE:///c:/Users/me/site/index.html")), "drive letter and scheme case do not matter");
    assert!(!pane.allows(&u("file:///C:/Users/me/other.html")), "only the asked for file, while a web page shows");
    // Once a local page shows, its links to other local files work.
    pane.apply("browser-main", NavUpdate::LoadFinished("file:///C:/Users/me/site/index.html".into()));
    assert!(pane.allows(&u("file:///C:/Users/me/site/about.html")));
    // Files on another computer never load, whatever showed before.
    assert!(!pane.allows(&u("file://server/share/x.html")));
    // Web pages and the blank page still follow the old rule.
    assert!(pane.allows(&u("https://example.com/")) && pane.allows(&u("about:blank")));
    assert!(!pane.allows(&u("data:text/html,hi")) && !pane.allows(&u("javascript:alert(1)")));
    // Back on a web page, local files are closed again.
    pane.apply("browser-main", NavUpdate::LoadFinished("https://example.com/".into()));
    pane.request("https://example.com/");
    assert!(!pane.allows(&u("file:///C:/Users/me/site/about.html")));
}

#[test]
fn data_javascript_and_other_schemes_never_load() {
    for (input, scheme) in [
        ("file://server/share", "file"),
        ("data:text/html,<script>alert(1)</script>", "data"),
        ("DATA:text/html;base64,AAAA", "data"),
        ("javascript:alert(1)", "javascript"),
        ("JaVaScRiPt:alert(1)", "javascript"),
        ("  javascript:alert(1)", "javascript"),
        ("javascript: alert(1)", "javascript"),
        ("java\nscript:alert(1)", "javascript"),
        ("java\tscript:alert(1)", "javascript"),
        ("jav\r\nascript:alert(1)", "javascript"),
        ("vbscript:msgbox(1)", "vbscript"),
        ("blob:https://example.com/uuid", "blob"),
        ("about:srcdoc", "about"),
        ("view-source:https://example.com", "view-source"),
        ("chrome://settings", "chrome"),
        ("edge://settings", "edge"),
        ("ftp://example.com/file", "ftp"),
        ("ws://example.com", "ws"),
        ("mailto:someone@example.com", "mailto"),
        ("tel:+123456", "tel"),
        ("ms-msdt:/id", "ms-msdt"),
        ("something-else://x", "something-else"),
        ("unknownscheme:payload", "unknownscheme"),
    ] {
        match blocked(input) {
            BrowserError::Blocked(found) => assert_eq!(found, scheme, "{input:?}"),
            other => panic!("{input:?} gave {other:?}"),
        }
    }
    for input in ["\\\\server\\share\\x", "//example.com/x"] {
        assert!(matches!(blocked(input), BrowserError::Blocked(_)), "{input:?}");
    }
}

#[test]
fn bad_input_is_a_plain_error() {
    assert_eq!(blocked(""), BrowserError::Empty);
    assert_eq!(blocked("   \t\n "), BrowserError::Empty);
    assert!(matches!(blocked("http://"), BrowserError::Invalid(_)));
    assert!(matches!(blocked("https://:8080/"), BrowserError::Invalid(_)));
    assert!(matches!(blocked("a\u{0}b.com"), BrowserError::Invalid(_)));
    assert!(matches!(blocked("a\u{7}b.com"), BrowserError::Invalid(_)));
    let long = format!("https://example.com/{}", "a".repeat(3000));
    assert!(matches!(blocked(&long), BrowserError::Invalid(_)));
    assert!(BrowserError::Empty.to_string().contains("web address"));
    assert!(BrowserError::Blocked("file".into()).to_string().contains("http or https"));
}

#[test]
fn only_web_pages_and_the_blank_page_may_be_navigated_to() {
    let allowed = |u: &str| is_allowed_navigation(&tauri::Url::parse(u).unwrap());
    assert!(allowed("https://example.com/a"));
    assert!(allowed("http://localhost:3000/"));
    assert!(allowed("about:blank"));
    // A file address needs the pane's own consent (see `PaneState::allows`): never on this rule alone.
    for no in ["file:///C:/x", "data:text/html,hi", "javascript:alert(1)", "blob:https://example.com/x", "about:srcdoc", "ftp://example.com/", "chrome://settings", "ms-msdt:/id"] {
        assert!(!allowed(no), "{no}");
    }
}

// ------------------------------------------------------------------------------------------------
// Labels and callers
// ------------------------------------------------------------------------------------------------

#[test]
fn only_browser_dash_labels_name_a_pane() {
    for ok in ["browser-main", "browser-1", "browser-a_b-c", "BROWSER-x", &format!("browser-{}", "a".repeat(40))] {
        assert!(check_label(ok).is_ok(), "{ok}");
    }
    for bad in ["", "main", "browser", "browser-", "Browser", "my-browser-1", "browser-a b", "browser-a/b", "browser-é", "browser-..", "browser-a\0", &format!("browser-{}", "a".repeat(41)), "settings", "browser:main"] {
        assert_eq!(check_label(bad), Err(BrowserError::BadLabel), "{bad:?}");
    }
}

#[test]
fn a_browser_pane_is_never_a_trusted_caller() {
    assert!(is_browser_label("browser-main") && is_browser_label("Browser-Anything"));
    assert!(!is_browser_label("main") && !is_browser_label("browse") && !is_browser_label("x-browser-1"));
    assert!(ensure_trusted_label("main").is_ok());
    assert!(ensure_trusted_label("browser-main").unwrap_err().contains("cannot use app commands"));
}

// ------------------------------------------------------------------------------------------------
// Pixels
// ------------------------------------------------------------------------------------------------

fn bounds(x: f64, y: f64, width: f64, height: f64) -> Bounds {
    Bounds { x, y, width, height }
}

#[test]
fn bounds_become_physical_pixels_with_the_scale_factor() {
    assert_eq!(to_physical(&bounds(10.0, 20.0, 300.0, 200.0), 1.0).unwrap(), PhysicalRect { x: 10, y: 20, width: 300, height: 200 });
    assert_eq!(to_physical(&bounds(10.0, 20.0, 300.0, 200.0), 1.5).unwrap(), PhysicalRect { x: 15, y: 30, width: 450, height: 300 });
    assert_eq!(to_physical(&bounds(10.0, 20.0, 300.0, 200.0), 2.0).unwrap(), PhysicalRect { x: 20, y: 40, width: 600, height: 400 });
    // Fractions round to the nearest pixel (125% scaling gives .5 and .25 fractions).
    assert_eq!(to_physical(&bounds(10.5, 0.3, 100.2, 99.9), 1.25).unwrap(), PhysicalRect { x: 13, y: 0, width: 125, height: 125 });
    assert_eq!(to_physical(&bounds(0.4, 0.6, 10.0, 10.0), 1.0).unwrap(), PhysicalRect { x: 0, y: 1, width: 10, height: 10 });
    // A pane scrolled partly out of view has a negative position.
    assert_eq!(to_physical(&bounds(-40.0, -10.0, 100.0, 100.0), 1.0).unwrap().x, -40);
}

#[test]
fn collapsed_or_huge_bounds_stay_in_a_sane_range() {
    let zero = to_physical(&bounds(0.0, 0.0, 0.0, -5.0), 1.0).unwrap();
    assert_eq!((zero.width, zero.height), (1, 1), "a collapsed placeholder never asks for a zero size");
    let huge = to_physical(&bounds(1e12, -1e12, 1e12, 1e12), 2.0).unwrap();
    assert_eq!((huge.x, huge.y, huge.width, huge.height), (100_000, -100_000, 32_768, 32_768));
}

#[test]
fn bounds_that_are_not_numbers_are_refused() {
    for b in [bounds(f64::NAN, 0.0, 1.0, 1.0), bounds(0.0, f64::INFINITY, 1.0, 1.0), bounds(0.0, 0.0, f64::NEG_INFINITY, 1.0), bounds(0.0, 0.0, 1.0, f64::NAN)] {
        assert_eq!(to_physical(&b, 1.0), Err(BrowserError::BadBounds));
    }
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY, 17.0] {
        assert_eq!(to_physical(&bounds(0.0, 0.0, 1.0, 1.0), scale), Err(BrowserError::BadBounds), "scale {scale}");
    }
}

// ------------------------------------------------------------------------------------------------
// Toolbar actions and scripts
// ------------------------------------------------------------------------------------------------

#[test]
fn toolbar_actions_map_to_page_scripts() {
    assert_eq!(action_script(BrowserAction::Back), "history.back()");
    assert_eq!(action_script(BrowserAction::Forward), "history.forward()");
    assert_eq!(action_script(BrowserAction::Reload), "location.reload()");
    assert_eq!(action_script(BrowserAction::Stop), "window.stop()");
}

#[test]
fn scripts_must_be_non_empty_and_below_256kb() {
    assert!(check_script("document.title").is_ok());
    assert!(check_script("x".repeat(MAX_EVAL_LEN).as_str()).is_ok());
    assert_eq!(check_script(""), Err(BrowserError::BadScript));
    assert_eq!(check_script("  \n "), Err(BrowserError::BadScript));
    assert_eq!(check_script(&"x".repeat(MAX_EVAL_LEN + 1)), Err(BrowserError::BadScript));
}

// ------------------------------------------------------------------------------------------------
// Navigation state
// ------------------------------------------------------------------------------------------------

#[test]
fn navigation_updates_add_up_to_complete_events() {
    let mut pane = PaneState::default();
    let a = pane.apply("browser-main", NavUpdate::Navigating("https://a.example/".into()));
    assert_eq!((a.label.as_str(), a.url.as_str(), a.title.as_deref(), a.loading), ("browser-main", "https://a.example/", None, true));
    let a = pane.apply("browser-main", NavUpdate::LoadStarted("https://a.example/".into()));
    assert!(a.loading && a.title.is_none());
    let a = pane.apply("browser-main", NavUpdate::Title("Page A".into()));
    assert_eq!((a.url.as_str(), a.title.as_deref(), a.loading), ("https://a.example/", Some("Page A"), true), "a title keeps url and loading");
    let a = pane.apply("browser-main", NavUpdate::LoadFinished("https://a.example/".into()));
    assert_eq!((a.title.as_deref(), a.loading), (Some("Page A"), false));
    // A new page forgets the old title, and the title of the new page arrives later.
    let b = pane.apply("browser-main", NavUpdate::Navigating("https://b.example/".into()));
    assert_eq!((b.url.as_str(), b.title.as_deref(), b.loading), ("https://b.example/", None, true));
    // A reload of the same page keeps its title.
    pane.apply("browser-main", NavUpdate::Title("Page B".into()));
    let r = pane.apply("browser-main", NavUpdate::LoadStarted("https://b.example/".into()));
    assert_eq!(r.title.as_deref(), Some("Page B"));
    // An empty title is no title.
    let t = pane.apply("browser-main", NavUpdate::Title("   ".into()));
    assert_eq!(t.title, None);
}

#[test]
fn panes_keep_separate_state_and_can_be_counted() {
    let state = BrowserState::default();
    state.update("browser-one", NavUpdate::Navigating("https://one.example/".into()));
    state.update("browser-two", NavUpdate::Navigating("https://two.example/".into()));
    let one = state.update("browser-one", NavUpdate::Title("One".into()));
    let two = state.update("browser-two", NavUpdate::LoadFinished("https://two.example/".into()));
    assert_eq!((one.url.as_str(), one.title.as_deref(), one.loading), ("https://one.example/", Some("One"), true));
    assert_eq!((two.url.as_str(), two.title.as_deref(), two.loading), ("https://two.example/", None, false));
    assert_eq!(state.count(), 2);
}

// ------------------------------------------------------------------------------------------------
// Compile check: the commands fit the Tauri handler
// ------------------------------------------------------------------------------------------------

#[test]
fn the_commands_fit_the_tauri_handler() {
    fn accepts_handler(_: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static) {}
    accepts_handler(tauri::generate_handler![
        longhaul_app_lib::browser::browser_open,
        longhaul_app_lib::browser::browser_set_bounds,
        longhaul_app_lib::browser::browser_navigate,
        longhaul_app_lib::browser::browser_action,
        longhaul_app_lib::browser::browser_show,
        longhaul_app_lib::browser::browser_eval,
        longhaul_app_lib::browser::browser_close,
    ]);
}
