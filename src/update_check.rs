use anyhow::Result;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::config::get_config_path;

#[derive(Debug, Serialize, Deserialize)]
struct UpdateCache {
    latest: Option<String>,
    checked_at_unix: u64,
}

const CACHE_TTL: Duration = Duration::from_secs(12 * 3600);
const FETCH_TIMEOUT: Duration = Duration::from_secs(3);

/// If `YOINK_NO_UPDATE_CHECK` is set, or the binary is current, this is a no-op.
/// Otherwise prints a one-line hint to stderr when a newer GitHub release exists.
pub fn notify_if_outdated() {
    if std::env::var_os("YOINK_NO_UPDATE_CHECK").is_some() {
        return;
    }

    let Some((owner, repo)) = github_owner_repo() else {
        return;
    };

    let Ok(current) = Version::parse(env!("CARGO_PKG_VERSION")) else {
        return;
    };

    let Ok(config_path) = get_config_path() else {
        return;
    };
    let Some(config_dir) = config_path.parent() else {
        return;
    };
    let cache_path = config_dir.join("update-check.toml");

    let latest = match resolve_latest_version(&cache_path, &owner, &repo) {
        Some(v) => v,
        None => return,
    };

    if !latest.pre.is_empty() {
        return;
    }

    if latest > current {
        eprintln!(
            "A newer yoink release is available: v{} (the current version is v{}).\n\
             Releases: https://github.com/{}/{}/releases/latest",
            latest,
            current,
            owner,
            repo,
        );
    }
}

fn github_owner_repo() -> Option<(String, String)> {
    let url = option_env!("CARGO_PKG_REPOSITORY")?.trim();
    if url.is_empty() {
        return None;
    }
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))?;
    let rest = rest.trim_end_matches(".git").trim_end_matches('/');
    let mut parts = rest.splitn(2, '/');
    let owner = parts.next()?.to_string();
    let repo = parts.next()?.to_string();
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some((owner, repo))
}

fn resolve_latest_version(cache_path: &Path, owner: &str, repo: &str) -> Option<Version> {
    let now = unix_now().ok()?;

    let (cached_ver, cache_age) = read_cache(cache_path).unwrap_or((None, Duration::MAX));

    let need_fetch = match &cached_ver {
        None => true,
        Some(_) if cache_age >= CACHE_TTL => true,
        _ => false,
    };

    let latest = if need_fetch {
        match fetch_latest_version(owner, repo) {
            Some(v) => {
                let _ = write_cache(cache_path, &v, now);
                v
            }
            None => cached_ver?,
        }
    } else {
        cached_ver?
    };

    Version::parse(&latest).ok()
}

fn read_cache(path: &Path) -> Result<(Option<String>, Duration)> {
    if !path.exists() {
        return Ok((None, Duration::MAX));
    }
    let raw = fs::read_to_string(path)?;
    let parsed: UpdateCache = toml::from_str(&raw)?;
    let now = unix_now()?;
    let age_secs = now.saturating_sub(parsed.checked_at_unix);
    Ok((parsed.latest, Duration::from_secs(age_secs)))
}

fn write_cache(path: &Path, latest: &str, checked_at: u64) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let cache = UpdateCache {
        latest: Some(latest.to_string()),
        checked_at_unix: checked_at,
    };

    let raw = toml::to_string_pretty(&cache)?;
    fs::write(path, raw)?;
    Ok(())
}

/// Uses the GitHub website redirect for `/releases/latest` instead of the REST API so we are not
/// subject to the API's tight anonymous rate limits (which often fail on shared/datacenter IPs).
fn fetch_latest_version(owner: &str, repo: &str) -> Option<String> {
    let url = format!("https://github.com/{}/{}/releases/latest", owner, repo);
    let ua = format!(
        "yoink/{} (release check)",
        env!("CARGO_PKG_VERSION")
    );

    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(FETCH_TIMEOUT)
        .timeout_read(FETCH_TIMEOUT)
        .build();

    let resp = agent
        .head(&url)
        .set("User-Agent", &ua)
        .call()
        .ok()?;

    let status = resp.status();
    if !(300..400).contains(&status) {
        return None;
    }
    let location = resp.header("Location")?;
    version_from_release_location(location)
}

/// Parses `.../releases/tag/v1.2.3` from an absolute or relative `Location` header.
fn version_from_release_location(location: &str) -> Option<String> {
    const NEEDLE: &str = "/releases/tag/";
    let idx = location.rfind(NEEDLE)?;
    let tag = location[idx + NEEDLE.len()..]
        .split(&['?', '#'][..])
        .next()?
        .trim_end_matches('/');
    if tag.is_empty() {
        return None;
    }
    let version_str = tag.strip_prefix('v').unwrap_or(tag);
    Some(version_str.to_string())
}

fn unix_now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
