//! Check-only GitHub Releases lookup for the Rune desktop.
//!
//! Queries `tag_name` and never downloads or installs. Failures stay silent for
//! the startup path; the UI decides whether to surface a manual-check message.

use serde_json::Value;
use std::time::Duration;

pub const RELEASES_API: &str =
    "https://api.github.com/repos/involvex/involvex-term-rune/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/involvex/involvex-term-rune/releases";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestRelease {
    pub tag: String,
    pub html_url: String,
}

/// Strip a leading `v` / `V` so `v0.2.0` compares with crate version `0.2.0`.
pub fn normalize_version(raw: &str) -> String {
    raw.trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .to_string()
}

fn version_parts(raw: &str) -> Vec<u64> {
    normalize_version(raw)
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect()
}

/// True when `remote` is a strictly newer dotted version than `local`.
pub fn version_is_newer(remote: &str, local: &str) -> bool {
    let mut remote_parts = version_parts(remote);
    let mut local_parts = version_parts(local);
    let len = remote_parts.len().max(local_parts.len());
    remote_parts.resize(len, 0);
    local_parts.resize(len, 0);
    remote_parts > local_parts
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Best-effort GitHub Releases lookup. Network and parse errors return `Err`.
pub fn fetch_latest_release() -> Result<LatestRelease, String> {
    let mut response = agent()
        .get(RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "involvex-term-rune")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|err| err.to_string())?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| err.to_string())?;
    if !(200..300).contains(&status) {
        return Err(format!("GitHub Releases returned HTTP {status}"));
    }
    parse_latest_release(&body)
}

pub fn parse_latest_release(body: &str) -> Result<LatestRelease, String> {
    let value: Value = serde_json::from_str(body).map_err(|err| err.to_string())?;
    let tag = value
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .ok_or_else(|| "GitHub Releases response is missing tag_name".to_string())?
        .to_string();
    let html_url = value
        .get("html_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    Ok(LatestRelease { tag, html_url })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_v_prefix_and_prerelease_suffix() {
        assert_eq!(normalize_version("v0.2.0"), "0.2.0");
        assert_eq!(normalize_version("V1.0.0-rc.1"), "1.0.0");
        assert_eq!(normalize_version("0.1.0"), "0.1.0");
    }

    #[test]
    fn newer_release_compares_numerically() {
        assert!(version_is_newer("v0.2.0", "0.1.0"));
        assert!(version_is_newer("0.1.1", "0.1.0"));
        assert!(!version_is_newer("v0.1.0", "0.1.0"));
        assert!(!version_is_newer("0.1.0", "0.2.0"));
        assert!(version_is_newer("1.0.0", "0.9.9"));
    }

    #[test]
    fn parses_github_latest_payload() {
        let parsed = parse_latest_release(
            r#"{"tag_name":"v0.2.0","html_url":"https://github.com/involvex/involvex-term-rune/releases/tag/v0.2.0"}"#,
        )
        .unwrap();
        assert_eq!(parsed.tag, "v0.2.0");
        assert!(parsed.html_url.contains("v0.2.0"));
    }

    #[test]
    fn parse_rejects_missing_tag() {
        assert!(parse_latest_release(r#"{"html_url":"https://example"}"#).is_err());
    }
}
