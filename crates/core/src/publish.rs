//! Publishing pipeline helpers: image→WebP conversion arguments,
//! X intent URLs, git command construction, date handling, and
//! ffmpeg duration probing. All pure/argument-building so they can
//! be unit-tested without spawning processes.

/// Max width (px) for website WebP images (aspect preserved).
pub const WEBP_MAX_WIDTH: u32 = 1600;
pub const WEBP_QUALITY: u32 = 82;

/// ffmpeg arguments converting one image to WebP, preserving aspect
/// ratio and never upscaling beyond `max_width`.
pub fn webp_convert_args(input: &str, output: &str, max_width: u32, quality: u32) -> Vec<String> {
    vec![
        "-y".into(),
        "-i".into(),
        input.into(),
        "-vf".into(),
        format!("scale='min({max_width},iw)':-2"),
        "-c:v".into(),
        "libwebp".into(),
        "-q:v".into(),
        quality.to_string(),
        output.into(),
    ]
}

/// Percent-encode for a query value (RFC 3986 unreserved kept).
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// X compose intent URL with the post text prefilled.
pub fn x_intent_url(x_text: &str) -> String {
    format!("https://x.com/intent/tweet?text={}", url_encode(x_text))
}

/// Safe file stem for a staged image: slug-ish, no directories.
pub fn safe_image_stem(filename: &str) -> String {
    let base = filename
        .rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(filename);
    let stem = base.rsplit_once('.').map(|(s, _)| s).unwrap_or(base);
    crate::validate::slugify(stem)
}

/// Extension (lowercase, no dot) of a filename, for output naming.
pub fn file_extension(filename: &str) -> String {
    filename
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default()
}

/// Parse `owner/repo` from a GitHub remote URL (HTTPS or SSH forms).
pub fn parse_github_remote_url(url: &str) -> Option<(String, String)> {
    let u = url.trim();
    let rest = u
        .strip_prefix("https://github.com/")
        .or_else(|| u.strip_prefix("http://github.com/"))
        .or_else(|| u.strip_prefix("git@github.com:"))
        .or_else(|| u.strip_prefix("ssh://git@github.com/"))?;
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let (owner, repo) = rest.split_once('/')?;
    if owner.is_empty() || repo.is_empty() || repo.contains('/') {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

/// Extract the `origin` remote URL from `.git/config` text.
pub fn parse_github_remote_from_config(config_text: &str) -> Option<(String, String)> {
    let mut in_origin = false;
    for line in config_text.lines() {
        let t = line.trim();
        if t.starts_with("[remote ") {
            in_origin = t.contains("\"origin\"");
            continue;
        }
        if t.starts_with('[') {
            in_origin = false;
            continue;
        }
        if in_origin {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim() == "url" {
                    return parse_github_remote_url(v.trim());
                }
            }
        }
    }
    None
}

/// Current branch name from `.git/HEAD` content ("ref: refs/heads/main").
pub fn parse_head_branch(head_text: &str) -> String {
    let t = head_text.trim();
    if let Some(rest) = t.strip_prefix("ref: refs/heads/") {
        rest.trim().to_string()
    } else {
        "main".to_string()
    }
}

/// JSON body for POST /git/blobs (base64 content, works for text too).
pub fn blob_payload(content: &[u8]) -> serde_json::Value {
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    serde_json::json!({
        "content": B64.encode(content),
        "encoding": "base64",
    })
}

/// JSON body for POST /git/trees. `entries` are (path, sha) where a
/// `None` sha deletes the path from the tree.
pub fn tree_payload(base_tree: &str, entries: &[(String, Option<String>)]) -> serde_json::Value {
    let tree: Vec<serde_json::Value> = entries
        .iter()
        .map(|(path, sha)| match sha {
            Some(s) => serde_json::json!({
                "path": path, "mode": "100644", "type": "blob", "sha": s,
            }),
            None => serde_json::json!({
                "path": path, "mode": "100644", "type": "blob", "sha": serde_json::Value::Null,
            }),
        })
        .collect();
    serde_json::json!({ "base_tree": base_tree, "tree": tree })
}

/// git arguments (kept for tooling/tests; publishing uses the API).
pub fn git_add_args() -> Vec<String> {
    vec!["add".into(), "-A".into()]
}

pub fn git_commit_args(message: &str) -> Vec<String> {
    vec!["commit".into(), "-m".into(), message.into()]
}

pub fn git_push_args() -> Vec<String> {
    vec!["push".into(), "origin".into(), "HEAD".into()]
}

pub fn git_status_porcelain_args() -> Vec<String> {
    vec!["status".into(), "--porcelain".into()]
}

/// Parse `Duration: HH:MM:SS.xx` from ffmpeg/ffprobe stderr output.
pub fn parse_duration_seconds(stderr: &str) -> Option<f64> {
    let marker = "Duration:";
    let start = stderr.find(marker)? + marker.len();
    let rest = stderr[start..].trim_start();
    let token_owned: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ':' || *c == '.')
        .collect();
    let token = token_owned.as_str();
    let (hms, _frac) = token.split_once('.')?;
    let mut parts = hms.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    let frac: f64 = token
        .split_once('.')
        .map(|(_, f)| f.parse::<f64>().unwrap_or(0.0))
        .unwrap_or(0.0);
    let mut extra = 0.0;
    if frac > 0.0 {
        let digits = token.split_once('.').map(|(_, f)| f.len()).unwrap_or(0);
        extra = frac / 10f64.powi(digits as i32);
    }
    Some(h * 3600.0 + m * 60.0 + s + extra)
}

/// Civil date (YYYY-MM-DD) from days since the Unix epoch (UTC).
pub fn ymd_from_days(days: i64) -> String {
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Today's date in UTC as YYYY-MM-DD.
pub fn today_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    ymd_from_days(secs.div_euclid(86_400))
}

/// HTML-escape for attribute/text contexts in generated embed markup.
fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The click-to-play facade block written into the site Markdown for
/// one YouTube embed. Only the video ID travels; the thumbnail loads
/// from YouTube's CDN and the player only on click (handled by the
/// site's embed script).
pub fn youtube_embed_html(video_id: &str, title: &str) -> String {
    let title = if title.trim().is_empty() {
        "YouTube video"
    } else {
        title.trim()
    };
    let t = html_escape(title);
    format!(
        "<div class=\"yt-embed\" data-video-id=\"{id}\">\n  <button type=\"button\" class=\"yt-embed__facade\" data-yt-play data-video-id=\"{id}\" data-video-title=\"{t}\" aria-label=\"Play video: {t}\">\n    <img src=\"https://i.ytimg.com/vi/{id}/hqdefault.jpg\" alt=\"\" loading=\"lazy\" />\n    <span class=\"yt-embed__play\" aria-hidden=\"true\"><svg width=\"20\" height=\"20\" viewBox=\"0 0 24 24\" fill=\"#fff\" aria-hidden=\"true\"><path d=\"M8 5v14l11-7z\"/></svg></span>\n    <span class=\"yt-embed__title\">{t}</span>\n  </button>\n</div>",
        id = video_id,
        t = t
    )
}

/// Expand Blogster-side `{{youtube:VIDEO_ID}}` tokens (which must sit
/// on their own line) into embed HTML for the site copy of the post.
/// The local copy keeps the tokens so the editor can render them as
/// chips again. Unfinished tokens are an error, mirroring the
/// inline-image marker check. `titles` maps video ID -> title.
pub fn expand_youtube_tokens(
    body: &str,
    titles: &std::collections::HashMap<String, String>,
) -> Result<String, String> {
    let mut out: Vec<String> = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("{{youtube:") {
            let inner = trimmed
                .strip_prefix("{{youtube:")
                .and_then(|s| s.strip_suffix("}}"));
            match inner {
                Some(id) if crate::validate::is_valid_youtube_id(id.trim()) => {
                    let id = id.trim();
                    let title = titles.get(id).map(|s| s.as_str()).unwrap_or("");
                    out.push(youtube_embed_html(id, title));
                }
                _ => {
                    return Err(
                        "A YouTube tag in the text is unfinished or invalid. Paste a full \
                         YouTube link into the tag and press Enter, or remove the tag."
                            .into(),
                    );
                }
            }
        } else if trimmed.contains("{{youtube:") {
            return Err(
                "YouTube tags must sit on their own line in the article body.".into(),
            );
        } else {
            out.push(line.to_string());
        }
    }
    let mut joined = out.join("\n");
    if body.ends_with('\n') {
        joined.push('\n');
    }
    Ok(joined)
}

/// File names of site images already referenced in a post body, e.g.
/// `inline-1.webp` from `/img/announcements/<slug>/inline-1.webp`.
/// Used on edit-publish so pre-existing inline images survive even
/// when the editor did not re-register them as new uploads.
pub fn referenced_site_images(body: &str, slug: &str) -> Vec<String> {
    let needle = format!("/img/announcements/{slug}/");
    let mut out: Vec<String> = Vec::new();
    let mut rest = body;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        let name: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
            .collect();
        if name.contains('.') && !out.contains(&name) {
            out.push(name);
        }
        rest = &rest[pos + needle.len()..];
    }
    out
}

fn normalize_pathseps(s: &str) -> String {
    s.replace('\\', "/").trim_end_matches('/').to_string()
}

/// True when either path equals the other or contains it (separator
/// and case-insensitive, for Windows-style paths). Used to make sure
/// a data-transfer source/destination pair can never overlap.
pub fn paths_overlap(a: &str, b: &str) -> bool {
    let a = normalize_pathseps(a).to_lowercase();
    let b = normalize_pathseps(b).to_lowercase();
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"))
}

/// Rewrite an absolute path rooted at `old_root` onto `new_root`
/// (prefix boundary must be a separator). Non-matching paths are
/// returned unchanged. Case-insensitive prefix match (Windows), but
/// the returned suffix keeps its original casing.
pub fn rewrite_root_prefix(path: &str, old_root: &str, new_root: &str) -> String {
    let old = old_root.trim_end_matches(['\\', '/']);
    if old.is_empty() || path.len() < old.len() {
        return path.to_string();
    }
    if !path[..old.len()].eq_ignore_ascii_case(old) {
        return path.to_string();
    }
    let rest = &path[old.len()..];
    if rest.is_empty() {
        return new_root.to_string();
    }
    if rest.starts_with('\\') || rest.starts_with('/') {
        format!("{}{rest}", new_root.trim_end_matches(['\\', '/']))
    } else {
        path.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webp_args_preserve_aspect_and_cap_width() {
        let args = webp_convert_args("in.png", "out.webp", WEBP_MAX_WIDTH, WEBP_QUALITY);
        assert!(args.contains(&"scale='min(1600,iw)':-2".to_string()));
        assert!(args.contains(&"libwebp".to_string()));
        assert_eq!(args.last().unwrap(), "out.webp");
    }

    #[test]
    fn intent_url_encodes_text() {
        let u = x_intent_url("Hello world\n#rust #tauri");
        assert_eq!(
            u,
            "https://x.com/intent/tweet?text=Hello%20world%0A%23rust%20%23tauri"
        );
    }

    #[test]
    fn safe_stems_and_exts() {
        assert_eq!(
            safe_image_stem("C:\\pics\\My Hero Shot.PNG"),
            "my-hero-shot"
        );
        assert_eq!(file_extension("a/b/Photo.JPEG"), "jpeg");
    }

    #[test]
    fn git_args_shapes() {
        assert_eq!(git_add_args(), vec!["add", "-A"]);
        assert_eq!(git_commit_args("Journal: Hi")[2], "Journal: Hi");
        assert_eq!(git_push_args(), vec!["push", "origin", "HEAD"]);
    }

    #[test]
    fn duration_parsing() {
        let s = "  Duration: 00:01:23.45, start: 0.000000, bitrate: 128 kb/s";
        let d = parse_duration_seconds(s).unwrap();
        assert!((d - 83.45).abs() < 0.001);
        assert_eq!(parse_duration_seconds("no duration here"), None);
    }

    #[test]
    fn github_remote_parsing() {
        assert_eq!(
            parse_github_remote_url("https://github.com/JuggyBob/juggybob.github.io.git"),
            Some(("JuggyBob".into(), "juggybob.github.io".into()))
        );
        assert_eq!(
            parse_github_remote_url("git@github.com:JuggyBob/blogster.git"),
            Some(("JuggyBob".into(), "blogster".into()))
        );
        assert_eq!(parse_github_remote_url("https://example.com/a/b"), None);
        let cfg = "[remote \"origin\"]\n\turl = https://github.com/JuggyBob/juggybob.github.io.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n";
        assert_eq!(
            parse_github_remote_from_config(cfg),
            Some(("JuggyBob".into(), "juggybob.github.io".into()))
        );
        assert_eq!(parse_head_branch("ref: refs/heads/main\n"), "main");
        assert_eq!(parse_head_branch("ref: refs/heads/dev-x"), "dev-x");
    }

    #[test]
    fn blob_and_tree_payloads() {
        let b = blob_payload(b"hello");
        assert_eq!(b["content"], "aGVsbG8=");
        assert_eq!(b["encoding"], "base64");
        let t = tree_payload(
            "abc123",
            &[
                ("src/x.md".into(), Some("deadbeef".into())),
                ("old.webp".into(), None),
            ],
        );
        assert_eq!(t["base_tree"], "abc123");
        assert_eq!(t["tree"][0]["sha"], "deadbeef");
        assert!(t["tree"][1]["sha"].is_null());
    }

    #[test]
    fn youtube_token_expansion() {
        let mut titles = std::collections::HashMap::new();
        titles.insert("dQw4w9WgXcQ".to_string(), "A \"great\" video".to_string());
        let body = "Intro.\n\n{{youtube:dQw4w9WgXcQ}}\n\nOutro.\n";
        let out = expand_youtube_tokens(body, &titles).unwrap();
        assert!(out.contains("data-video-id=\"dQw4w9WgXcQ\""));
        assert!(out.contains("A &quot;great&quot; video"));
        assert!(out.contains("i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"));
        assert!(out.starts_with("Intro.\n\n<div class=\"yt-embed\""));
        assert!(out.ends_with("Outro.\n"));
        // Unfinished/invalid tokens error out.
        assert!(expand_youtube_tokens("{{youtube:}}", &titles).is_err());
        assert!(expand_youtube_tokens("{{youtube:short}}", &titles).is_err());
        assert!(expand_youtube_tokens("text {{youtube:dQw4w9WgXcQ}} more", &titles).is_err());
        // Untitled videos fall back gracefully.
        let out2 = expand_youtube_tokens("{{youtube:aqz-KE-bpKQ}}", &titles).unwrap();
        assert!(out2.contains("YouTube video"));
    }

    #[test]
    fn referenced_site_images_parsing() {
        let body = "a ![x](/img/announcements/my-post/inline-1.webp) b \
                    ![y](/img/announcements/my-post/hero-2.webp) \
                    dup /img/announcements/my-post/inline-1.webp \
                    other /img/announcements/other-post/inline-9.webp";
        assert_eq!(
            referenced_site_images(body, "my-post"),
            vec!["inline-1.webp".to_string(), "hero-2.webp".to_string()]
        );
        assert!(referenced_site_images("no images here", "my-post").is_empty());
    }

    #[test]
    fn transfer_path_helpers() {
        assert!(paths_overlap(r"C:\Blogster", r"c:\blogster"));
        assert!(paths_overlap(r"C:\Blogster\old", r"C:\Blogster"));
        assert!(paths_overlap("C:/Blogster", r"C:\Blogster\new"));
        assert!(!paths_overlap(r"C:\Blogster\old", r"C:\Blogster\new"));
        assert!(!paths_overlap(r"C:\Blogster2", r"C:\Blogster"));

        assert_eq!(
            rewrite_root_prefix(r"C:\old\site-repo", r"C:\old", r"D:\new"),
            r"D:\new\site-repo"
        );
        assert_eq!(
            rewrite_root_prefix(r"c:\OLD\site-repo", r"C:\old", r"D:\new"),
            r"D:\new\site-repo"
        );
        assert_eq!(
            rewrite_root_prefix(r"C:\other\thing", r"C:\old", r"D:\new"),
            r"C:\other\thing"
        );
        assert_eq!(
            rewrite_root_prefix(r"C:\oldSalt\file", r"C:\old", r"D:\new"),
            r"C:\oldSalt\file"
        );
        assert_eq!(rewrite_root_prefix("python", r"C:\old", r"D:\new"), "python");
    }

    #[test]
    fn civil_dates() {
        assert_eq!(ymd_from_days(0), "1970-01-01");
        assert_eq!(ymd_from_days(20816), "2026-12-29");
        assert_eq!(ymd_from_days(20818), "2026-12-31");
        assert_eq!(ymd_from_days(19782), "2024-02-29");
    }
}
