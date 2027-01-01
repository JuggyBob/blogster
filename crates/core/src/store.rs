//! Local store: settings (`settings/config.json`) and the offline
//! post archive (`data/<slug>.json` + `data/<slug>.md`).
//! Everything is plain files beside the executable.

use crate::validate::slugify;
use crate::PortablePaths;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// "dark" | "light" | "system"
    pub theme: String,
    /// Hex accent color, e.g. "#2d81ff".
    pub accent: String,
    /// CSS font-family stack name chosen in the UI.
    pub font: String,
    /// Recently used tags (most recent first), for editor chips.
    pub recent_tags: Vec<String>,
    /// Path to the local clone of the website repo. Empty = default
    /// `<exe_dir>/site-repo`.
    pub site_repo_dir: String,
    /// TTS provider preference: "auto" | "piper" | "edge".
    pub tts_provider: String,
    /// Piper voice model path (relative to root or absolute). Empty = autodetect.
    pub tts_voice: String,
    /// Piper binary path override. Empty = `bin/piper/piper[.exe]`.
    pub piper_path: String,
    /// Python executable for the edge-tts fallback. Default "python".
    pub python_path: String,
    /// Edge TTS voice name.
    pub edge_voice: String,
    /// Master toggle for the Shorts mascot overlay.
    pub mascot_enabled: bool,
    /// Public base URL of the journal site (no trailing slash).
    #[serde(default = "default_site_url")]
    pub site_url: String,
    /// Google Cloud OAuth Desktop client (for YouTube upload).
    #[serde(default)]
    pub youtube_client_id: String,
    #[serde(default)]
    pub youtube_client_secret: String,
    /// OAuth refresh token obtained from the one-time browser consent.
    /// Stored in this portable config file — treat the Blogster folder
    /// as secret material.
    #[serde(default)]
    pub youtube_refresh_token: String,
    /// Offer the portable-folder data-transfer wizard on first run.
    #[serde(default = "default_true")]
    pub transfer_prompt: bool,
}

fn default_site_url() -> String {
    "https://juggybob.github.io".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "dark".into(),
            accent: "#2d81ff".into(),
            font: "Poppins".into(),
            recent_tags: Vec::new(),
            site_repo_dir: String::new(),
            tts_provider: "auto".into(),
            tts_voice: String::new(),
            piper_path: String::new(),
            python_path: String::new(), // empty = auto (bundled python if present, else PATH)
            edge_voice: "en-US-ChristopherNeural".into(),
            mascot_enabled: true,
            site_url: default_site_url(),
            youtube_client_id: String::new(),
            youtube_client_secret: String::new(),
            youtube_refresh_token: String::new(),
            transfer_prompt: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostMeta {
    pub slug: String,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub link: String,
    pub pub_date: String, // YYYY-MM-DD
    pub updated_date: Option<String>,
    /// Site-relative WebP paths (hero first), e.g. /img/announcements/<slug>/hero-1.webp
    pub hero_image: Option<String>,
    #[serde(default)]
    pub hero_alt: Option<String>,
    pub gallery: Vec<GalleryImage>,
    /// The exact X post text that was prepared at publish time.
    pub x_text: String,
    /// Shorts pipeline state: "none" | "pending" | "done" | "failed" | "skipped"
    pub video_status: String,
    pub video_path: Option<String>,
    pub video_error: Option<String>,
    #[serde(default)]
    pub video_description: Option<String>,
    /// Upload progress 0..=100 while `video_status == "uploading"`.
    #[serde(default)]
    pub video_progress: Option<u32>,
    #[serde(default)]
    pub youtube_video_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GalleryImage {
    /// Local WebP path for image entries; empty for video entries.
    #[serde(default)]
    pub src: String,
    /// YouTube video ID for video entries (None for images).
    #[serde(default)]
    pub youtube_id: Option<String>,
    /// Display title for video entries.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub alt: String,
    #[serde(default)]
    pub caption: Option<String>,
}

/// Folder name for a new draft: `<slugified-title>-draft`, or
/// `untitled-draft`, `untitled1-draft`, … when there's no title yet.
/// Collisions with `existing` folder names get numeric suffixes.
pub fn draft_folder_name(title: &str, existing: &[String]) -> String {
    let base = slugify(title);
    let untitled = title.trim().is_empty() || base == "post";
    let candidate = |n: usize| -> String {
        if untitled {
            if n == 0 {
                "untitled-draft".to_string()
            } else {
                format!("untitled{n}-draft")
            }
        } else if n == 0 {
            format!("{base}-draft")
        } else {
            format!("{base}-{}-draft", n + 1)
        }
    };
    let mut n = 0usize;
    loop {
        let name = candidate(n);
        if !existing.iter().any(|e| e == &name) {
            return name;
        }
        n += 1;
    }
}

pub fn load_settings(paths: &PortablePaths) -> Settings {
    let path = paths.config_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Settings::default(),
    }
}

pub fn save_settings(paths: &PortablePaths, settings: &Settings) -> std::io::Result<PathBuf> {
    paths.ensure_dirs()?;
    let path = paths.config_path();
    let text = serde_json::to_string_pretty(settings).expect("settings serialize");
    std::fs::write(&path, text)?;
    Ok(path)
}

/// Remember tags most-recent-first (deduped, capped).
pub fn remember_tags(settings: &mut Settings, tags: &[String]) {
    let mut recent: Vec<String> = Vec::new();
    for t in tags.iter().chain(settings.recent_tags.iter()) {
        if !recent.iter().any(|e| e.eq_ignore_ascii_case(t)) {
            recent.push(t.clone());
        }
    }
    recent.truncate(24);
    settings.recent_tags = recent;
}

fn meta_path(paths: &PortablePaths, slug: &str) -> PathBuf {
    paths.data_dir.join(format!("{slug}.json"))
}

fn body_path(paths: &PortablePaths, slug: &str) -> PathBuf {
    paths.data_dir.join(format!("{slug}.md"))
}

pub fn save_post_local(
    paths: &PortablePaths,
    meta: &PostMeta,
    body_markdown: &str,
) -> std::io::Result<()> {
    paths.ensure_dirs()?;
    std::fs::write(
        meta_path(paths, &meta.slug),
        serde_json::to_string_pretty(meta).expect("meta serialize"),
    )?;
    std::fs::write(body_path(paths, &meta.slug), body_markdown)?;
    Ok(())
}

pub fn load_post_meta(paths: &PortablePaths, slug: &str) -> Option<PostMeta> {
    let text = std::fs::read_to_string(meta_path(paths, slug)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn load_post_body(paths: &PortablePaths, slug: &str) -> Option<String> {
    std::fs::read_to_string(body_path(paths, slug)).ok()
}

/// List all locally stored posts, newest first (by pub_date, then slug).
pub fn list_posts(paths: &PortablePaths) -> Vec<PostMeta> {
    let mut posts = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&paths.data_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().map(|e| e == "json").unwrap_or(false) && p.is_file() {
                if let Ok(text) = std::fs::read_to_string(&p) {
                    if let Ok(meta) = serde_json::from_str::<PostMeta>(&text) {
                        posts.push(meta);
                    }
                }
            }
        }
    }
    posts.sort_by(|a, b| b.pub_date.cmp(&a.pub_date).then(a.slug.cmp(&b.slug)));
    posts
}

/// Delete the local copy (meta + body). Returns true if anything existed.
pub fn delete_post_local(paths: &PortablePaths, slug: &str) -> bool {
    let mut any = false;
    if meta_path(paths, slug).exists() {
        let _ = std::fs::remove_file(meta_path(paths, slug));
        any = true;
    }
    if body_path(paths, slug).exists() {
        let _ = std::fs::remove_file(body_path(paths, slug));
        any = true;
    }
    any
}

/// All distinct tags across stored posts, sorted.
pub fn all_tags(posts: &[PostMeta]) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for p in posts {
        for t in &p.tags {
            if !tags.iter().any(|e| e.eq_ignore_ascii_case(t)) {
                tags.push(t.clone());
            }
        }
    }
    tags.sort_by_key(|t| t.to_lowercase());
    tags
}

/// Make slug unique inside data/ (append -2, -3, ... if taken and it
/// belongs to a different title).
pub fn unique_slug(paths: &PortablePaths, title: &str, current_slug: Option<&str>) -> String {
    let base = slugify(title);
    if Some(base.as_str()) == current_slug {
        return base;
    }
    let mut candidate = base.clone();
    let mut n = 2;
    while meta_path(paths, &candidate).exists() {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::normalize_tags;

    fn test_paths() -> (PortablePaths, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("blogster-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = PortablePaths::from_root(dir.clone());
        (p, dir)
    }

    fn sample_meta(slug: &str, date: &str) -> PostMeta {
        PostMeta {
            slug: slug.into(),
            title: format!("Title {slug}"),
            description: "desc".into(),
            tags: vec!["rust".into()],
            link: String::new(),
            pub_date: date.into(),
            updated_date: None,
            hero_image: None,
            hero_alt: None,
            gallery: Vec::new(),
            x_text: "desc".into(),
            video_status: "none".into(),
            video_path: None,
            video_error: None,
            video_description: None,
            video_progress: None,
            youtube_video_id: None,
        }
    }

    #[test]
    fn draft_folder_naming() {
        let none: Vec<String> = Vec::new();
        assert_eq!(draft_folder_name("My Cool Post!", &none), "my-cool-post-draft");
        assert_eq!(draft_folder_name("", &none), "untitled-draft");
        assert_eq!(draft_folder_name("   ", &none), "untitled-draft");
        let some = vec!["untitled-draft".to_string()];
        assert_eq!(draft_folder_name("", &some), "untitled1-draft");
        let some2 = vec!["untitled-draft".to_string(), "untitled1-draft".to_string()];
        assert_eq!(draft_folder_name("", &some2), "untitled2-draft");
        let titled = vec!["my-post-draft".to_string()];
        assert_eq!(draft_folder_name("My Post", &titled), "my-post-2-draft");
    }

    #[test]
    fn settings_roundtrip_and_defaults() {
        let (paths, dir) = test_paths();
        let s = load_settings(&paths);
        assert_eq!(s.theme, "dark");
        assert_eq!(s.accent, "#2d81ff");
        let mut s2 = Settings::default();
        s2.accent = "#f59e0b".into();
        save_settings(&paths, &s2).unwrap();
        assert_eq!(load_settings(&paths).accent, "#f59e0b");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remember_tags_most_recent_first() {
        let mut s = Settings {
            recent_tags: vec!["old".into(), "older".into()],
            ..Default::default()
        };
        remember_tags(&mut s, &normalize_tags(&["#New".into(), "old".into()]));
        assert_eq!(
            s.recent_tags,
            vec!["New".to_string(), "old".to_string(), "older".to_string()]
        );
    }

    #[test]
    fn post_store_crud_and_sorting() {
        let (paths, dir) = test_paths();
        save_post_local(&paths, &sample_meta("b-post", "2026-12-01"), "# B").unwrap();
        save_post_local(&paths, &sample_meta("a-post", "2026-12-20"), "# A").unwrap();
        let posts = list_posts(&paths);
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].slug, "a-post"); // newest first
        assert_eq!(load_post_body(&paths, "b-post").unwrap(), "# B");
        assert_eq!(all_tags(&posts), vec!["rust".to_string()]);
        assert!(delete_post_local(&paths, "a-post"));
        assert_eq!(list_posts(&paths).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unique_slug_avoids_collisions() {
        let (paths, dir) = test_paths();
        save_post_local(&paths, &sample_meta("hello-world", "2026-12-01"), "x").unwrap();
        assert_eq!(unique_slug(&paths, "Hello World", None), "hello-world-2");
        assert_eq!(
            unique_slug(&paths, "Hello World", Some("hello-world")),
            "hello-world"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
