//! Validation: slugs, X-post weighted length (280), frontmatter.
//!
//! The X text for a post is exactly:
//!   <description>\n<hashtags joined by single spaces>\n<optional link>
//! X weighted counting: URLs count as 23, most characters count 1,
//! wide (CJK etc.) characters count 2. We implement that counting
//! here so the editor counter and the publish guard agree.

use serde::{Deserialize, Serialize};

/// URL length charged by X's weighted counter (t.co wrapping).
pub const X_URL_WEIGHT: usize = 23;
pub const X_MAX: usize = 280;

/// Turn a title into a URL slug: lowercase, ASCII-fold-ish, dash-joined.
pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true; // suppress leading dash
    for ch in title.chars() {
        let mapped: Option<char> = match ch {
            'a'..='z' | '0'..='9' => Some(ch),
            'A'..='Z' => Some(ch.to_ascii_lowercase()),
            'à'..='å' | 'À'..='Å' => Some('a'),
            'è'..='ë' | 'È'..='Ë' => Some('e'),
            'ì'..='ï' | 'Ì'..='Ï' => Some('i'),
            'ò'..='ö' | 'Ò'..='Ö' => Some('o'),
            'ù'..='ü' | 'Ù'..='Ü' => Some('u'),
            'ý' | 'ÿ' | 'Ý' => Some('y'),
            'ñ' | 'Ñ' => Some('n'),
            'ç' | 'Ç' => Some('c'),
            _ if ch.is_whitespace()
                || matches!(ch, '-' | '_' | '/' | '\\' | '.' | ',' | ':' | ';') =>
            {
                Some('-')
            }
            _ => None,
        };
        match mapped {
            Some(c) => {
                if c == '-' {
                    if !last_dash {
                        out.push(c);
                        last_dash = true;
                    }
                } else {
                    out.push(c);
                    last_dash = false;
                }
            }
            None => {}
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "post".to_string()
    } else {
        trimmed
    }
}

/// A YouTube video ID is exactly 11 chars of [A-Za-z0-9_-].
pub fn is_valid_youtube_id(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Extract a video ID from a bare ID or any common YouTube URL form
/// (watch?v=, youtu.be/, /shorts/, /embed/, /live/, /v/).
pub fn youtube_id_from_url(input: &str) -> Option<String> {
    let u = input.trim();
    if is_valid_youtube_id(u) {
        return Some(u.to_string());
    }
    let take_id = |s: &str| -> Option<String> {
        let end = s
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(s.len());
        let cand = &s[..end];
        if is_valid_youtube_id(cand) {
            Some(cand.to_string())
        } else {
            None
        }
    };
    for marker in ["youtu.be/", "/shorts/", "/embed/", "/live/", "/v/"] {
        if let Some(pos) = u.find(marker) {
            if let Some(id) = take_id(&u[pos + marker.len()..]) {
                return Some(id);
            }
        }
    }
    if let Some(q) = u.find('?') {
        for pair in u[q + 1..].split('&') {
            if let Some(v) = pair.strip_prefix("v=") {
                if let Some(id) = take_id(v) {
                    return Some(id);
                }
            }
        }
    }
    None
}

fn char_weight(ch: char) -> usize {
    let cp = ch as u32;
    // Wide ranges (CJK, fullwidth, emoji-ish blocks) count double on X.
    let wide = matches!(cp,
        0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xA000..=0xAFFF | 0xAC00..=0xD7AF
        | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F9FF | 0x20000..=0x2FFFD | 0x30000..=0x3FFFD);
    if wide {
        2
    } else {
        1
    }
}

/// X-weighted length of a plain text segment (no URL special-casing).
pub fn weighted_len(text: &str) -> usize {
    text.chars().map(char_weight).sum()
}

/// Weighted length of the optional link segment: any non-empty link
/// counts as one wrapped URL (23), matching X's counter.
pub fn link_weight(link: &str) -> usize {
    if link.trim().is_empty() {
        0
    } else {
        X_URL_WEIGHT
    }
}

/// Normalize user-entered tags: trim, strip leading '#', drop empties,
/// dedupe (case-insensitive, keeping first spelling).
pub fn normalize_tags(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in raw {
        let t = tag.trim().trim_start_matches('#').trim();
        if t.is_empty() {
            continue;
        }
        if out.iter().any(|e| e.eq_ignore_ascii_case(t)) {
            continue;
        }
        out.push(t.to_string());
    }
    out
}

/// The hashtag line as it appears in the X post: `#one #two #three`.
pub fn hashtags_line(tags: &[String]) -> String {
    tags.iter()
        .map(|t| format!("#{t}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Compose the exact X post text (also used as the video description
/// base): description, hashtags, optional link — non-empty lines only,
/// each on its own line.
pub fn compose_x_text(description: &str, tags: &[String], link: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let desc = description.trim();
    if !desc.is_empty() {
        lines.push(desc.to_string());
    }
    let tags_line = hashtags_line(tags);
    if !tags_line.is_empty() {
        lines.push(tags_line);
    }
    let link = link.trim();
    if !link.is_empty() {
        lines.push(link.to_string());
    }
    lines.join("\n")
}

/// Total X-weighted length of the composed post. Newlines count 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XLength {
    pub description: usize,
    pub separator_after_description: usize,
    pub hashtags: usize,
    pub separator_after_tags: usize,
    pub link: usize,
    pub total: usize,
}

pub fn x_length(description: &str, tags: &[String], link: &str) -> XLength {
    let desc_w = weighted_len(description.trim());
    let tags_line = hashtags_line(tags);
    let tags_w = weighted_len(&tags_line);
    let link_w = link_weight(link);
    // Separators: one newline between each adjacent non-empty segment.
    let has_desc = desc_w > 0;
    let has_tags = tags_w > 0;
    let has_link = link_w > 0;
    let sep1 = if has_desc && has_tags { 1 } else { 0 };
    let sep2 = if (has_desc || has_tags) && has_link {
        1
    } else {
        0
    };
    let total = desc_w + sep1 + tags_w + sep2 + link_w;
    XLength {
        description: desc_w,
        separator_after_description: sep1,
        hashtags: tags_w,
        separator_after_tags: sep2,
        link: link_w,
        total,
    }
}

/// Literal (unweighted) length used by the website schema rule:
/// description + " " + hashtags — the site's own 280 rule.
pub fn site_schema_total(description: &str, tags: &[String]) -> usize {
    let tags_line = hashtags_line(tags);
    description.trim().chars().count()
        + if tags_line.is_empty() {
            0
        } else {
            1 + tags_line.chars().count()
        }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostDraft {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub link: String,
    pub body: String,
}

#[derive(Debug, Clone)]
pub enum ValidationError {
    EmptyTitle,
    EmptyDescription,
    EmptyBody,
    TooLong(XLength),
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValidationError::EmptyTitle => write!(f, "The post needs a title."),
            ValidationError::EmptyDescription => {
                write!(f, "The post needs a Quick Description (it becomes the X post).")
            }
            ValidationError::EmptyBody => write!(f, "The post body is empty."),
            ValidationError::TooLong(len) => write!(
                f,
                "X post is {} characters — over the 280 limit. Shorten the Quick Description or drop a tag/link.",
                len.total
            ),
        }
    }
}

pub fn validate_draft(draft: &PostDraft) -> Result<(), ValidationError> {
    if draft.title.trim().is_empty() {
        return Err(ValidationError::EmptyTitle);
    }
    if draft.description.trim().is_empty() {
        return Err(ValidationError::EmptyDescription);
    }
    if draft.body.trim().is_empty() {
        return Err(ValidationError::EmptyBody);
    }
    let len = x_length(&draft.description, &draft.tags, &draft.link);
    if len.total > X_MAX {
        return Err(ValidationError::TooLong(len));
    }
    Ok(())
}

fn yaml_quote(s: &str) -> String {
    // Double-quoted YAML string with escapes for the characters that matter.
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// One gallery entry in the site frontmatter: either a local image
/// (`src`) or a YouTube video (`youtube_id`, stored as a bare ID —
/// the player and thumbnail load from YouTube at view time).
#[derive(Debug, Clone, PartialEq)]
pub struct GalleryEntry {
    pub src: Option<String>,
    pub youtube_id: Option<String>,
    pub title: Option<String>,
    pub alt: String,
    pub caption: Option<String>,
}

/// Build the Markdown file written into the site repo
/// (`src/content/announcements/<slug>.md`).
pub fn build_frontmatter_markdown(
    title: &str,
    description: &str,
    pub_date: &str,
    tags: &[String],
    hero_image: Option<&str>,
    hero_alt: Option<&str>,
    gallery: &[GalleryEntry],
    body: &str,
) -> String {
    let mut fm = String::new();
    fm.push_str("---\n");
    fm.push_str(&format!("title: {}\n", yaml_quote(title.trim())));
    fm.push_str(&format!(
        "description: {}\n",
        yaml_quote(description.trim())
    ));
    fm.push_str(&format!("pubDate: {}\n", pub_date));
    if !tags.is_empty() {
        fm.push_str("tags:\n");
        for t in tags {
            fm.push_str(&format!("  - {}\n", yaml_quote(t)));
        }
    }
    if let Some(hero) = hero_image {
        fm.push_str(&format!("heroImage: {}\n", yaml_quote(hero)));
        if let Some(alt) = hero_alt {
            if !alt.is_empty() {
                fm.push_str(&format!("heroAlt: {}\n", yaml_quote(alt)));
            }
        }
    }
    if !gallery.is_empty() {
        fm.push_str("images:\n");
        for e in gallery {
            if let Some(id) = &e.youtube_id {
                fm.push_str(&format!("  - youtubeId: {}\n", yaml_quote(id)));
                if let Some(t) = &e.title {
                    if !t.is_empty() {
                        fm.push_str(&format!("    title: {}\n", yaml_quote(t)));
                    }
                }
            } else if let Some(src) = &e.src {
                fm.push_str(&format!("  - src: {}\n", yaml_quote(src)));
            }
            if !e.alt.is_empty() {
                fm.push_str(&format!("    alt: {}\n", yaml_quote(e.alt.trim())));
            }
            if let Some(cap) = &e.caption {
                fm.push_str(&format!("    caption: {}\n", yaml_quote(cap)));
            }
        }
    }
    fm.push_str("---\n\n");
    fm.push_str(body.trim());
    fm.push('\n');
    fm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugifies_titles() {
        assert_eq!(slugify("Hello, World! 2026"), "hello-world-2026");
        assert_eq!(slugify("  Déjà Vu -- Café  "), "deja-vu-cafe");
        assert_eq!(slugify("!!!"), "post");
        assert_eq!(slugify("C++ & Rust: A Love Story"), "c-rust-a-love-story");
    }

    #[test]
    fn x_text_format_and_count() {
        let tags = normalize_tags(&["#Rust".into(), "tauri".into(), "Rust".into(), "".into()]);
        assert_eq!(tags, vec!["Rust".to_string(), "tauri".to_string()]);
        let text = compose_x_text(
            "New post is live",
            &tags,
            "https://example.com/a/very/long/url/path",
        );
        assert_eq!(
            text,
            "New post is live\n#Rust #tauri\nhttps://example.com/a/very/long/url/path"
        );
        let len = x_length(
            "New post is live",
            &tags,
            "https://example.com/a/very/long/url/path",
        );
        // desc 16 + newline 1 + "#Rust #tauri" 12 + newline 1 + url-as-23
        assert_eq!(len.total, 16 + 1 + 12 + 1 + 23);
    }

    #[test]
    fn x_empty_segments_skip_separators() {
        let len = x_length("hello", &[], "https://x.co/abc");
        assert_eq!(len.total, 5 + 1 + 23);
        let len = x_length("", &[], "");
        assert_eq!(len.total, 0);
    }

    #[test]
    fn weighted_wide_chars_double() {
        assert_eq!(weighted_len("aé"), 2);
        assert_eq!(weighted_len("中"), 2);
        assert_eq!(weighted_len("ab"), 2);
    }

    #[test]
    fn validation_blocks_over_280() {
        let draft = PostDraft {
            title: "T".into(),
            description: "x".repeat(276),
            tags: vec!["rust".into()],
            link: String::new(),
            body: "body".into(),
        };
        // 276 + 1 + "#rust"(5) = 282 > 280
        assert!(matches!(
            validate_draft(&draft),
            Err(ValidationError::TooLong(_))
        ));
        let draft2 = PostDraft {
            description: "x".repeat(270),
            ..draft.clone()
        };
        assert!(validate_draft(&draft2).is_ok());
    }

    #[test]
    fn frontmatter_escapes_and_shapes() {
        let md = build_frontmatter_markdown(
            "A \"quoted\" title",
            "desc: with colon",
            "2026-12-31",
            &["rust".into(), "tauri".into()],
            Some("/img/announcements/x/hero-1.webp"),
            Some("alt text"),
            &[GalleryEntry {
                src: Some("/img/announcements/x/hero-2.webp".into()),
                youtube_id: None,
                title: None,
                alt: "second".into(),
                caption: Some("cap".into()),
            }],
            "# Hello\n\nBody.",
        );
        assert!(md.starts_with("---\ntitle: \"A \\\"quoted\\\" title\"\n"));
        assert!(md.contains("description: \"desc: with colon\"\n"));
        assert!(md.contains("pubDate: 2026-12-31\n"));
        assert!(md.contains("  - \"rust\"\n"));
        assert!(md.contains("heroImage: \"/img/announcements/x/hero-1.webp\"\n"));
        assert!(md.contains("caption: \"cap\"\n"));
        assert!(md.ends_with("# Hello\n\nBody.\n"));
    }

    #[test]
    fn youtube_id_parsing() {
        assert_eq!(youtube_id_from_url("dQw4w9WgXcQ").unwrap(), "dQw4w9WgXcQ");
        assert_eq!(
            youtube_id_from_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s").unwrap(),
            "dQw4w9WgXcQ"
        );
        assert_eq!(
            youtube_id_from_url("https://youtu.be/dQw4w9WgXcQ?si=xyz").unwrap(),
            "dQw4w9WgXcQ"
        );
        assert_eq!(
            youtube_id_from_url("https://www.youtube.com/shorts/dQw4w9WgXcQ").unwrap(),
            "dQw4w9WgXcQ"
        );
        assert_eq!(
            youtube_id_from_url("https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ").unwrap(),
            "dQw4w9WgXcQ"
        );
        assert!(youtube_id_from_url("https://vimeo.com/12345").is_none());
        assert!(youtube_id_from_url("not a url").is_none());
        assert!(youtube_id_from_url("short").is_none());
    }

    #[test]
    fn frontmatter_video_entry() {
        let md = build_frontmatter_markdown(
            "T",
            "d",
            "2026-12-31",
            &[],
            None,
            None,
            &[GalleryEntry {
                src: None,
                youtube_id: Some("dQw4w9WgXcQ".into()),
                title: Some("A \"video\"".into()),
                alt: String::new(),
                caption: Some("watch".into()),
            }],
            "body",
        );
        assert!(md.contains("  - youtubeId: \"dQw4w9WgXcQ\"\n"));
        assert!(md.contains("title: \"A \\\"video\\\"\"\n"));
        assert!(md.contains("caption: \"watch\"\n"));
        assert!(!md.contains("src:"));
    }

    #[test]
    fn site_schema_rule_matches_x_without_link() {
        let tags = vec!["a".into(), "bb".into()];
        // desc + 1 space + "#a #bb"(6)
        assert_eq!(site_schema_total("hello", &tags), 5 + 1 + 6);
    }
}
