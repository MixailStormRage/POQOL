//! GitHub Releases update checker and ZIP downloader for PoQoL.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

/// Current release tag embedded into this build.
pub const CURRENT_RELEASE_TAG: &str = "v0.1.0-stage6";

/// Public GitHub Releases web URL.
pub const RELEASES_PAGE_URL: &str = "https://github.com/MixailStormRage/POQOL/releases";

const RELEASES_API_URL: &str =
    "https://api.github.com/repos/MixailStormRage/POQOL/releases?per_page=10";

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Outcome of querying GitHub Releases against [`CURRENT_RELEASE_TAG`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCheckOutcome {
    pub current_tag: String,
    pub latest_tag: String,
    pub has_update: bool,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size_bytes: Option<u64>,
    pub summary: String,
}

/// Parses `"v0.1.0-stage6"` / `"v0.2.0"` into `(major, minor, patch, stage_prerelease)`.
#[must_use]
pub fn parse_release_version(tag: &str) -> Option<(u32, u32, u32, Option<u32>)> {
    let trimmed = tag.trim().trim_start_matches('v');
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (trimmed, None),
    };

    let mut nums = core.split('.');
    let major = nums.next()?.parse::<u32>().ok()?;
    let minor = nums.next()?.parse::<u32>().ok()?;
    let patch = nums.next()?.parse::<u32>().ok()?;

    let stage_num = pre.and_then(|p| {
        let digits: String = p.chars().filter(char::is_ascii_digit).collect();
        digits.parse::<u32>().ok()
    });

    Some((major, minor, patch, stage_num))
}

/// Returns `true` when `remote_tag` represents a strictly newer version than `current_tag`.
#[must_use]
pub fn is_newer_release(current_tag: &str, remote_tag: &str) -> bool {
    let Some((cmaj, cmin, cpat, cstage)) = parse_release_version(current_tag) else {
        return false;
    };
    let Some((rmaj, rmin, rpat, rstage)) = parse_release_version(remote_tag) else {
        return false;
    };

    match (rmaj, rmin, rpat).cmp(&(cmaj, cmin, cpat)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (cstage, rstage) {
            // Stable tag `v0.1.0` (None) is newer than any `v0.1.0-stageN` (Some)
            (Some(_), None) => true,
            (Some(c), Some(r)) => r > c,
            _ => false,
        },
    }
}

/// Parses GitHub Releases JSON payload and compares the newest non-draft release to `current_tag`.
pub fn evaluate_releases_json(
    json_body: &str,
    current_tag: &str,
) -> Result<UpdateCheckOutcome, String> {
    let releases: Vec<GithubRelease> =
        serde_json::from_str(json_body).map_err(|e| format!("invalid GitHub response: {e}"))?;

    let latest = releases
        .into_iter()
        .filter(|r| !r.draft && parse_release_version(&r.tag_name).is_some())
        .max_by(|a, b| {
            let va = parse_release_version(&a.tag_name).unwrap();
            let vb = parse_release_version(&b.tag_name).unwrap();
            match (va.0, va.1, va.2).cmp(&(vb.0, vb.1, vb.2)) {
                std::cmp::Ordering::Equal => match (va.3, vb.3) {
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (a_s, b_s) => a_s.cmp(&b_s),
                },
                other => other,
            }
        });

    let Some(rel) = latest else {
        return Ok(UpdateCheckOutcome {
            current_tag: current_tag.to_owned(),
            latest_tag: current_tag.to_owned(),
            has_update: false,
            release_url: RELEASES_PAGE_URL.to_owned(),
            asset_name: None,
            asset_url: None,
            asset_size_bytes: None,
            summary: format!("No published releases found ({current_tag})."),
        });
    };

    let has_update = is_newer_release(current_tag, &rel.tag_name);
    let zip_asset = rel
        .assets
        .into_iter()
        .find(|a| a.name.ends_with(".zip") && !a.name.ends_with(".sha256"));

    let (asset_name, asset_url, asset_size_bytes) = match zip_asset {
        Some(a) => (Some(a.name), Some(a.browser_download_url), Some(a.size)),
        None => (None, None, None),
    };

    let summary = if has_update {
        format!(
            "Update available: {} (current: {current_tag})",
            rel.tag_name
        )
    } else {
        format!(
            "Up to date ({current_tag}; latest on GitHub: {})",
            rel.tag_name
        )
    };

    Ok(UpdateCheckOutcome {
        current_tag: current_tag.to_owned(),
        latest_tag: rel.tag_name,
        has_update,
        release_url: rel.html_url,
        asset_name,
        asset_url,
        asset_size_bytes,
        summary,
    })
}

/// Checks GitHub Releases API for newer versions of PoQoL.
pub async fn check_latest_release(user_agent: &str) -> Result<UpdateCheckOutcome, String> {
    let client = reqwest::Client::builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(RELEASES_API_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Network request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub API HTTP {}", resp.status()));
    }

    let body = resp
        .text()
        .await
        .map_err(|e| format!("Failed reading response body: {e}"))?;

    evaluate_releases_json(&body, CURRENT_RELEASE_TAG)
}

/// Downloads a release `.zip` archive into `%LOCALAPPDATA%\PoQoL\updates\{asset_name}`.
pub async fn download_release_asset(
    url: &str,
    asset_name: &str,
    updates_dir: &Path,
    user_agent: &str,
) -> Result<PathBuf, String> {
    let clean_name = Path::new(asset_name)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "invalid release asset file name".to_owned())?;
    if clean_name.is_empty() || clean_name.contains("..") {
        return Err("unsafe release asset file name".to_owned());
    }

    fs::create_dir_all(updates_dir).map_err(|e| format!("failed creating updates dir: {e}"))?;
    let target_path = updates_dir.join(clean_name);

    let client = reqwest::Client::builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Download HTTP {}", resp.status()));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Download stream interrupted: {e}"))?;
    fs::write(&target_path, &bytes)
        .map_err(|e| format!("Failed writing {}: {e}", target_path.display()))?;
    Ok(target_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_stage_and_stable_release_tags_correctly() {
        assert!(is_newer_release("v0.1.0-stage5", "v0.1.0-stage6"));
        assert!(is_newer_release("v0.1.0-stage6", "v0.1.0-stage7"));
        assert!(is_newer_release("v0.1.0-stage6", "v0.1.0"));
        assert!(is_newer_release("v0.1.0-stage6", "v0.2.0"));
        assert!(!is_newer_release("v0.1.0-stage6", "v0.1.0-stage6"));
        assert!(!is_newer_release("v0.1.0-stage6", "v0.1.0-stage5"));
    }

    #[test]
    fn evaluates_github_releases_json_payload() {
        let json = r#"[
          {
            "tag_name": "v0.1.0-stage7",
            "html_url": "https://github.com/MixailStormRage/POQOL/releases/tag/v0.1.0-stage7",
            "draft": false,
            "assets": [
              {
                "name": "poqol-v0.1.0-stage7-windows-x64.zip",
                "browser_download_url": "https://example.invalid/stage7.zip",
                "size": 10485760
              },
              {
                "name": "poqol-v0.1.0-stage7-windows-x64.zip.sha256",
                "browser_download_url": "https://example.invalid/stage7.zip.sha256",
                "size": 100
              }
            ]
          },
          {
            "tag_name": "v0.1.0-stage6",
            "html_url": "https://github.com/MixailStormRage/POQOL/releases/tag/v0.1.0-stage6",
            "draft": false,
            "assets": []
          }
        ]"#;

        let out = evaluate_releases_json(json, "v0.1.0-stage6").unwrap();
        assert!(out.has_update);
        assert_eq!(out.latest_tag, "v0.1.0-stage7");
        assert_eq!(
            out.asset_name.as_deref(),
            Some("poqol-v0.1.0-stage7-windows-x64.zip")
        );
        assert_eq!(
            out.asset_url.as_deref(),
            Some("https://example.invalid/stage7.zip")
        );
    }
}
