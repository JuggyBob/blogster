#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Blogster — portable Tauri shell.
// All state lives beside the executable (see PortablePaths in
// blogster-core). Nothing is written to %LOCALAPPDATA%/%APPDATA%:
// the WebView2 user-data dir is redirected into ./data/webview2 and
// every other path is derived from the exe directory.

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use blogster_core::publish::*;
use blogster_core::store::*;
use blogster_core::validate::*;
use blogster_core::video::*;
use blogster_core::PortablePaths;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod github;
mod youtube;

#[derive(Clone, Default)]
struct GhLoginState {
    /// "idle" | "running" | "done" | "failed"
    phase: String,
    code: String,
    url: String,
    message: String,
}

#[derive(Clone, Default)]
struct TransferState {
    phase: String, // idle|running|done|failed
    label: String,
    files_done: u64,
    total_files: u64,
    bytes_done: u64,
    total_bytes: u64,
    skipped: u64,
    errors: u64,
    message: String,
}

#[derive(Clone)]
struct AppState {
    paths: PortablePaths,
    gh_login: std::sync::Arc<std::sync::Mutex<GhLoginState>>,
    transfer: std::sync::Arc<std::sync::Mutex<TransferState>>,
}

/// Hide console windows of spawned CLI tools when the parent is a GUI
/// app (CREATE_NO_WINDOW) so gh/ffmpeg/piper never flash a console.
fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

/// Resolve a tool: portable `bin/` copy first, else PATH lookup.
fn tool_path(paths: &PortablePaths, name: &str) -> String {
    if let Some(p) = paths.tool_path(name) {
        return path_str(&p);
    }
    name.to_string()
}

/// Resolve the Python interpreter for Edge TTS: explicit setting wins
/// (relative paths are resolved against the portable root); empty or
/// plain "python" means auto — bundled bin/python if present, else PATH.
fn resolved_python(paths: &PortablePaths, settings: &Settings) -> String {
    let raw = settings.python_path.trim();
    if raw.is_empty() || raw == "python" {
        for cand in [
            paths.bin_dir.join("python").join("python.exe"),
            paths.bin_dir.join("python.exe"),
            paths.bin_dir.join("python").join("python"),
        ] {
            if cand.is_file() {
                return path_str(&cand);
            }
        }
        return "python".to_string();
    }
    let p = Path::new(raw);
    if p.is_absolute() {
        raw.to_string()
    } else {
        let full = paths.root.join(raw);
        if full.is_file() {
            path_str(&full)
        } else {
            raw.to_string()
        }
    }
}

fn prepare_cmd(program: &str, args: &[String], cwd: Option<&Path>) -> Command {
    let mut cmd = Command::new(program);
    no_window(&mut cmd);
    cmd.args(args);
    // Portable-first PATH: put the bundled bin/ ahead of the system
    // PATH so bundled git can find bundled gh (credential helper),
    // ffmpeg can find ffprobe, etc., on any machine.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let bin = dir.join("bin");
            let sep = if cfg!(windows) { ";" } else { ":" };
            let old = std::env::var("PATH").unwrap_or_default();
            cmd.env(
                "PATH",
                format!("{}{bin}{sep}{old}", "", bin = bin.display()),
            );
            // Keep gh credentials inside the portable folder so they
            // transfer between copies/machines with everything else.
            cmd.env("GH_CONFIG_DIR", dir.join("settings").join("gh"));
        }
    }
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.stdin(Stdio::null());
    cmd
}

fn run_output(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
) -> Result<std::process::Output, String> {
    prepare_cmd(program, args, cwd).output().map_err(|e| {
        format!("Could not run `{program}`: {e}. Is it installed (or placed in Blogster/bin/)?")
    })
}

/// Like `run_output`, but kills the child after `timeout_secs` so a
/// wedged encoder/TTS can never hang the app forever.
fn run_output_timeout(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
    timeout_secs: u64,
) -> Result<std::process::Output, String> {
    use std::io::Read;
    let mut cmd = prepare_cmd(program, args, cwd);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| {
        format!("Could not run `{program}`: {e}. Is it installed (or placed in Blogster/bin/)?")
    })?;
    let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<u8>)>();
    if let Some(mut so) = child.stdout.take() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = so.read_to_end(&mut buf);
            let _ = tx.send((true, buf));
        });
    }
    if let Some(mut se) = child.stderr.take() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = se.read_to_end(&mut buf);
            let _ = tx.send((false, buf));
        });
    }
    drop(tx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("`{program}` timed out after {timeout_secs}s"));
            }
            Err(e) => return Err(format!("Could not run `{program}`: {e}")),
        }
    };
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    for (is_out, buf) in rx {
        if is_out {
            stdout = buf;
        } else {
            stderr = buf;
        }
    }
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

/// One-line summary of an ffmpeg failure (last Error line, capped) —
/// full version banners in toasts help nobody.
fn ffmpeg_error_summary(text: &str) -> String {
    for line in text.lines().rev() {
        let l = line.trim();
        if l.to_lowercase().contains("error") && l.len() > 12 {
            return l.chars().take(300).collect();
        }
    }
    tail_text(text, 300)
}

/// Resolve a staged file path, falling back to the current draft's
/// images/ folder by basename. Covers drafts renamed after staging
/// (untitled-draft -> <title>-draft), which strand absolute paths.
fn resolve_staged(paths: &PortablePaths, draft_id: Option<&str>, raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.exists() {
        return p;
    }
    if let Some(did) = draft_id {
        if let Some(name) = Path::new(raw).file_name() {
            let cand = paths
                .drafts_dir
                .join(slugify(did))
                .join("images")
                .join(name);
            if cand.exists() {
                return cand;
            }
        }
    }
    p
}

fn tail_text(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        s[s.len() - max..].to_string()
    }
}

fn combined(out: &std::process::Output) -> String {
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    s
}

// ---------------------------------------------------------------- commands

#[tauri::command]
fn bootstrap(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    let paths = &state.paths;
    paths.ensure_dirs().map_err(|e| e.to_string())?;
    let settings = load_settings(paths);
    // First run: persist defaults so settings/config.json exists (and
    // later saves have something to overwrite) from the very start.
    let first_run = !paths.config_path().exists();
    if first_run {
        let _ = save_settings(paths, &settings);
    }
    let posts = list_posts(paths);
    adopt_machine_gh_config(paths, false);
    let gh = gh_status(paths);
    Ok(serde_json::json!({
        "root": path_str(&paths.root),
        "settings": settings,
        "siteRepo": path_str(&resolve_site_repo(paths, &settings)),
        "siteRepoDefault": path_str(&paths.site_repo_dir),
        "posts": posts,
        "tags": all_tags(&list_posts(paths)),
        "gh": gh,
        "pythonPath": resolved_python(paths, &settings),
        "firstRun": first_run,
    }))
}

/// One-time adoption: if the portable gh config (GH_CONFIG_DIR) has
/// no sign-in yet but the machine-level gh config does (pre-transfer
/// installs stored it in AppData/credential-store land), copy it over
/// so exe-only updates don't appear "signed out".
fn adopt_machine_gh_config(paths: &PortablePaths, force: bool) {
    let target = paths.settings_dir.join("gh");
    if !force && target.join("hosts.yml").exists() {
        return;
    }
    let Some(src) = machine_gh_config_dir() else {
        return;
    };
    if !src.join("hosts.yml").is_file() {
        return;
    }
    let mut stack = vec![src];
    while let Some(dir) = stack.pop() {
        let rel = dir
            .strip_prefix(machine_gh_config_dir().unwrap_or_default())
            .unwrap_or(Path::new(""));
        let out_dir = target.join(rel);
        let _ = std::fs::create_dir_all(&out_dir);
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let name = p.file_name().unwrap_or_default();
                    let dst = out_dir.join(&name);
                    let overwrite =
                        force && name.to_string_lossy() == "hosts.yml";
                    if !dst.exists() || overwrite {
                        let _ = std::fs::copy(&p, &dst);
                    }
                }
            }
        }
    }
}

fn gh_token_string(gh: &str) -> String {
    match run_output(gh, &["auth".into(), "token".into()], None) {
        Ok(out) if out.status.success() => {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        }
        _ => String::new(),
    }
}

fn gh_status(paths: &PortablePaths) -> serde_json::Value {
    let gh = tool_path(paths, "gh");
    let token_ok = |gh: &str| !gh_token_string(gh).is_empty();
    let mut out = run_output(&gh, &["auth".into(), "status".into()], None);
    let mut authed = matches!(&out, Ok(o) if o.status.success()) || token_ok(&gh);
    if !authed {
        // Portable config may be empty while the machine-level gh
        // sign-in exists (pre-GH_CONFIG_DIR installs): adopt forcefully
        // (overwrite hosts.yml) and re-check once.
        adopt_machine_gh_config(paths, true);
        out = run_output(&gh, &["auth".into(), "status".into()], None);
        authed = matches!(&out, Ok(o) if o.status.success()) || token_ok(&gh);
    }
    match out {
        Ok(out) => serde_json::json!({
            "found": true,
            "authed": authed,
            "program": gh,
            "detail": tail_text(&combined(&out), 600),
        }),
        Err(e) => serde_json::json!({
            "found": false,
            "authed": authed,
            "program": gh,
            "detail": e,
        }),
    }
}

fn find_device_code(line: &str) -> Option<String> {
    for tok in line.split_whitespace() {
        let t = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        let b = t.as_bytes();
        if b.len() == 9
            && b[4] == b'-'
            && t.chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
        {
            return Some(t.to_string());
        }
    }
    None
}

fn find_device_url(line: &str) -> Option<String> {
    let i = line.find("https://github.com/login/device")?;
    line[i..]
        .split_whitespace()
        .next()
        .map(|s| s.trim_end_matches(['.', ',']).to_string())
}

/// Start `gh auth login --web` in the background (returns immediately).
/// The frontend polls `gh_login_poll`: when gh prints the one-time
/// code we copy it to the clipboard and open the device page in the
/// user's default browser ourselves — no TTY/interactive prompt, no
/// console window, and the code only lands on the clipboard once it
/// actually exists.
#[tauri::command]
async fn gh_login(state: tauri::State<'_, AppState>) -> Result<String, String> {
    {
        let st = state.gh_login.lock().unwrap();
        if st.phase == "running" {
            return Ok("already-running".to_string());
        }
    }
    {
        let mut st = state.gh_login.lock().unwrap();
        *st = GhLoginState {
            phase: "running".to_string(),
            ..Default::default()
        };
    }
    let paths = state.paths.clone();
    let shared = state.gh_login.clone();
    std::thread::spawn(move || {
        let set_state = |phase: &str, code: &str, url: &str, message: String| {
            let mut st = shared.lock().unwrap();
            st.phase = phase.to_string();
            if !code.is_empty() {
                st.code = code.to_string();
            }
            if !url.is_empty() {
                st.url = url.to_string();
            }
            st.message = message;
        };
        let gh = tool_path(&paths, "gh");
        let mut cmd = Command::new(&gh);
        no_window(&mut cmd);
        cmd.args([
            "auth",
            "login",
            "--hostname",
            "github.com",
            "--git-protocol",
            "https",
            "--web",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let bin = dir.join("bin");
                let sep = if cfg!(windows) { ";" } else { ":" };
                let old = std::env::var("PATH").unwrap_or_default();
                cmd.env("PATH", format!("{}{bin}{sep}{old}", "", bin = bin.display()));
            }
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                set_state("failed", "", "", format!("Could not start gh: {e}"));
                return;
            }
        };
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        for stream in [
            child.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            child.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let tx = tx.clone();
            std::thread::spawn(move || {
                use std::io::{BufRead, BufReader};
                let reader = BufReader::new(stream);
                for line in reader.lines().map_while(Result::ok) {
                    let _ = tx.send(line);
                }
            });
        }
        drop(tx);
        let mut all = String::new();
        let mut opened = false;
        let mut code = String::new();
        let mut url = String::new();
        for line in &rx {
            all.push_str(&line);
            all.push('\n');
            if url.is_empty() {
                if let Some(u) = find_device_url(&line) {
                    url = u;
                    set_state("running", &code, &url, String::new());
                }
            }
            if code.is_empty() {
                if let Some(c) = find_device_code(&line) {
                    code = c;
                    set_state("running", &code, &url, String::new());
                    if !opened {
                        opened = true;
                        // Copy the (just-issued) code and open the
                        // device page in the default browser.
                        if let Ok(mut clip) = arboard::Clipboard::new() {
                            let _ = clip.set_text(code.clone());
                        }
                        open_with_system(if url.is_empty() {
                            "https://github.com/login/device"
                        } else {
                            &url
                        });
                    }
                }
            }
        }
        match child.wait() {
            Ok(status) if status.success() => {
                set_state("done", &code, &url, "GitHub CLI is now authenticated.".to_string())
            }
            Ok(status) => set_state(
                "failed",
                &code,
                &url,
                format!(
                    "GitHub login did not complete (exit {status}):\n{}",
                    tail_text(&all, 1200)
                ),
            ),
            Err(e) => set_state("failed", &code, &url, format!("gh login failed: {e}")),
        }
    });
    Ok("started".to_string())
}

#[tauri::command]
fn gh_login_poll(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    let st = state.gh_login.lock().unwrap();
    Ok(serde_json::json!({
        "phase": if st.phase.is_empty() { "idle" } else { &st.phase },
        "code": st.code,
        "url": st.url,
        "message": st.message,
    }))
}

#[tauri::command]
fn load_settings_cmd(state: tauri::State<'_, AppState>) -> Settings {
    load_settings(&state.paths)
}

#[tauri::command]
fn save_settings_cmd(state: tauri::State<'_, AppState>, settings: Settings) -> Result<(), String> {
    save_settings(&state.paths, &settings)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_posts_cmd(state: tauri::State<'_, AppState>) -> Vec<PostMeta> {
    list_posts(&state.paths)
}

#[derive(Serialize)]
struct LoadedPost {
    meta: PostMeta,
    body: String,
}

#[tauri::command]
fn load_post_cmd(state: tauri::State<'_, AppState>, slug: String) -> Result<LoadedPost, String> {
    let meta = load_post_meta(&state.paths, &slug)
        .ok_or_else(|| format!("Post '{slug}' not found in local data/."))?;
    let body = load_post_body(&state.paths, &slug).unwrap_or_default();
    Ok(LoadedPost { meta, body })
}

/// Stage an uploaded/pasted file's bytes under drafts/<draft-id>/images/.
#[tauri::command]
fn stage_file(
    state: tauri::State<'_, AppState>,
    draft_id: String,
    filename: String,
    base64_data: String,
) -> Result<String, String> {
    let paths = &state.paths;
    paths.ensure_dirs().map_err(|e| e.to_string())?;
    let safe_name = {
        let stem = safe_image_stem(&filename);
        let ext = file_extension(&filename);
        if ext.is_empty() {
            stem
        } else {
            format!("{stem}.{ext}")
        }
    };
    let dir = paths
        .drafts_dir
        .join(slugify(&draft_id))
        .join("images");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let bytes = B64
        .decode(base64_data.as_bytes())
        .map_err(|e| format!("Could not decode uploaded file {filename}: {e}"))?;
    let mut target = dir.join(&safe_name);
    let mut n = 2;
    while target.exists() {
        let stem = target.file_stem().unwrap_or_default().to_string_lossy();
        target = dir.join(format!("{stem}-{n}.{}", file_extension(&filename)));
        n += 1;
    }
    std::fs::write(&target, bytes).map_err(|e| e.to_string())?;
    Ok(path_str(&target))
}

// ------------------------------------------------------------------- drafts
// Drafts live in drafts/<name>-draft/ (draft.json + images/). On
// publish the folder moves to posts/<slug>/ as the session archive.

fn draft_existing_ids(paths: &PortablePaths) -> Vec<String> {
    let mut ids = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&paths.drafts_dir) {
        for e in entries.flatten() {
            if e.path().is_dir() {
                ids.push(e.file_name().to_string_lossy().to_string());
            }
        }
    }
    ids.sort();
    ids
}

#[tauri::command]
fn draft_id_for_title(state: tauri::State<'_, AppState>, title: String) -> String {
    let paths = &state.paths;
    let _ = paths.ensure_dirs();
    draft_folder_name(&title, &draft_existing_ids(paths))
}

#[tauri::command]
fn list_drafts(state: tauri::State<'_, AppState>) -> Vec<serde_json::Value> {
    let paths = &state.paths;
    let _ = paths.ensure_dirs();
    let mut out = Vec::new();
    for id in draft_existing_ids(paths) {
        let file = paths.drafts_dir.join(&id).join("draft.json");
        let (title, updated) = match std::fs::read_to_string(&file) {
            Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(v) => (
                    v.get("title")
                        .and_then(|t| t.as_str())
                        .unwrap_or("")
                        .to_string(),
                    v.get("updatedAt")
                        .and_then(|t| t.as_str())
                        .unwrap_or("")
                        .to_string(),
                ),
                Err(_) => (String::new(), String::new()),
            },
            Err(_) => continue,
        };
        out.push(serde_json::json!({
            "id": id,
            "title": if title.is_empty() { "Untitled draft".to_string() } else { title },
            "updatedAt": updated,
        }));
    }
    out.sort_by(|a, b| {
        b.get("updatedAt")
            .and_then(|v| v.as_str())
            .cmp(&a.get("updatedAt").and_then(|v| v.as_str()))
    });
    out
}

#[tauri::command]
fn load_draft(state: tauri::State<'_, AppState>, draft_id: String) -> Result<serde_json::Value, String> {
    let paths = &state.paths;
    let dir = paths.drafts_dir.join(slugify(&draft_id));
    let text = std::fs::read_to_string(dir.join("draft.json"))
        .map_err(|e| format!("Could not read draft: {e}"))?;
    let mut v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("Draft data corrupt: {e}"))?;
    let augment = |arr: &mut Vec<serde_json::Value>| {
        for item in arr.iter_mut() {
            let abs = item
                .get("filename")
                .and_then(|f| f.as_str())
                .filter(|f| !f.is_empty())
                .map(|f| path_str(&dir.join("images").join(f)))
                .or_else(|| {
                    item.get("path")
                        .and_then(|p| p.as_str())
                        .map(|s| s.to_string())
                });
            if let Some(abs) = abs {
                item["absPath"] = serde_json::Value::String(abs);
            }
        }
    };
    if let Some(heroes) = v.get_mut("heroes").and_then(|h| h.as_array_mut()) {
        augment(heroes);
    }
    if let Some(inline) = v.get_mut("inlineFiles").and_then(|h| h.as_array_mut()) {
        augment(inline);
    }
    Ok(v)
}

#[tauri::command]
fn save_draft(
    state: tauri::State<'_, AppState>,
    draft_id: String,
    data: serde_json::Value,
) -> Result<(), String> {
    let paths = &state.paths;
    paths.ensure_dirs().map_err(|e| e.to_string())?;
    let dir = paths.drafts_dir.join(slugify(&draft_id));
    std::fs::create_dir_all(dir.join("images")).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("draft.json"), text).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn delete_draft(state: tauri::State<'_, AppState>, draft_id: String) -> Result<(), String> {
    let dir = state.paths.drafts_dir.join(slugify(&draft_id));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn rename_draft(
    state: tauri::State<'_, AppState>,
    old_id: String,
    new_id: String,
) -> Result<String, String> {
    let paths = &state.paths;
    let from = paths.drafts_dir.join(slugify(&old_id));
    let new_id = slugify(&new_id);
    let to = paths.drafts_dir.join(&new_id);
    if from == to {
        return Ok(new_id);
    }
    if to.exists() {
        return Err(format!("A draft folder named {new_id} already exists."));
    }
    if from.exists() {
        std::fs::rename(&from, &to).map_err(|e| e.to_string())?;
    }
    Ok(new_id)
}

// ------------------------------------------------------------- transfer
// Copy a previous portable folder's user data (settings, posts,
// drafts, temp incl. generated videos) into this copy. Never
// overwrites existing target files (except a just-created default
// config on first run, and the opt-in site-repo replacement).

fn dir_stats(root: &Path) -> (u64, u64) {
    let (mut files, mut bytes) = (0u64, 0u64);
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if let Ok(meta) = e.metadata() {
                    files += 1;
                    bytes += meta.len();
                }
            }
        }
    }
    (files, bytes)
}

fn machine_gh_config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("GitHub CLI"))
    } else if let Ok(x) = std::env::var("XDG_CONFIG_HOME") {
        Some(PathBuf::from(x).join("gh"))
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("gh"))
    }
}

struct TransferCategory {
    key: &'static str,
    label: &'static str,
    src: PathBuf,
    dst: PathBuf,
    default_checked: bool,
    replace_target: bool,
}

#[tauri::command]
fn transfer_scan(
    state: tauri::State<'_, AppState>,
    old_root: String,
) -> Result<serde_json::Value, String> {
    let paths = &state.paths;
    let new_root = path_str(&paths.root);
    if paths_overlap(&old_root, &new_root) {
        return Err(
            "That folder overlaps this Blogster copy — pick the older portable folder itself, not a parent or subfolder."
                .to_string(),
        );
    }
    let old = PathBuf::from(&old_root);
    let looks_like_blogster = old.join("settings/config.json").is_file()
        || old.join("data").is_dir()
        || old.join("drafts").is_dir();
    if !looks_like_blogster {
        return Err(
            "That folder doesn't look like a Blogster portable folder (no settings/data found inside)."
                .to_string(),
        );
    }
    let old_portable_gh = old.join("settings/gh");
    let mut cats: Vec<TransferCategory> = vec![
        TransferCategory { key: "settings", label: "Settings & connections", src: old.join("settings"), dst: paths.settings_dir.clone(), default_checked: true, replace_target: false },
        TransferCategory { key: "data", label: "Posts archive (data)", src: old.join("data"), dst: paths.data_dir.clone(), default_checked: true, replace_target: false },
        TransferCategory { key: "drafts", label: "Drafts", src: old.join("drafts"), dst: paths.drafts_dir.clone(), default_checked: true, replace_target: false },
        TransferCategory { key: "posts", label: "Published sessions (posts)", src: old.join("posts"), dst: paths.posts_dir.clone(), default_checked: true, replace_target: false },
        TransferCategory { key: "temp", label: "Temp files & generated videos", src: old.join("temp"), dst: paths.temp_dir.clone(), default_checked: true, replace_target: false },
        TransferCategory { key: "mascot", label: "Mascot assets", src: old.join("assets/mascot"), dst: paths.assets_dir.join("mascot"), default_checked: true, replace_target: false },
        TransferCategory { key: "siteRepo", label: "Site-repo clone (replace)", src: old.join("site-repo"), dst: paths.site_repo_dir.clone(), default_checked: false, replace_target: true },
    ];
    if !old_portable_gh.is_dir() {
        if let Some(gh_dir) = machine_gh_config_dir() {
            if gh_dir.is_dir() {
                cats.push(TransferCategory {
                    key: "ghConfig",
                    label: "GitHub sign-in (machine config)",
                    src: gh_dir,
                    dst: paths.settings_dir.join("gh"),
                    default_checked: true,
                    replace_target: false,
                });
            }
        }
    }
    let mut total_files = 0u64;
    let mut total_bytes = 0u64;
    let categories: Vec<serde_json::Value> = cats
        .iter()
        .map(|c| {
            let exists = c.src.is_dir();
            let (files, bytes) = if exists { dir_stats(&c.src) } else { (0, 0) };
            total_files += files;
            total_bytes += bytes;
            serde_json::json!({
                "key": c.key, "label": c.label, "exists": exists,
                "files": files, "bytes": bytes, "defaultChecked": c.default_checked,
            })
        })
        .collect();
    Ok(serde_json::json!({
        "oldRoot": old_root, "categories": categories,
        "totalFiles": total_files, "totalBytes": total_bytes,
    }))
}

fn copy_tree(
    src: &Path,
    dst: &Path,
    overwrite_config: bool,
    state: &std::sync::Arc<std::sync::Mutex<TransferState>>,
    label: &str,
) -> (u64, u64, u64) {
    let (mut copied, mut skipped, mut errors) = (0u64, 0u64, 0u64);
    let mut stack = vec![src.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rel = dir.strip_prefix(src).unwrap_or(Path::new(""));
        let target_dir = dst.join(rel);
        let _ = std::fs::create_dir_all(&target_dir);
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                let name = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let target = target_dir.join(&name);
                let is_config =
                    overwrite_config && rel == Path::new("") && name == "config.json";
                if target.exists() && !is_config {
                    skipped += 1;
                } else {
                    match std::fs::copy(&p, &target) {
                        Ok(bytes) => {
                            copied += 1;
                            let mut st = state.lock().unwrap();
                            st.files_done += 1;
                            st.bytes_done += bytes;
                            st.label = label.to_string();
                            continue;
                        }
                        Err(_) => errors += 1,
                    }
                }
                let mut st = state.lock().unwrap();
                st.files_done += 1;
                st.skipped = skipped;
                st.errors = errors;
                st.label = label.to_string();
            }
        }
    }
    (copied, skipped, errors)
}

fn fixup_config_paths(new_root: &Path, old_root: &str, site_repo_copied: bool) {
    let cfg = new_root.join("settings/config.json");
    let Ok(text) = std::fs::read_to_string(&cfg) else { return };
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&text) else { return };
    let new_root_s = path_str(new_root);
    let mut changed = false;
    if let Some(obj) = v.as_object_mut() {
        for key in ["site_repo_dir", "python_path", "tts_voice", "piper_path"] {
            let Some(cur) = obj.get(key).and_then(|x| x.as_str()).map(|s| s.to_string()) else {
                continue;
            };
            if cur.is_empty() {
                continue;
            }
            let rewritten = rewrite_root_prefix(&cur, old_root, &new_root_s);
            if rewritten != cur {
                // Old site-repo path without copying the clone: fall
                // back to this copy's bundled site-repo instead of
                // pointing back at the old folder.
                let value = if key == "site_repo_dir" && !site_repo_copied {
                    String::new()
                } else {
                    rewritten
                };
                obj.insert(key.to_string(), serde_json::Value::String(value));
                changed = true;
            }
        }
    }
    if changed {
        if let Ok(text) = serde_json::to_string_pretty(&v) {
            let _ = std::fs::write(&cfg, text);
        }
    }
}

#[tauri::command]
async fn transfer_copy(
    state: tauri::State<'_, AppState>,
    old_root: String,
    categories: Vec<String>,
    delete_old: bool,
    overwrite_config: bool,
) -> Result<String, String> {
    {
        let st = state.transfer.lock().unwrap();
        if st.phase == "running" {
            return Ok("already-running".to_string());
        }
    }
    let new_root_s = path_str(&state.paths.root);
    if paths_overlap(&old_root, &new_root_s) {
        return Err("Old and new folders overlap — refusing to copy.".to_string());
    }
    let old = PathBuf::from(&old_root);
    let paths = state.paths.clone();
    let shared = state.transfer.clone();
    let new_root_s2 = new_root_s.clone();
    std::thread::spawn(move || {
        let set = |phase: &str, message: String| {
            let mut st = shared.lock().unwrap();
            st.phase = phase.to_string();
            st.message = message;
        };
        let _ = paths.ensure_dirs();
        // Rebuild category list with the same mapping as the scan.
        let keys: Vec<&str> = categories.iter().map(|s| s.as_str()).collect();
        let mut plan: Vec<(TransferCategory, String)> = Vec::new();
        let push_cat = |key: &str, label: &'static str, src: PathBuf, dst: PathBuf, replace: bool, plan: &mut Vec<(TransferCategory, String)>| {
            if keys.contains(&key) && src.is_dir() {
                plan.push((
                    TransferCategory {
                        key: match key {
                            "settings" => "settings",
                            "data" => "data",
                            "drafts" => "drafts",
                            "posts" => "posts",
                            "temp" => "temp",
                            "mascot" => "mascot",
                            "siteRepo" => "siteRepo",
                            _ => "ghConfig",
                        },
                        label,
                        src,
                        dst,
                        default_checked: true,
                        replace_target: replace,
                    },
                    key.to_string(),
                ));
            }
        };
        push_cat("settings", "Settings & connections", old.join("settings"), paths.settings_dir.clone(), false, &mut plan);
        push_cat("data", "Posts archive", old.join("data"), paths.data_dir.clone(), false, &mut plan);
        push_cat("drafts", "Drafts", old.join("drafts"), paths.drafts_dir.clone(), false, &mut plan);
        push_cat("posts", "Published sessions", old.join("posts"), paths.posts_dir.clone(), false, &mut plan);
        push_cat("temp", "Temp files & videos", old.join("temp"), paths.temp_dir.clone(), false, &mut plan);
        push_cat("mascot", "Mascot assets", old.join("assets/mascot"), paths.assets_dir.join("mascot"), false, &mut plan);
        push_cat("siteRepo", "Site-repo clone", old.join("site-repo"), paths.site_repo_dir.clone(), true, &mut plan);
        if keys.contains(&"ghConfig") {
            if let Some(gh_dir) = machine_gh_config_dir() {
                if gh_dir.is_dir() && !old.join("settings/gh").is_dir() {
                    plan.push((
                        TransferCategory {
                            key: "ghConfig",
                            label: "GitHub sign-in",
                            src: gh_dir,
                            dst: paths.settings_dir.join("gh"),
                            default_checked: true,
                            replace_target: false,
                        },
                        "ghConfig".to_string(),
                    ));
                }
            }
        }

        let (mut total_files, mut total_bytes) = (0u64, 0u64);
        for (cat, _) in &plan {
            let (f, b) = dir_stats(&cat.src);
            total_files += f;
            total_bytes += b;
        }
        {
            let mut st = shared.lock().unwrap();
            *st = TransferState {
                phase: "running".to_string(),
                label: String::new(),
                files_done: 0,
                total_files,
                bytes_done: 0,
                total_bytes,
                skipped: 0,
                errors: 0,
                message: String::new(),
            };
        }

        let site_repo_copied = plan.iter().any(|(_, k)| k == "siteRepo");
        let (mut tot_copied, mut tot_skipped, mut tot_errors) = (0u64, 0u64, 0u64);
        for (cat, key) in &plan {
            if cat.replace_target && cat.dst.exists() {
                let _ = std::fs::remove_dir_all(&cat.dst);
            }
            let allow_overwrite = overwrite_config && key == "settings";
            let (copied, skipped, errors) =
                copy_tree(&cat.src, &cat.dst, allow_overwrite, &shared, cat.label);
            tot_copied += copied;
            tot_skipped += skipped;
            tot_errors += errors;
        }
        {
            let mut st = shared.lock().unwrap();
            st.skipped = tot_skipped;
            st.errors = tot_errors;
        }
        fixup_config_paths(&paths.root, &old_root, site_repo_copied);

        let mut message = format!(
            "Copied {tot_copied} files · {tot_skipped} skipped (already here) · {tot_errors} errors."
        );
        if delete_old && tot_errors == 0 && tot_skipped == 0 {
            match std::fs::remove_dir_all(&old) {
                Ok(()) => message.push_str(" Old folder deleted."),
                Err(e) => message.push_str(&format!(" Old folder could not be deleted: {e}")),
            }
        } else if delete_old {
            message.push_str(" Old folder kept (some files were skipped or failed — nothing was lost).");
        }
        let _ = new_root_s2;
        set(if tot_errors > 0 { "failed" } else { "done" }, message);
    });
    Ok("started".to_string())
}

#[tauri::command]
fn transfer_poll(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    let st = state.transfer.lock().unwrap();
    Ok(serde_json::json!({
        "phase": if st.phase.is_empty() { "idle" } else { &st.phase },
        "label": st.label,
        "filesDone": st.files_done,
        "totalFiles": st.total_files,
        "bytesDone": st.bytes_done,
        "totalBytes": st.total_bytes,
        "skipped": st.skipped,
        "errors": st.errors,
        "message": st.message,
    }))
}

/// Read a local image as a data URL for in-app previews.
#[tauri::command]
fn read_image_data_url(state: tauri::State<'_, AppState>, path: String) -> Result<String, String> {
    let p = PathBuf::from(&path);
    let root = state.paths.root.clone();
    let canon = p
        .canonicalize()
        .map_err(|e| format!("Cannot read {path}: {e}"))?;
    let root_canon = root.canonicalize().unwrap_or(root.clone());
    let settings = load_settings(&state.paths);
    let site_repo = resolve_site_repo(&state.paths, &settings);
    let site_canon = site_repo.canonicalize().unwrap_or(site_repo.clone());
    if !canon.starts_with(&root_canon) && !canon.starts_with(&site_canon) {
        return Err(
            "Only files inside the Blogster folder or the site repo can be previewed.".into(),
        );
    }
    let ext = file_extension(&path);
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    };
    let bytes = std::fs::read(&canon).map_err(|e| e.to_string())?;
    Ok(format!("data:{mime};base64,{}", B64.encode(bytes)))
}

fn resolve_site_repo(paths: &PortablePaths, settings: &Settings) -> PathBuf {
    if settings.site_repo_dir.trim().is_empty() {
        paths.site_repo_dir.clone()
    } else {
        let p = PathBuf::from(settings.site_repo_dir.trim());
        if p.is_absolute() {
            p
        } else {
            paths.root.join(p)
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)] // kept for diagnostics / future use
struct StagedFile {
    path: String,
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)] // `name` kept for diagnostics / future use
struct InlineFile {
    token: String,
    path: String,
    name: String,
}

/// One ordered hero-gallery item from the editor: a staged local
/// image (`kind == "image"`, path/name set) or a YouTube video
/// (`kind == "youtube"`, video_id/url/title set — nothing is copied
/// or converted for videos, and they never reach the X handoff or
/// the Shorts renderer, which use hero images only).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeroMedia {
    kind: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    video_id: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    alt: Option<String>,
    #[serde(default)]
    caption: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PublishPayload {
    mode: String, // "create" | "update"
    current_slug: Option<String>,
    title: String,
    description: String,
    tags: Vec<String>,
    link: String,
    body: String,
    #[serde(default)]
    hero_media: Vec<HeroMedia>,
    /// Video ID -> display title, for expanding {{youtube:…}} tokens
    /// in the body into embed HTML (site copy only).
    #[serde(default)]
    youtube_titles: std::collections::HashMap<String, String>,
    /// Editor draft folder to archive into posts/<slug>/ after publish.
    #[serde(default)]
    draft_id: Option<String>,
    inline_files: Vec<InlineFile>,
}

#[derive(Debug, Serialize)]
struct PublishResult {
    slug: String,
    meta: PostMeta,
    x_text: String,
    committed: bool,
    pushed: bool,
    warnings: Vec<String>,
}

fn convert_to_webp(paths: &PortablePaths, input: &Path, output: &Path) -> Result<(), String> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let ffmpeg = tool_path(paths, "ffmpeg");
    let args = webp_convert_args(
        &path_str(input),
        &path_str(output),
        WEBP_MAX_WIDTH,
        WEBP_QUALITY,
    );
    let out = run_output(&ffmpeg, &args, None)?;
    if !out.status.success() || !output.exists() {
        return Err(format!(
            "Image conversion failed for {}:\n{}",
            input.display(),
            ffmpeg_error_summary(&combined(&out))
        ));
    }
    Ok(())
}

fn collect_files_recursive(dir: &Path, rel_base: &str, out: &mut Vec<String>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let rel = format!("{rel_base}/{name}");
            if p.is_dir() {
                collect_files_recursive(&p, &rel, out);
            } else {
                out.push(rel);
            }
        }
    }
}

/// Commit file upserts/deletions to the site repo via the GitHub
/// Git Data API (no git binary needed). Local files are already
/// written; failures become warnings, not lost posts.
fn commit_changes(
    paths: &PortablePaths,
    site_repo: &Path,
    message: &str,
    upserts: &[(String, PathBuf)],
    deletions: &[String],
    warnings: &mut Vec<String>,
) -> (bool, bool) {
    match github::commit_via_api(paths, site_repo, message, upserts, deletions) {
        Ok(()) => (true, true),
        Err(e) => {
            warnings.push(format!("Saved locally, but the GitHub commit failed: {e}"));
            (false, false)
        }
    }
}

fn publish_impl(paths: &PortablePaths, payload: PublishPayload) -> Result<PublishResult, String> {
    let tags = normalize_tags(&payload.tags);
    let draft = PostDraft {
        title: payload.title.clone(),
        description: payload.description.clone(),
        tags: tags.clone(),
        link: payload.link.clone(),
        body: payload.body.clone(),
    };
    validate_draft(&draft).map_err(|e| e.to_string())?;

    let settings = load_settings(paths);
    let site_repo = resolve_site_repo(paths, &settings);
    let content_dir = site_repo.join("src/content/announcements");
    if !site_repo.is_dir() {
        return Err(format!(
            "Site repo not found at {}.\nClone your site into the Blogster folder (or set its path in Settings), then try again.",
            site_repo.display()
        ));
    }
    std::fs::create_dir_all(&content_dir).map_err(|e| e.to_string())?;

    let is_update = payload.mode == "update";
    let existing = payload
        .current_slug
        .as_deref()
        .and_then(|s| load_post_meta(paths, s));
    let slug = match (&payload.current_slug, &existing) {
        (Some(cur), Some(_)) => cur.clone(),
        _ => unique_slug(paths, &payload.title, payload.current_slug.as_deref()),
    };

    // Hero media: images become files; videos stay bare links/IDs.
    // Validate video entries up front so a bad link fails fast.
    let video_id_of = |m: &HeroMedia| -> Option<String> {
        m.video_id
            .as_deref()
            .filter(|id| is_valid_youtube_id(id.trim()))
            .map(|id| id.trim().to_string())
            .or_else(|| m.url.as_deref().and_then(youtube_id_from_url))
    };
    for m in &payload.hero_media {
        if m.kind != "image" && m.kind != "youtube" {
            return Err(format!("Unknown hero media kind: {}", m.kind));
        }
        if m.kind == "youtube" && video_id_of(m).is_none() {
            return Err(
                "A hero YouTube video has no valid link. Paste a full YouTube URL and press Enter, or remove it."
                    .into(),
            );
        }
        if m.kind == "image" && m.path.as_deref().unwrap_or("").is_empty() {
            return Err("A hero image is missing its file. Remove it or pick it again.".into());
        }
    }

    // 1) Originals -> temp/<slug>/ (hero IMAGES only, untouched
    // format; this folder is what X handoff + Shorts read, so videos
    // deliberately never land here).
    let temp_dir = paths.temp_post_dir(&slug);
    std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    let mut img_seq = 0usize;
    for m in payload.hero_media.iter().filter(|m| m.kind == "image") {
        img_seq += 1;
        let path = m.path.as_deref().unwrap_or("");
        let src = resolve_staged(paths, payload.draft_id.as_deref(), path);
        if !src.exists() {
            return Err(format!("Staged hero image missing: {path}"));
        }
        let ext = file_extension(m.name.as_deref().unwrap_or(""));
        let dest = temp_dir.join(format!(
            "hero-{}.{}",
            img_seq,
            if ext.is_empty() { "png" } else { &ext }
        ));
        std::fs::copy(&src, &dest).map_err(|e| format!("Could not stage hero image: {e}"))?;
    }

    // 2) WebP conversions into the site repo.
    let img_dir = site_repo.join("public/img/announcements").join(&slug);
    let mut existing_img_files: Vec<String> = Vec::new();
    // Snapshot existing inline images before the wipe: edit-publishes
    // must not delete body-referenced images the editor didn't
    // re-register as new uploads (they're referenced by site path).
    let preserve_dir = temp_dir.join(".preserve-inline");
    let _ = std::fs::remove_dir_all(&preserve_dir);
    if img_dir.exists() {
        if let Ok(entries) = std::fs::read_dir(&img_dir) {
            let _ = std::fs::create_dir_all(&preserve_dir);
            for e in entries.flatten() {
                let p = e.path();
                let name = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                if name.starts_with("inline-") && p.is_file() {
                    let _ = std::fs::copy(&p, preserve_dir.join(&name));
                }
            }
        }
        collect_files_recursive(
            &img_dir,
            &format!("public/img/announcements/{slug}"),
            &mut existing_img_files,
        );
        let _ = std::fs::remove_dir_all(&img_dir);
    }
    std::fs::create_dir_all(&img_dir).map_err(|e| e.to_string())?;

    // Convert images (numbered among images only); remember each
    // media index's site path for the ordered gallery build below.
    let mut hero_webp: Vec<String> = Vec::new();
    let mut webp_by_media: std::collections::HashMap<usize, String> = HashMap::new();
    let mut img_seq = 0usize;
    for (idx, m) in payload.hero_media.iter().enumerate() {
        if m.kind != "image" {
            continue;
        }
        img_seq += 1;
        let out = img_dir.join(format!("hero-{img_seq}.webp"));
        convert_to_webp(
            paths,
            &resolve_staged(paths, payload.draft_id.as_deref(), m.path.as_deref().unwrap_or("")),
            &out,
        )?;
        let site_path = format!("/img/announcements/{slug}/hero-{img_seq}.webp");
        webp_by_media.insert(idx, site_path.clone());
        hero_webp.push(site_path);
    }

    let mut body = payload.body.clone();
    for (i, inf) in payload.inline_files.iter().enumerate() {
        let out = img_dir.join(format!("inline-{}.webp", i + 1));
        convert_to_webp(
            paths,
            &resolve_staged(paths, payload.draft_id.as_deref(), &inf.path),
            &out,
        )?;
        let site_path = format!("/img/announcements/{slug}/inline-{}.webp", i + 1);
        body = body.replace(&format!("blogster-inline://{}", inf.token), &site_path);
    }
    if body.contains("blogster-inline://") {
        return Err("An inline image is referenced in the text but was not attached. Remove the marker or insert the image again.".into());
    }
    // Restore pre-existing inline images still referenced in the body
    // but not re-uploaded this time (e.g. site paths from an earlier
    // publish of this post being edited).
    let mut restored_inline: Vec<String> = Vec::new();
    {
        let fresh: Vec<String> = (0..payload.inline_files.len())
            .map(|i| format!("inline-{}.webp", i + 1))
            .collect();
        for name in referenced_site_images(&body, &slug) {
            if fresh.contains(&name) {
                continue;
            }
            let src = preserve_dir.join(&name);
            if src.is_file() {
                let _ = std::fs::copy(&src, img_dir.join(&name));
                restored_inline.push(name);
            }
        }
    }
    // Local copy keeps {{youtube:…}} tokens (editor chips); the site
    // copy gets click-to-play embed HTML expanded in their place.
    let local_body = body.clone();
    let site_body = expand_youtube_tokens(&body, &payload.youtube_titles)?;

    // 3) Frontmatter + article file in the site repo.
    let pub_date = existing
        .as_ref()
        .map(|m| m.pub_date.clone())
        .unwrap_or_else(today_utc);
    // Ordered gallery: the FIRST IMAGE is the cover (cards/OG need a
    // picture); every other item — images and videos alike — keeps
    // its editor order in `images:`.
    let mut hero_image: Option<String> = None;
    let mut hero_alt: Option<String> = None;
    let mut gallery_entries: Vec<GalleryEntry> = Vec::new();
    let mut gallery_meta: Vec<GalleryImage> = Vec::new();
    for (idx, m) in payload.hero_media.iter().enumerate() {
        let caption = m.caption.clone().filter(|c| !c.trim().is_empty());
        if m.kind == "youtube" {
            let id = video_id_of(m).unwrap_or_default();
            let title = m
                .title
                .clone()
                .filter(|t| !t.trim().is_empty())
                .or_else(|| payload.youtube_titles.get(&id).cloned());
            gallery_entries.push(GalleryEntry {
                src: None,
                youtube_id: Some(id.clone()),
                title: title.clone(),
                alt: m.alt.clone().unwrap_or_default(),
                caption: caption.clone(),
            });
            gallery_meta.push(GalleryImage {
                src: String::new(),
                youtube_id: Some(id),
                title,
                alt: m.alt.clone().unwrap_or_default(),
                caption,
            });
        } else if let Some(src) = webp_by_media.get(&idx) {
            if hero_image.is_none() {
                hero_image = Some(src.clone());
                hero_alt = m.alt.clone();
            } else {
                gallery_entries.push(GalleryEntry {
                    src: Some(src.clone()),
                    youtube_id: None,
                    title: None,
                    alt: m.alt.clone().unwrap_or_default(),
                    caption: caption.clone(),
                });
                gallery_meta.push(GalleryImage {
                    src: src.clone(),
                    youtube_id: None,
                    title: None,
                    alt: m.alt.clone().unwrap_or_default(),
                    caption,
                });
            }
        }
    }
    let md = build_frontmatter_markdown(
        &payload.title,
        &payload.description,
        &pub_date,
        &tags,
        hero_image.as_deref(),
        hero_alt.as_deref(),
        &gallery_entries,
        &site_body,
    );
    let site_file = content_dir.join(format!("{slug}.md"));
    std::fs::write(&site_file, &md).map_err(|e| format!("Could not write post file: {e}"))?;

    // 4) Local data/ copy + metadata.
    let x_text = compose_x_text(&payload.description, &tags, &payload.link);
    let meta = PostMeta {
        slug: slug.clone(),
        title: payload.title.trim().to_string(),
        description: payload.description.trim().to_string(),
        tags: tags.clone(),
        link: payload.link.trim().to_string(),
        pub_date: pub_date.clone(),
        updated_date: if is_update { Some(today_utc()) } else { None },
        hero_image: hero_image.clone(),
        hero_alt: hero_alt.clone(),
        gallery: gallery_meta.clone(),
        x_text: x_text.clone(),
        video_status: if is_update {
            existing
                .as_ref()
                .map(|m| m.video_status.clone())
                .unwrap_or_else(|| "skipped".into())
        } else {
            // NOT "pending": generate_video_start refuses to start when
            // status is already pending (that made the starter block
            // itself and the UI poll "rendering" forever). The video
            // thread flips none -> pending when it actually starts.
            "none".into()
        },
        video_path: existing.as_ref().and_then(|m| m.video_path.clone()),
        video_error: None,
        video_description: existing.as_ref().and_then(|m| m.video_description.clone()),
        video_progress: existing.as_ref().and_then(|m| m.video_progress),
        youtube_video_id: existing.as_ref().and_then(|m| m.youtube_video_id.clone()),
    };
    save_post_local(paths, &meta, &local_body).map_err(|e| e.to_string())?;

    let mut settings2 = settings.clone();
    remember_tags(&mut settings2, &tags);
    let _ = save_settings(paths, &settings2);

    // 5) Commit via the GitHub API (best effort; local publish succeeded).
    let mut warnings = Vec::new();
    let mut upserts: Vec<(String, PathBuf)> = vec![(
        format!("src/content/announcements/{slug}.md"),
        site_file.clone(),
    )];
    let mut new_img_names: Vec<String> = Vec::new();
    for (i, _) in hero_webp.iter().enumerate() {
        let name = format!("hero-{}.webp", i + 1);
        upserts.push((
            format!("public/img/announcements/{slug}/{name}"),
            img_dir.join(&name),
        ));
        new_img_names.push(name);
    }
    for i in 0..payload.inline_files.len() {
        let name = format!("inline-{}.webp", i + 1);
        upserts.push((
            format!("public/img/announcements/{slug}/{name}"),
            img_dir.join(&name),
        ));
        new_img_names.push(name);
    }
    for name in &restored_inline {
        upserts.push((
            format!("public/img/announcements/{slug}/{name}"),
            img_dir.join(name),
        ));
        new_img_names.push(name.clone());
    }
    let deletions: Vec<String> = existing_img_files
        .iter()
        .filter(|p| {
            let base = p.rsplit('/').next().unwrap_or(p);
            !new_img_names.iter().any(|n| n == base)
        })
        .cloned()
        .collect();
    // Archive the editor draft folder into posts/<slug>/.
    if let Some(did) = payload
        .draft_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let from = paths.drafts_dir.join(slugify(did));
        if from.is_dir() {
            let to = paths.posts_dir.join(&slug);
            let moved = (|| -> std::io::Result<()> {
                std::fs::create_dir_all(&paths.posts_dir)?;
                if to.exists() {
                    std::fs::remove_dir_all(&to)?;
                }
                std::fs::rename(&from, &to)
            })();
            if let Err(e) = moved {
                warnings.push(format!(
                    "Published, but the draft folder could not be moved to posts/: {e}"
                ));
            }
        }
    }

    let (committed, pushed) = if site_repo.join(".git").exists() {
        commit_changes(
            paths,
            &site_repo,
            &format!("Journal: {}", meta.title),
            &upserts,
            &deletions,
            &mut warnings,
        )
    } else {
        warnings.push(format!(
            "No git repo found at {} — post file written but not committed.",
            site_repo.display()
        ));
        (false, false)
    };

    Ok(PublishResult {
        slug,
        meta,
        x_text,
        committed,
        pushed,
        warnings,
    })
}

#[tauri::command]
async fn publish_post(
    state: tauri::State<'_, AppState>,
    payload: PublishPayload,
) -> Result<PublishResult, String> {
    let paths = state.paths.clone();
    tauri::async_runtime::spawn_blocking(move || publish_impl(&paths, payload))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn delete_post_cmd(
    state: tauri::State<'_, AppState>,
    slug: String,
) -> Result<serde_json::Value, String> {
    let paths = &state.paths;
    let settings = load_settings(paths);
    let site_repo = resolve_site_repo(paths, &settings);
    let mut warnings = Vec::new();

    let md_file = site_repo
        .join("src/content/announcements")
        .join(format!("{slug}.md"));
    if md_file.exists() {
        std::fs::remove_file(&md_file).map_err(|e| e.to_string())?;
    }
    let img_dir = site_repo.join("public/img/announcements").join(&slug);
    let mut deletions: Vec<String> = vec![format!("src/content/announcements/{slug}.md")];
    if img_dir.exists() {
        collect_files_recursive(
            &img_dir,
            &format!("public/img/announcements/{slug}"),
            &mut deletions,
        );
        std::fs::remove_dir_all(&img_dir).map_err(|e| e.to_string())?;
    }
    let removed_local = delete_post_local(paths, &slug);

    let (committed, pushed) = if site_repo.join(".git").exists() {
        commit_changes(
            paths,
            &site_repo,
            &format!("Journal: remove {slug}"),
            &[],
            &deletions,
            &mut warnings,
        )
    } else {
        (false, false)
    };

    // Note: temp/<slug>/ originals are intentionally kept (they are
    // also the X/YouTube upload copies). Nothing is touched on X/YouTube.
    Ok(serde_json::json!({
        "slug": slug,
        "removedLocal": removed_local,
        "committed": committed,
        "pushed": pushed,
        "warnings": warnings,
    }))
}

fn open_with_system(target: &str) {
    #[cfg(target_os = "windows")]
    {
        // Folders go to Explorer directly; URLs go through `start`.
        if std::path::Path::new(target).is_dir() {
            let _ = Command::new("explorer.exe").arg(target).spawn();
        } else {
            // rundll32 avoids cmd.exe splitting the URL on '&'
            // (OAuth URLs have many query parameters).
            if Command::new("rundll32")
                .args(["url.dll,FileProtocolHandler", target])
                .spawn()
                .is_err()
            {
                let _ = Command::new("cmd")
                    .args(["/C", "start", "", target])
                    .spawn();
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(target).spawn();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(target).spawn();
    }
}

#[tauri::command]
fn open_url(_state: tauri::State<'_, AppState>, url: String) -> Result<(), String> {
    open_with_system(&url);
    Ok(())
}

#[tauri::command]
fn open_folder(_state: tauri::State<'_, AppState>, path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err(format!("Folder not found: {path}"));
    }
    open_with_system(&path_str(&p));
    Ok(())
}

#[tauri::command]
fn copy_text(_state: tauri::State<'_, AppState>, text: String) -> Result<(), String> {
    use arboard::Clipboard;
    let mut clip = Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    clip.set_text(text)
        .map_err(|e| format!("Could not copy to clipboard: {e}"))
}

/// Resolve a YouTube URL/ID to its canonical video ID + title (via
/// YouTube's public oEmbed endpoint — no API key needed). Title is
/// "" when offline/unavailable; the ID always resolves locally.
#[tauri::command]
async fn youtube_resolve(url: String) -> Result<serde_json::Value, String> {
    let id = youtube_id_from_url(&url).ok_or_else(|| {
        "That doesn't look like a YouTube link. Paste a watch, youtu.be, Shorts or embed URL (or the 11-character video ID)."
            .to_string()
    })?;
    let watch = format!("https://www.youtube.com/watch?v={id}");
    let endpoint = format!(
        "https://www.youtube.com/oembed?url={}&format=json",
        url_encode(&watch)
    );
    let title = tauri::async_runtime::spawn_blocking(move || {
        let client = reqwest::blocking::Client::builder()
            .user_agent("Blogster")
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .ok()?;
        let resp = client.get(&endpoint).send().ok()?;
        let json: serde_json::Value = resp.json().ok()?;
        json.get("title")?.as_str().map(|s| s.to_string())
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_default();
    Ok(serde_json::json!({ "id": id, "title": title, "url": watch }))
}

/// X handoff for a freshly published post: clipboard + compose tab +
/// Explorer on temp/<slug>/ (originals ready to drag onto the post).
#[tauri::command]
fn prepare_x_handoff(
    state: tauri::State<'_, AppState>,
    slug: String,
) -> Result<serde_json::Value, String> {
    let meta = load_post_meta(&state.paths, &slug).ok_or("Post not found.")?;
    use arboard::Clipboard;
    let mut copied = true;
    if let Ok(mut clip) = Clipboard::new() {
        copied = clip.set_text(meta.x_text.clone()).is_ok();
    }
    open_with_system(&x_intent_url(&meta.x_text));
    let folder = state.paths.temp_post_dir(&slug);
    let _ = std::fs::create_dir_all(&folder);
    open_with_system(&path_str(&folder));
    Ok(serde_json::json!({ "copied": copied, "folder": path_str(&folder) }))
}

// ------------------------------------------------------------------- video

fn probe_duration(paths: &PortablePaths, audio: &Path) -> Option<f64> {
    let ffmpeg = tool_path(paths, "ffmpeg");
    let out = run_output(&ffmpeg, &["-i".into(), path_str(audio)], None).ok()?;
    parse_duration_seconds(&combined(&out))
}

fn run_tts(
    paths: &PortablePaths,
    settings: &Settings,
    script_path: &Path,
    audio_out: &Path,
) -> Result<PathBuf, String> {
    let script = std::fs::read_to_string(script_path).unwrap_or_default();
    let provider = settings.tts_provider.to_lowercase();
    let mut errors: Vec<String> = Vec::new();

    let try_piper = |errors: &mut Vec<String>| -> Option<PathBuf> {
        let piper_bin = if !settings.piper_path.trim().is_empty() {
            PathBuf::from(settings.piper_path.trim())
        } else {
            // Prefer the original zip layout (exe + DLLs together in
            // bin/piper/piper/), then the flattened layout — the DLLs
            // must sit beside the exe or Windows refuses to start it.
            let nested = paths.bin_dir.join("piper").join("piper").join("piper.exe");
            let nested_unix = paths.bin_dir.join("piper").join("piper").join("piper");
            if nested.is_file() {
                nested
            } else if nested_unix.is_file() {
                nested_unix
            } else {
                paths
                    .tool_path("piper")
                    .unwrap_or_else(|| paths.bin_dir.join("piper").join("piper"))
            }
        };
        if !piper_bin.is_file() {
            errors.push("Piper TTS not found in bin/piper/ (see bin/README.md).".into());
            return None;
        }
        let voice = if !settings.tts_voice.trim().is_empty() {
            let v = PathBuf::from(settings.tts_voice.trim());
            if v.is_absolute() {
                v
            } else {
                paths.root.join(v)
            }
        } else {
            // First .onnx under bin/piper/voices/.
            let voices = paths.bin_dir.join("piper").join("voices");
            std::fs::read_dir(&voices)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().map(|x| x == "onnx").unwrap_or(false))
                .min()?
        };
        if !voice.is_file() {
            errors.push(format!("Piper voice not found: {}", voice.display()));
            return None;
        }
        let mut piper_cmd = Command::new(&piper_bin);
        no_window(&mut piper_cmd);
        // Piper resolves espeak-ng-data relative to its own folder;
        // run it from there so bundled layouts work regardless of CWD.
        if let Some(parent) = piper_bin.parent() {
            piper_cmd.current_dir(parent);
        }
        let mut child = match piper_cmd
            .args([
                "--model",
                &path_str(&voice),
                "--output_file",
                &path_str(audio_out),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                errors.push(format!("Piper failed to start: {e}"));
                return None;
            }
        };
        use std::io::Write;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(script.as_bytes());
        }
        // Poll with a deadline so a wedged piper can't hang generation.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                Ok(None) => {
                    let _ = child.kill();
                    errors.push("Piper timed out after 180s".into());
                    return None;
                }
                Err(e) => {
                    errors.push(format!("Piper error: {e}"));
                    return None;
                }
            }
        }
        match child.wait_with_output() {
            Ok(o) if o.status.success() && audio_out.exists() => Some(audio_out.to_path_buf()),
            Ok(o) => {
                errors.push(format!("Piper failed: {}", tail_text(&combined(&o), 500)));
                None
            }
            Err(e) => {
                errors.push(format!("Piper error: {e}"));
                None
            }
        }
    };

    let try_edge = |errors: &mut Vec<String>| -> Option<PathBuf> {
        let python = resolved_python(paths, settings);
        let out = run_output(
            &python,
            &[
                "-m".into(),
                "edge_tts".into(),
                "--voice".into(),
                settings.edge_voice.clone(),
                "--file".into(),
                path_str(script_path),
                "--write-media".into(),
                path_str(audio_out),
            ],
            None,
        );
        match out {
            Ok(o) if o.status.success() && audio_out.exists() => Some(audio_out.to_path_buf()),
            Ok(o) => {
                errors.push(format!(
                    "edge-tts failed (is it installed? `pip install edge-tts`): {}",
                    tail_text(&combined(&o), 400)
                ));
                None
            }
            Err(e) => {
                errors.push(format!("edge-tts could not run: {e}"));
                None
            }
        }
    };

    let result = match provider.as_str() {
        "piper" => try_piper(&mut errors),
        "edge" => try_edge(&mut errors),
        _ => try_piper(&mut errors).or_else(|| try_edge(&mut errors)),
    };
    result.ok_or_else(|| format!("No TTS voice could be generated:\n{}", errors.join("\n")))
}

fn generate_video_impl(paths: &PortablePaths, slug: &str) -> Result<(), String> {
    let mut meta = load_post_meta(paths, slug).ok_or("Post not found.")?;
    let settings = load_settings(paths);
    let temp_dir = paths.temp_post_dir(slug);
    std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;

    meta.video_status = "pending".into();
    let _ = save_post_local(
        paths,
        &meta,
        &load_post_body(paths, slug).unwrap_or_default(),
    );

    let run = || -> Result<PathBuf, String> {
        // Script + TTS.
        let script = script_for_video(&meta.description);
        let script_path = temp_dir.join("script.txt");
        std::fs::write(&script_path, &script).map_err(|e| e.to_string())?;
        let audio_path = temp_dir.join("voice.wav");
        let audio = run_tts(paths, &settings, &script_path, &audio_path)?;
        let duration = probe_duration(paths, &audio)
            .unwrap_or_else(|| script.split_whitespace().count() as f64 * 0.38);

        // Timings + ASS karaoke subtitles.
        let sentence_texts = split_sentences(&script);
        let sentences = estimate_timings(&sentence_texts, duration);
        let ass_path = temp_dir.join("subs.ass");
        std::fs::write(&ass_path, build_ass(&sentences)).map_err(|e| e.to_string())?;

        // Heroes: originals staged in temp/<slug>/hero-*.
        let mut heroes: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&temp_dir) {
            for e in entries.flatten() {
                let p = e.path();
                let name = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                if name.starts_with("hero-") && p.is_file() {
                    heroes.push(p);
                }
            }
        }
        heroes.sort();

        // No hero images: synthesize a vivid gradient backdrop frame
        // (the renderer's blur-drift/zoom keeps it moving) instead of
        // a flat dark color.
        if heroes.is_empty() {
            let bg = temp_dir.join("bg-gradient.png");
            let ffmpeg_bin = tool_path(paths, "ffmpeg");
            let seed = slug
                .bytes()
                .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
            let palettes: [[&str; 4]; 4] = [
                ["0x1a1033", "0x0b2a4a", "0x3d0c4e", "0x07332f"],
                ["0x2b1055", "0x7597de", "0xff3cac", "0x2a1a5e"],
                ["0x0f2027", "0x203a43", "0x2c5364", "0x0b486b"],
                ["0x141e30", "0x243b55", "0x1d3557", "0x457b9d"],
            ];
            let pal = palettes[(seed as usize) % palettes.len()];
            let grat = format!(
                "gradients=s=1080x1920:r=1:d=1:c0={}:c1={}:c2={}:c3={}:nb_colors=4",
                pal[0], pal[1], pal[2], pal[3]
            );
            let _ = run_output(
                &ffmpeg_bin,
                &[
                    "-y".into(),
                    "-f".into(),
                    "lavfi".into(),
                    "-i".into(),
                    grat,
                    "-frames:v".into(),
                    "1".into(),
                    path_str(&bg),
                ],
                None,
            );
            if bg.is_file() {
                heroes.push(bg);
            }
        }

        // Mascot poses (one per sentence, cycling).
        let mut poses: Vec<(String, f64, f64)> = Vec::new();
        if settings.mascot_enabled {
            let mascot_dir = paths.assets_dir.join("mascot");
            let mut pngs: Vec<PathBuf> = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&mascot_dir) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.extension()
                        .map(|x| x.eq_ignore_ascii_case("png"))
                        .unwrap_or(false)
                    {
                        pngs.push(p);
                    }
                }
            }
            pngs.sort();
            if !pngs.is_empty() {
                for (i, s) in sentences.iter().enumerate() {
                    poses.push((path_str(&pngs[i % pngs.len()]), s.start, s.end));
                }
            }
        }

        let output = temp_dir.join("short.mp4");
        let ffmpeg = tool_path(paths, "ffmpeg");
        let params = VideoBuildParams {
            hero_paths: heroes.iter().map(|p| path_str(p)).collect(),
            audio_path: path_str(&audio),
            // Relative name + cwd=temp_dir below: avoids all
            // filtergraph path-escaping pain (colons, quotes, spaces
            // in the portable root path).
            ass_path: "subs.ass".to_string(),
            mascot_poses: poses,
            sentences,
            total_duration: duration,
            output_path: path_str(&output),
        };
        let out = run_output_timeout(&ffmpeg, &build_ffmpeg_args(&params), Some(&temp_dir), 900)?;
        if !out.status.success() || !output.exists() {
            return Err(format!(
                "ffmpeg render failed:\n{}",
                tail_text(&combined(&out), 1200)
            ));
        }
        Ok(output)
    };

    match run() {
        Ok(output) => {
            meta.video_status = "done".into();
            meta.video_path = Some(path_str(&output));
            meta.video_error = None;
            let blog_url = format!(
                "{}/announcements/{}/",
                settings.site_url.trim_end_matches('/'),
                slug
            );
            meta.video_description = Some(youtube_description(&meta.x_text, &blog_url));
            save_post_local(
                paths,
                &meta,
                &load_post_body(paths, slug).unwrap_or_default(),
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        }
        Err(e) => {
            meta.video_status = "failed".into();
            meta.video_error = Some(tail_text(&e, 1500));
            let _ = save_post_local(
                paths,
                &meta,
                &load_post_body(paths, slug).unwrap_or_default(),
            );
            Err(e)
        }
    }
}

/// Starts Short generation on a background thread; poll
/// `list_posts_cmd` for `video_status` changes.
#[tauri::command]
fn generate_video_start(state: tauri::State<'_, AppState>, slug: String) -> Result<(), String> {
    let paths = state.paths.clone();
    if let Some(existing) = load_post_meta(&paths, &slug) {
        if existing.video_status == "pending" {
            return Err("A video is already being generated for this post.".into());
        }
    }
    std::thread::spawn(move || {
        // Never leave status stuck at "pending": even a panic must land
        // as "failed" with a message the UI can show.
        let paths2 = paths.clone();
        let slug2 = slug.clone();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            generate_video_impl(&paths2, &slug2)
        }));
        if res.is_err() {
            if let Some(mut meta) = load_post_meta(&paths, &slug) {
                meta.video_status = "failed".into();
                meta.video_error =
                    Some("Video generation crashed internally. Reopening the post and retrying usually works; if it persists, report the post title.".into());
                let _ = save_post_local(
                    &paths,
                    &meta,
                    &load_post_body(&paths, &slug).unwrap_or_default(),
                );
            }
        }
    });
    Ok(())
}

#[tauri::command]
async fn youtube_connect(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let paths = state.paths.clone();
    tauri::async_runtime::spawn_blocking(move || youtube::connect_youtube(&paths))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn youtube_disconnect(state: tauri::State<'_, AppState>) -> Result<(), String> {
    youtube::disconnect_youtube(&state.paths)
}

/// Starts the YouTube upload on a background thread; poll
/// `list_posts_cmd` for status/progress changes.
#[tauri::command]
fn youtube_upload_start(state: tauri::State<'_, AppState>, slug: String) -> Result<(), String> {
    let paths = state.paths.clone();
    match load_post_meta(&paths, &slug) {
        Some(m) if m.video_status == "uploading" => {
            return Err("An upload is already in progress for this post.".into());
        }
        Some(m) if m.video_status == "pending" => {
            return Err("The video is still rendering — wait for it to finish first.".into());
        }
        Some(_) => {}
        None => return Err("Post not found.".into()),
    }
    std::thread::spawn(move || {
        if let Err(e) = youtube::upload_video(&paths, &slug) {
            if let Some(mut meta) = load_post_meta(&paths, &slug) {
                if meta.video_status != "failed" {
                    meta.video_status = "failed".into();
                    meta.video_error = Some(format!("Upload: {e}"));
                    let body = load_post_body(&paths, &slug).unwrap_or_default();
                    let _ = save_post_local(&paths, &meta, &body);
                }
            }
        }
    });
    Ok(())
}

fn main() {
    let exe = std::env::current_exe().expect("current exe path");
    let paths = PortablePaths::from_exe(&exe);
    let _ = paths.ensure_dirs();

    // Keep WebView2's user-data folder portable (beside the exe).
    let webview_dir = paths.data_dir.join("webview2");
    let _ = std::fs::create_dir_all(&webview_dir);
    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", &webview_dir);
    let webview_arg = format!("--user-data-dir=\"{}\"", webview_dir.display());
    let paths_for_setup = paths.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            paths,
            gh_login: std::sync::Arc::new(std::sync::Mutex::new(GhLoginState::default())),
            transfer: std::sync::Arc::new(std::sync::Mutex::new(TransferState::default())),
        })
        .setup(move |app| {
            // (window creation below)
            let window = tauri::WebviewWindowBuilder::new(
                app.handle(),
                "main",
                tauri::WebviewUrl::default(),
            )
            .title("Blogster")
            .inner_size(1280.0, 800.0)
            .min_inner_size(1000.0, 640.0)
            .additional_browser_args(webview_arg.as_str())
            .build()?;
            let _ = window;
            let _ = &paths_for_setup;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            gh_login,
            gh_login_poll,
            load_settings_cmd,
            save_settings_cmd,
            list_posts_cmd,
            load_post_cmd,
            stage_file,
            draft_id_for_title,
            list_drafts,
            load_draft,
            save_draft,
            delete_draft,
            rename_draft,
            transfer_scan,
            transfer_copy,
            transfer_poll,
            read_image_data_url,
            publish_post,
            delete_post_cmd,
            open_url,
            open_folder,
            copy_text,
            prepare_x_handoff,
            youtube_resolve,
            generate_video_start,
            youtube_connect,
            youtube_disconnect,
            youtube_upload_start,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Blogster");
}
