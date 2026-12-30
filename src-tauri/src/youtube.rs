//! YouTube upload via the Data API v3.
//!
//! Auth: standard OAuth 2.0 loopback flow for Desktop apps. The
//! browser opens on the user's own PC, Google redirects to a
//! temporary http://127.0.0.1:<port> listener owned by Blogster,
//! and the refresh token is stored in the portable settings file.
//! Uploads use the resumable protocol in 8 MiB chunks.

use blogster_core::store::*;
use blogster_core::video::{youtube_description, youtube_title};
use blogster_core::PortablePaths;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SCOPES: &str =
    "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.readonly";

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent("Blogster")
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| format!("HTTP client init failed: {e}"))
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(bytes[i]);
                i += 1;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(url_decode(v));
            }
        }
    }
    None
}

fn exchange_code(
    client: &reqwest::blocking::Client,
    settings: &Settings,
    code: &str,
    redirect_uri: &str,
) -> Result<serde_json::Value, String> {
    let resp = client
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", settings.youtube_client_id.as_str()),
            ("client_secret", settings.youtube_client_secret.as_str()),
            ("redirect_uri", redirect_uri),
        ])
        .send()
        .map_err(|e| format!("Token exchange request failed: {e}"))?;
    let status = resp.status();
    let text = resp
        .text()
        .map_err(|e| format!("Could not read token response: {e}"))?;
    if !status.is_success() {
        return Err(format!("Google token exchange failed ({status}): {text}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("Bad token response: {e}"))
}

fn access_token(settings: &Settings) -> Result<String, String> {
    if settings.youtube_refresh_token.trim().is_empty() {
        return Err(
            "YouTube is not connected yet. Add your Google client ID/secret in \
             Settings and use \"Connect YouTube\"."
                .to_string(),
        );
    }
    let client = http_client()?;
    let resp = client
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", settings.youtube_refresh_token.as_str()),
            ("client_id", settings.youtube_client_id.as_str()),
            ("client_secret", settings.youtube_client_secret.as_str()),
        ])
        .send()
        .map_err(|e| format!("Token refresh request failed: {e}"))?;
    let status = resp.status();
    let text = resp
        .text()
        .map_err(|e| format!("Could not read refresh response: {e}"))?;
    if !status.is_success() {
        return Err(format!(
            "Google token refresh failed ({status}). Reconnect YouTube in Settings. {text}"
        ));
    }
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("Bad refresh response: {e}"))?;
    v["access_token"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "Refresh response missing access_token.".to_string())
}

/// Full one-time consent flow. Returns the connected channel title.
pub fn connect_youtube(paths: &PortablePaths) -> Result<String, String> {
    let mut settings = load_settings(paths);
    if settings.youtube_client_id.trim().is_empty()
        || settings.youtube_client_secret.trim().is_empty()
    {
        return Err(
            "Add your Google OAuth client ID and secret in Settings first. \
             (Google Cloud Console → APIs & Services → Credentials → OAuth client, type: Desktop app.)"
                .to_string(),
        );
    }
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Could not open loopback listener: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let state = format!("{:x}", nonce ^ ((std::process::id() as u128) << 64));
    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}",
        blogster_core::publish::url_encode(&settings.youtube_client_id),
        blogster_core::publish::url_encode(&redirect_uri),
        blogster_core::publish::url_encode(SCOPES),
        state,
    );
    crate::open_with_system(&auth_url);

    // Wait up to 5 minutes for Google's redirect to the loopback listener.
    let deadline = Instant::now() + Duration::from_secs(300);
    let mut code: Option<String> = None;
    loop {
        if Instant::now() > deadline {
            return Err(
                "Timed out waiting for the Google sign-in redirect. Try Connect again.".into(),
            );
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                let query = first_line
                    .split_whitespace()
                    .nth(1)
                    .and_then(|p| p.split_once('?').map(|(_, q)| q.to_string()))
                    .unwrap_or_default();
                let (ok, msg) = match query_param(&query, "error") {
                    Some(err) => (
                        false,
                        format!("Google sign-in was cancelled or denied ({err})."),
                    ),
                    None => match query_param(&query, "code") {
                        Some(c)
                            if query_param(&query, "state").as_deref() == Some(state.as_str()) =>
                        {
                            code = Some(c);
                            (
                                true,
                                "Blogster is connected to YouTube. You can close this tab."
                                    .to_string(),
                            )
                        }
                        _ => (
                            false,
                            "Unexpected redirect from Google (missing code/state).".to_string(),
                        ),
                    },
                };
                let status = if ok { "200 OK" } else { "400 Bad Request" };
                let body = format!(
                    "<html><body style=\"font-family:sans-serif;background:#121316;color:#f2f1ee;padding:3rem\">{msg}</body></html>"
                );
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.flush();
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            Err(e) => return Err(format!("Loopback listener error: {e}")),
        }
    }
    let code = code.ok_or("No authorization code received from Google.")?;

    let client = http_client()?;
    let tokens = exchange_code(&client, &settings, &code, &redirect_uri)?;
    let refresh = tokens["refresh_token"]
        .as_str()
        .ok_or("Google did not return a refresh token. Revoke Blogster in your Google account access and try connecting again with prompt=consent.")?
        .to_string();
    settings.youtube_refresh_token = refresh;
    save_settings(paths, &settings).map_err(|e| e.to_string())?;

    // Verify: fetch the connected channel's title.
    let token_resp = access_token(&settings)?;
    let resp = client
        .get("https://www.googleapis.com/youtube/v3/channels?part=snippet&mine=true")
        .bearer_auth(&token_resp)
        .send()
        .map_err(|e| format!("Channel lookup failed: {e}"))?;
    if resp.status().is_success() {
        let v: serde_json::Value = resp.json().unwrap_or_default();
        if let Some(title) = v["items"][0]["snippet"]["title"].as_str() {
            return Ok(title.to_string());
        }
    }
    Ok("YouTube account".to_string())
}

pub fn disconnect_youtube(paths: &PortablePaths) -> Result<(), String> {
    let mut settings = load_settings(paths);
    settings.youtube_refresh_token = String::new();
    save_settings(paths, &settings)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn set_meta(paths: &PortablePaths, slug: &str, f: impl FnOnce(&mut PostMeta)) {
    if let Some(mut meta) = load_post_meta(paths, slug) {
        f(&mut meta);
        let body = load_post_body(paths, slug).unwrap_or_default();
        let _ = save_post_local(paths, &meta, &body);
    }
}

/// Upload the rendered Short for `slug`. Updates post metadata
/// throughout (status uploading/done/failed + progress percent).
pub fn upload_video(paths: &PortablePaths, slug: &str) -> Result<String, String> {
    let meta = load_post_meta(paths, slug).ok_or("Post not found.")?;
    let settings = load_settings(paths);
    let video_path = meta
        .video_path
        .clone()
        .ok_or("No rendered video for this post yet.")?;
    let video_file = std::path::PathBuf::from(&video_path);
    if !video_file.is_file() {
        return Err(format!("Video file not found: {video_path}"));
    }
    let access = access_token(&settings)?;
    let client = http_client()?;

    let blog_url = format!(
        "{}/announcements/{}/",
        settings.site_url.trim_end_matches('/'),
        slug
    );
    let description = youtube_description(&meta.x_text, &blog_url);
    let metadata = serde_json::json!({
        "snippet": {
            "title": youtube_title(&meta.title),
            "description": description,
            "tags": meta.tags,
            "categoryId": "28",
        },
        "status": {
            "privacyStatus": "public",
            "selfDeclaredMadeForKids": false,
        },
    });

    set_meta(paths, slug, |m| {
        m.video_status = "uploading".into();
        m.video_progress = Some(0);
        m.video_error = None;
    });

    // 1) Open resumable upload session.
    let total = std::fs::metadata(&video_file)
        .map(|m| m.len())
        .map_err(|e| e.to_string())?;
    let init_resp = client
        .post("https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status")
        .bearer_auth(&access)
        .header("Content-Type", "application/json")
        .header("X-Upload-Content-Type", "video/mp4")
        .header("X-Upload-Content-Length", total.to_string())
        .json(&metadata)
        .send()
        .map_err(|e| format!("Upload session request failed: {e}"))?;
    if !init_resp.status().is_success() {
        let status = init_resp.status();
        let text = init_resp.text().unwrap_or_default();
        let msg = format!("YouTube rejected the upload session ({status}): {text}");
        set_meta(paths, slug, |m| {
            m.video_status = "failed".into();
            m.video_error = Some(msg.clone());
        });
        return Err(msg);
    }
    let session_uri = init_resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .ok_or("YouTube upload session missing Location header.")?
        .to_string();

    // 2) PUT the file in 8 MiB chunks.
    use std::io::Read;
    let mut file = std::fs::File::open(&video_file).map_err(|e| e.to_string())?;
    let mut offset: u64 = 0;
    let chunk_size: usize = 8 * 1024 * 1024;
    let mut video_id: Option<String> = None;
    loop {
        let mut buf = vec![0u8; chunk_size];
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        buf.truncate(n);
        let end = offset + n as u64 - 1;
        let resp = client
            .put(&session_uri)
            .header("Content-Type", "video/mp4")
            .header("Content-Range", format!("bytes {offset}-{end}/{total}"))
            .body(buf)
            .send()
            .map_err(|e| format!("Upload chunk at {offset} failed: {e}"))?;
        let status = resp.status();
        let text = resp.text().unwrap_or_default();
        offset += n as u64;
        let pct = if total > 0 {
            ((offset * 100) / total) as u32
        } else {
            100
        };
        set_meta(paths, slug, |m| m.video_progress = Some(pct.min(100)));
        if status.as_u16() == 308 {
            continue; // Resume Incomplete — keep going
        }
        if status.is_success() {
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            video_id = v["id"].as_str().map(|s| s.to_string());
            break;
        }
        let msg = format!("YouTube upload failed at byte {offset} ({status}): {text}");
        set_meta(paths, slug, |m| {
            m.video_status = "failed".into();
            m.video_error = Some(msg.clone());
        });
        return Err(msg);
    }
    let video_id = video_id.ok_or_else(|| {
        let msg = "Upload finished without a video id.".to_string();
        set_meta(paths, slug, |m| {
            m.video_status = "failed".into();
            m.video_error = Some(msg.clone());
        });
        msg
    })?;
    set_meta(paths, slug, |m| {
        m.video_status = "uploaded".into();
        m.video_progress = Some(100);
        m.youtube_video_id = Some(video_id.clone());
        m.video_error = None;
    });
    Ok(video_id)
}
