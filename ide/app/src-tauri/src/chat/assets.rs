//! Images named in a chat: a tool result or a reply mentions `shots/home.png`, and the chat shows the
//! picture instead of the bare path.
//!
//! `chat_image(root, path) -> ChatImage` reads one image file of the project and hands it back as a `data:` URL
//! (the CSP already allows `data:` images, so no asset protocol scope is opened for whole project folders).
//! Guards: the root must be an absolute folder; the path (relative to the root, or absolute) must resolve, after
//! following links, to a file INSIDE the root, outside any `.git` folder, with an image extension
//! (png, jpg, jpeg, gif, webp, svg, avif), and at most [`MAX_IMAGE_BYTES`] long. Anything else is refused with a
//! plain reason. Read only: nothing is ever written.

use base64::Engine;
use serde::Serialize;
use std::path::{Component, Path, PathBuf};

/// Largest image the chat shows inline (8 MB).
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ChatImage {
    /// The canonical path that was read, with forward slashes.
    pub path: String,
    pub media_type: String,
    pub bytes: u64,
    /// `data:<media_type>;base64,...`
    pub data_url: String,
}

/// The media type for an image file name, or None when it is not one the chat shows.
pub fn image_media_type(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        _ => return None,
    })
}

fn display(p: &Path) -> String {
    let t = p.to_string_lossy();
    t.strip_prefix(r"\\?\").unwrap_or(&t).replace('\\', "/")
}

/// Reads one image of the project folder `root`. `path` is relative to `root` or absolute.
pub fn read_image(root: &str, path: &str, max_bytes: u64) -> Result<ChatImage, String> {
    if root.trim().is_empty() || path.trim().is_empty() {
        return Err("No project folder or image path was given.".into());
    }
    if root.contains('\0') || path.contains('\0') {
        return Err("The path has a NUL character.".into());
    }
    let root_p = Path::new(root);
    if !root_p.is_absolute() {
        return Err("The project folder must be an absolute path.".into());
    }
    let raw = Path::new(path.trim());
    let joined: PathBuf = if raw.is_absolute() { raw.to_path_buf() } else { root_p.join(raw) };
    for c in joined.components() {
        if let Component::Normal(n) = c
            && n.to_string_lossy().eq_ignore_ascii_case(".git")
        {
            return Err("Files inside .git are not shown.".into());
        }
    }
    let media = image_media_type(&joined).ok_or_else(|| "Only png, jpg, gif, webp, svg and avif images are shown.".to_string())?;
    let root_c = std::fs::canonicalize(root_p).map_err(|_| "The project folder does not exist.".to_string())?;
    let file_c = std::fs::canonicalize(&joined).map_err(|_| "That image does not exist.".to_string())?;
    if !file_c.starts_with(&root_c) {
        return Err("That image is outside the project folder, so it is not shown.".into());
    }
    let meta = std::fs::metadata(&file_c).map_err(|_| "That image could not be read.".to_string())?;
    if !meta.is_file() {
        return Err("That path is not a file.".into());
    }
    if meta.len() > max_bytes {
        return Err(format!("That image is larger than {} MB, so it is not shown inline.", max_bytes / (1024 * 1024)));
    }
    let data = std::fs::read(&file_c).map_err(|_| "That image could not be read.".to_string())?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&data);
    Ok(ChatImage { path: display(&file_c), media_type: media.to_string(), bytes: data.len() as u64, data_url: format!("data:{media};base64,{b64}") })
}

/// Tauri command: one image of the project for the chat. See the module docs for the guards.
#[tauri::command]
pub async fn chat_image(root: String, path: String) -> Result<ChatImage, String> {
    tokio::task::spawn_blocking(move || read_image(&root, &path, MAX_IMAGE_BYTES))
        .await
        .map_err(|_| "Reading the image stopped unexpectedly.".to_string())?
}
