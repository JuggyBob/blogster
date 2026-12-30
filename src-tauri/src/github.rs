//! GitHub Git Data API commits (blobs → tree → commit → ref update).
//! Replaces shelling out to git: no MinGit needed in the bundle.
//! Auth token comes from the bundled `gh` (`gh auth token`).

use crate::{path_str, run_output, tool_path};
use blogster_core::publish::*;
use blogster_core::PortablePaths;
use std::path::Path;

fn gh_token(paths: &PortablePaths) -> Result<String, String> {
    let gh = tool_path(paths, "gh");
    let out = run_output(&gh, &["auth".into(), "token".into()], None)?;
    let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && !token.is_empty() {
        Ok(token)
    } else {
        Err("Not signed in to GitHub via the bundled gh. Use the \
             \"Sign in to GitHub\" button on the home screen first."
            .to_string())
    }
}

struct Api {
    client: reqwest::blocking::Client,
    token: String,
    owner: String,
    repo: String,
}

impl Api {
    fn new(token: String, owner: String, repo: String) -> Result<Self, String> {
        let client = reqwest::blocking::Client::builder()
            .user_agent("Blogster")
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| format!("HTTP client init failed: {e}"))?;
        Ok(Api {
            client,
            token,
            owner,
            repo,
        })
    }

    fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        let url = format!(
            "https://api.github.com/repos/{}/{}{}",
            self.owner, self.repo, path
        );
        let mut req = self
            .client
            .request(method.clone(), &url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req
            .send()
            .map_err(|e| format!("GitHub API request to {path} failed: {e}"))?;
        let status = resp.status();
        let text = resp
            .text()
            .map_err(|e| format!("Could not read GitHub response: {e}"))?;
        if !status.is_success() {
            return Err(format!(
                "GitHub API {method} {path} failed ({status}): {}",
                text.chars().take(400).collect::<String>()
            ));
        }
        serde_json::from_str(&text).map_err(|e| format!("Bad GitHub response JSON: {e}"))
    }
}

/// Commit `upserts` (repo-relative path, absolute file) and
/// `deletions` (repo-relative paths) as one API commit on the site
/// repo's current branch. Fetches the live HEAD first and updates
/// the ref without force, so racing pushes surface as errors
/// instead of overwrites.
pub fn commit_via_api(
    paths: &PortablePaths,
    site_repo: &Path,
    message: &str,
    upserts: &[(String, std::path::PathBuf)],
    deletions: &[String],
) -> Result<(), String> {
    if upserts.is_empty() && deletions.is_empty() {
        return Err("Nothing to commit.".into());
    }
    let token = gh_token(paths)?;
    let config_text = std::fs::read_to_string(site_repo.join(".git/config")).map_err(|e| {
        format!(
            "Could not read {}: {e}",
            site_repo.join(".git/config").display()
        )
    })?;
    let (owner, repo) = parse_github_remote_from_config(&config_text)
        .ok_or("Could not determine the GitHub repo from the site repo's origin remote.")?;
    let branch = std::fs::read_to_string(site_repo.join(".git/HEAD"))
        .map(|t| parse_head_branch(&t))
        .unwrap_or_else(|_| "main".to_string());
    let api = Api::new(token, owner, repo)?;

    let head = api.request(
        reqwest::Method::GET,
        &format!("/git/ref/heads/{branch}"),
        None,
    )?;
    let head_sha = head["object"]["sha"]
        .as_str()
        .ok_or("GitHub ref response missing object sha.")?
        .to_string();
    let head_commit = api.request(
        reqwest::Method::GET,
        &format!("/git/commits/{head_sha}"),
        None,
    )?;
    let base_tree = head_commit["tree"]["sha"]
        .as_str()
        .ok_or("GitHub commit response missing tree sha.")?
        .to_string();

    let mut entries: Vec<(String, Option<String>)> = Vec::new();
    for (rel, abs) in upserts {
        let bytes =
            std::fs::read(abs).map_err(|e| format!("Could not read {}: {e}", abs.display()))?;
        let blob = api.request(
            reqwest::Method::POST,
            "/git/blobs",
            Some(blob_payload(&bytes)),
        )?;
        let sha = blob["sha"]
            .as_str()
            .ok_or("GitHub blob response missing sha.")?
            .to_string();
        let _ = path_str(abs);
        entries.push((rel.clone(), Some(sha)));
    }
    for del in deletions {
        entries.push((del.clone(), None));
    }

    let tree = api.request(
        reqwest::Method::POST,
        "/git/trees",
        Some(tree_payload(&base_tree, &entries)),
    )?;
    let tree_sha = tree["sha"]
        .as_str()
        .ok_or("GitHub tree response missing sha.")?
        .to_string();

    let commit = api.request(
        reqwest::Method::POST,
        "/git/commits",
        Some(serde_json::json!({
            "message": message,
            "tree": tree_sha,
            "parents": [head_sha],
        })),
    )?;
    let commit_sha = commit["sha"]
        .as_str()
        .ok_or("GitHub commit response missing sha.")?
        .to_string();

    api.request(
        reqwest::Method::PATCH,
        &format!("/git/refs/heads/{branch}"),
        Some(serde_json::json!({ "sha": commit_sha, "force": false })),
    )?;
    Ok(())
}
