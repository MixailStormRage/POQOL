//! GitHub Releases update checker and ZIP downloader for PoQoL.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

/// Current release tag embedded into this build.
pub const CURRENT_RELEASE_TAG: &str = "v1.0.4-beta";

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

/// Parsed release tag components: `(major, minor, patch, prerelease_channel_and_number)`.
pub type ReleaseVersion = (u32, u32, u32, Option<(u8, u32)>);

/// Parses `"v0.1.0-stage6"`, `"v1.0-beta"`, or `"v1.0.0"` into `(major, minor, patch, prerelease)`.
#[must_use]
pub fn parse_release_version(tag: &str) -> Option<ReleaseVersion> {
    let trimmed = tag.trim().trim_start_matches('v');
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (trimmed, None),
    };

    let mut nums = core.split('.');
    let major = nums.next()?.parse::<u32>().ok()?;
    let minor = nums.next()?.parse::<u32>().ok()?;
    let patch = match nums.next() {
        Some(p) => p.parse::<u32>().ok()?,
        None => 0,
    };
    if nums.next().is_some() {
        return None;
    }

    let prerelease = pre.map(|p| {
        let pre_lower = p.to_ascii_lowercase();
        let channel = if pre_lower.starts_with("stage") {
            0
        } else if pre_lower.starts_with("alpha") {
            1
        } else if pre_lower.starts_with("beta") {
            2
        } else if pre_lower.starts_with("rc") {
            3
        } else {
            0
        };
        let digits: String = p.chars().filter(char::is_ascii_digit).collect();
        let sub_num = if digits.is_empty() {
            0
        } else {
            digits.parse::<u32>().unwrap_or(0)
        };
        (channel, sub_num)
    });

    Some((major, minor, patch, prerelease))
}

fn cmp_release_version(a: &ReleaseVersion, b: &ReleaseVersion) -> std::cmp::Ordering {
    match (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)) {
        std::cmp::Ordering::Equal => match (a.3, b.3) {
            // Stable release `None` is newer than any prerelease `Some(_)`.
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(x), Some(y)) => x.cmp(&y),
            (None, None) => std::cmp::Ordering::Equal,
        },
        other => other,
    }
}

/// Returns `true` when `remote_tag` represents a strictly newer version than `current_tag`.
#[must_use]
pub fn is_newer_release(current_tag: &str, remote_tag: &str) -> bool {
    let Some(current) = parse_release_version(current_tag) else {
        return false;
    };
    let Some(remote) = parse_release_version(remote_tag) else {
        return false;
    };

    cmp_release_version(&remote, &current) == std::cmp::Ordering::Greater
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
            cmp_release_version(&va, &vb)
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
    let selected_asset = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with(".exe") && !a.name.ends_with(".sha256"))
        .or_else(|| {
            rel.assets
                .iter()
                .find(|a| a.name.ends_with(".zip") && !a.name.ends_with(".sha256"))
        })
        .map(|a| (a.name.clone(), a.browser_download_url.clone(), a.size));

    let (asset_name, asset_url, asset_size_bytes) = match selected_asset {
        Some((name, url, size)) => (Some(name), Some(url), Some(size)),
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

/// Downloads a release executable or archive into `%LOCALAPPDATA%\PoQoL\updates\{asset_name}`.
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
        assert!(is_newer_release("v0.1.0-stage6", "v1.0-beta"));
        assert!(is_newer_release("v1.0-beta", "v1.0-beta.2"));
        assert!(is_newer_release("v1.0-beta", "v1.0.1-beta"));
        assert!(is_newer_release("v1.0.1-beta", "v1.0.2-beta"));
        assert!(is_newer_release("v1.0.2-beta", "v1.0.3-beta"));
        assert!(is_newer_release("v1.0.3-beta", "v1.0.4-beta"));
        assert!(is_newer_release("v1.0-beta", "v1.0-rc.1"));
        assert!(is_newer_release("v1.0-beta", "v1.0"));
        assert!(is_newer_release("v1.0-beta", "v1.0.0"));
        assert!(is_newer_release("v1.0-beta", "v1.1.0"));
        assert!(!is_newer_release("v1.0-beta", "v1.0-beta"));
        assert!(!is_newer_release("v1.0-beta", "v0.1.0-stage6"));
    }

    #[test]
    fn evaluates_github_releases_json_payload() {
        let exe_json = r#"[
          {
            "tag_name": "v1.0.2-beta",
            "html_url": "https://github.com/MixailStormRage/POQOL/releases/tag/v1.0.2-beta",
            "draft": false,
            "assets": [
              {
                "name": "poqol.exe.sha256",
                "browser_download_url": "https://example.invalid/poqol.exe.sha256",
                "size": 76
              },
              {
                "name": "poqol.exe",
                "browser_download_url": "https://example.invalid/poqol.exe",
                "size": 25880064
              }
            ]
          },
          {
            "tag_name": "v1.0.1-beta",
            "html_url": "https://github.com/MixailStormRage/POQOL/releases/tag/v1.0.1-beta",
            "draft": false,
            "assets": []
          }
        ]"#;

        let out = evaluate_releases_json(exe_json, "v1.0.1-beta").unwrap();
        assert!(out.has_update);
        assert_eq!(out.latest_tag, "v1.0.2-beta");
        assert_eq!(out.asset_name.as_deref(), Some("poqol.exe"));
        assert_eq!(
            out.asset_url.as_deref(),
            Some("https://example.invalid/poqol.exe")
        );

        let same = evaluate_releases_json(exe_json, "v1.0.2-beta").unwrap();
        assert!(!same.has_update);
        assert_eq!(same.latest_tag, "v1.0.2-beta");

        // Legacy `.zip` releases still resolve cleanly as fallback.
        let zip_json = r#"[
          {
            "tag_name": "v1.0.1-beta",
            "html_url": "https://github.com/MixailStormRage/POQOL/releases/tag/v1.0.1-beta",
            "draft": false,
            "assets": [
              {
                "name": "poqol-v1.0.1-beta-windows-x64.zip",
                "browser_download_url": "https://example.invalid/v1.0.1-beta.zip",
                "size": 10930562
              }
            ]
          }
        ]"#;
        let legacy = evaluate_releases_json(zip_json, "v1.0-beta").unwrap();
        assert!(legacy.has_update);
        assert_eq!(
            legacy.asset_name.as_deref(),
            Some("poqol-v1.0.1-beta-windows-x64.zip")
        );
    }
}
