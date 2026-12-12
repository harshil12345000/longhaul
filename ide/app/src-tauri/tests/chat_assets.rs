//! Images in the chat: `chat_image` reads one image of the project as a data URL, and refuses
//! anything outside the project folder, inside .git, not an image, missing or too large.

use longhaul_app_lib::chat::assets::{MAX_IMAGE_BYTES, read_image};
use std::fs;

const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];

fn project() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("shots")).unwrap();
    fs::write(dir.path().join("shots/home.png"), PNG).unwrap();
    fs::write(dir.path().join("logo.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
    fs::write(dir.path().join("notes.txt"), "not an image").unwrap();
    let root = dir.path().to_string_lossy().to_string();
    (dir, root)
}

#[test]
fn reads_a_relative_image_as_a_data_url() {
    let (_d, root) = project();
    let img = read_image(&root, "shots/home.png", MAX_IMAGE_BYTES).unwrap();
    assert_eq!(img.media_type, "image/png");
    assert_eq!(img.bytes, PNG.len() as u64);
    assert!(img.data_url.starts_with("data:image/png;base64,"));
    assert!(img.path.ends_with("shots/home.png"));
}

#[test]
fn reads_an_absolute_path_and_backslashes_inside_the_project() {
    let (_d, root) = project();
    let abs = format!("{root}{}shots{}home.png", std::path::MAIN_SEPARATOR, std::path::MAIN_SEPARATOR);
    assert!(read_image(&root, &abs, MAX_IMAGE_BYTES).is_ok());
    let svg = read_image(&root, "./logo.svg", MAX_IMAGE_BYTES).unwrap();
    assert_eq!(svg.media_type, "image/svg+xml");
}

#[test]
fn refuses_a_path_that_climbs_out_of_the_project() {
    let (d, root) = project();
    let outside = d.path().parent().unwrap().join(format!("{}-outside.png", d.path().file_name().unwrap().to_string_lossy()));
    fs::write(&outside, PNG).unwrap();
    let rel = format!("../{}", outside.file_name().unwrap().to_string_lossy());
    let err = read_image(&root, &rel, MAX_IMAGE_BYTES).unwrap_err();
    assert!(err.contains("outside the project"), "{err}");
    let err = read_image(&root, &outside.to_string_lossy(), MAX_IMAGE_BYTES).unwrap_err();
    assert!(err.contains("outside the project"), "{err}");
    fs::remove_file(outside).ok();
}

#[test]
fn refuses_non_images_git_missing_and_large_files() {
    let (d, root) = project();
    assert!(read_image(&root, "notes.txt", MAX_IMAGE_BYTES).unwrap_err().contains("Only png"));
    assert!(read_image(&root, "shots/missing.png", MAX_IMAGE_BYTES).unwrap_err().contains("does not exist"));
    fs::create_dir_all(d.path().join(".git")).unwrap();
    fs::write(d.path().join(".git/x.png"), PNG).unwrap();
    assert!(read_image(&root, ".git/x.png", MAX_IMAGE_BYTES).unwrap_err().contains(".git"));
    assert!(read_image(&root, "shots/home.png", 4).unwrap_err().contains("larger than"));
    assert!(read_image("relative/root", "a.png", MAX_IMAGE_BYTES).unwrap_err().contains("absolute"));
    assert!(read_image(&root, "", MAX_IMAGE_BYTES).is_err());
}
