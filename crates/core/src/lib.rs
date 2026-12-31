//! Blogster core: platform-independent logic for the portable
//! Tauri announcements publisher.
//!
//! Everything here avoids OS-specific APIs and never touches
//! `%LOCALAPPDATA%`/`%APPDATA%`/registry/keyring — all state lives
//! beside the executable under a `PortablePaths` root.

pub mod publish;
pub mod store;
pub mod validate;
pub mod video;

use std::path::PathBuf;

/// Portable folder layout, resolved from the executable directory.
#[derive(Debug, Clone)]
pub struct PortablePaths {
    pub root: PathBuf,
    pub settings_dir: PathBuf,
    pub data_dir: PathBuf,
    pub temp_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub bin_dir: PathBuf,
    pub site_repo_dir: PathBuf,
    /// Unfinished editor drafts: drafts/<name>-draft/draft.json + images/.
    pub drafts_dir: PathBuf,
    /// Published posts' draft folders, moved here on publish:
    /// posts/<slug>/ (draft.json + images/ as an archive of the session).
    pub posts_dir: PathBuf,
}

impl PortablePaths {
    /// Root is derived from the given exe path (in production this is
    /// `std::env::current_exe()`'s parent, passed in by the shell).
    pub fn from_exe(exe: &std::path::Path) -> Self {
        let root = exe
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        Self::from_root(root)
    }

    pub fn from_root(root: PathBuf) -> Self {
        let site_repo_dir = root.join("site-repo");
        PortablePaths {
            settings_dir: root.join("settings"),
            data_dir: root.join("data"),
            temp_dir: root.join("temp"),
            assets_dir: root.join("assets"),
            bin_dir: root.join("bin"),
            site_repo_dir,
            drafts_dir: root.join("drafts"),
            posts_dir: root.join("posts"),
            root,
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            &self.settings_dir,
            &self.data_dir,
            &self.temp_dir,
            &self.assets_dir,
            &self.assets_dir.join("mascot"),
            &self.bin_dir,
            &self.drafts_dir,
            &self.posts_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn config_path(&self) -> PathBuf {
        self.settings_dir.join("config.json")
    }

    pub fn temp_post_dir(&self, slug: &str) -> PathBuf {
        self.temp_dir.join(slug)
    }

    /// Find a bundled tool: `bin/<name>` (with `.exe` on Windows),
    /// preferring portable copies over anything on PATH.
    pub fn tool_path(&self, name: &str) -> Option<PathBuf> {
        let candidates = [
            self.bin_dir.join(format!("{name}.exe")),
            self.bin_dir.join(name),
            self.bin_dir.join(name).join(format!("{name}.exe")),
            self.bin_dir.join(name).join(name),
            // Piper zip layout: bin/piper/piper/piper.exe
            self.bin_dir
                .join(name)
                .join(name)
                .join(format!("{name}.exe")),
            // PortableGit / MinGit layout: bin/git/cmd/git.exe
            self.bin_dir
                .join(name)
                .join("cmd")
                .join(format!("{name}.exe")),
            self.bin_dir.join(name).join("cmd").join(name),
        ];
        candidates.into_iter().find(|p| p.is_file())
    }
}
