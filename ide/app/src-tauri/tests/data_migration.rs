//! Rename pass (the app was called Ratchet before it became Longhaul): the app data folder moves once from
//! `dev.ratchet.app` to `dev.longhaul.app`. Moved only when the new folder does not exist yet; nothing is
//! overwritten and nothing else is touched.

use longhaul_app_lib::system::paths::{LEGACY_APP_DIR, NEW_APP_DIR, adopt_legacy_app_dir};
use std::path::Path;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn the_folder_names_are_the_old_and_the_new_identifier() {
    assert_eq!(LEGACY_APP_DIR, "dev.ratchet.app");
    assert_eq!(NEW_APP_DIR, "dev.longhaul.app");
    let conf: serde_json::Value =
        serde_json::from_str(&read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json"))).unwrap();
    assert_eq!(conf["identifier"], NEW_APP_DIR, "the folder Tauri uses is the one the move targets");
}

#[test]
fn the_old_folder_moves_to_the_new_name_once() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join(LEGACY_APP_DIR);
    write(&old.join("settings.json"), "{\"theme\":\"dark\"}");
    write(&old.join("runs").join("r1").join("ratchet.db"), "ledger");

    let line = adopt_legacy_app_dir(root.path()).unwrap().expect("moved");
    let new = root.path().join(NEW_APP_DIR);
    assert!(!old.exists(), "the old folder is gone after the move");
    assert_eq!(read(&new.join("settings.json")), "{\"theme\":\"dark\"}");
    assert_eq!(read(&new.join("runs").join("r1").join("ratchet.db")), "ledger", "contents move as they are");
    assert!(line.contains(LEGACY_APP_DIR) && line.contains(NEW_APP_DIR), "{line}");
    assert!(!line.contains('\n'), "one plain line: {line}");

    // A second start finds the new folder and does nothing.
    assert_eq!(adopt_legacy_app_dir(root.path()).unwrap(), None);
    assert_eq!(read(&new.join("settings.json")), "{\"theme\":\"dark\"}");
}

#[test]
fn an_existing_new_folder_is_never_overwritten() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join(LEGACY_APP_DIR);
    let new = root.path().join(NEW_APP_DIR);
    write(&old.join("settings.json"), "old");
    write(&new.join("settings.json"), "new");

    assert_eq!(adopt_legacy_app_dir(root.path()).unwrap(), None);
    assert_eq!(read(&old.join("settings.json")), "old", "the old folder is left alone");
    assert_eq!(read(&new.join("settings.json")), "new", "the new folder is not touched");
}

#[test]
fn nothing_happens_without_an_old_folder() {
    let root = tempfile::tempdir().unwrap();
    write(&root.path().join("someone-else").join("x.txt"), "x");

    assert_eq!(adopt_legacy_app_dir(root.path()).unwrap(), None);
    assert!(!root.path().join(NEW_APP_DIR).exists(), "no new folder is created");
    assert_eq!(read(&root.path().join("someone-else").join("x.txt")), "x");
}

#[test]
fn an_old_file_with_the_folder_name_is_not_moved() {
    let root = tempfile::tempdir().unwrap();
    write(&root.path().join(LEGACY_APP_DIR), "a file, not a data folder");

    assert_eq!(adopt_legacy_app_dir(root.path()).unwrap(), None);
    assert!(root.path().join(LEGACY_APP_DIR).is_file());
    assert!(!root.path().join(NEW_APP_DIR).exists());
}
