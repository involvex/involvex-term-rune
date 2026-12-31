//! GitHub Releases lookup and verified Windows update download.
//!
//! The startup check stays silent and never downloads. An explicit user
//! action may download the versioned Windows Setup asset, but only after the
//! published `.sha256` sidecar has been fetched and parsed; the downloaded
//! file is hashed from disk and discarded (temp file removed) on any missing
//! checksum, malformed checksum, size, or SHA-256 mismatch. Unverified files
//! are never returned to callers, so they can never be executed.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const RELEASES_API: &str =
    "https://api.github.com/repos/involvex/involvex-term-rune/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/involvex/involvex-term-rune/releases";

/// Upper bound for one update download. The published Setup exe is ~21 MiB;
/// the cap only guards against a bogus or compromised endpoint streaming
/// without end into memory.
const MAX_UPDATE_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestRelease {
    pub tag: String,
    pub html_url: String,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

/// The Windows Setup asset and its `.sha256` sidecar selected from a release.
/// Both assets must exist before any byte is downloaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsUpdate {
    pub tag: String,
    pub html_url: String,
    pub setup: ReleaseAsset,
    pub checksum: ReleaseAsset,
}

/// A downloaded Setup file that passed SHA-256 verification against the
/// published sidecar. Callers may only receive this after verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedDownload {
    pub path: PathBuf,
    pub file_name: String,
    pub sha256: String,
    pub bytes: u64,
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

fn download_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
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
    let assets = value
        .get("assets")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let name = entry
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|name| !name.is_empty())?
                        .to_string();
                    let browser_download_url = entry
                        .get("browser_download_url")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|url| !url.is_empty())?
                        .to_string();
                    let size = entry.get("size").and_then(Value::as_u64).unwrap_or(0);
                    Some(ReleaseAsset {
                        name,
                        browser_download_url,
                        size,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(LatestRelease {
        tag,
        html_url,
        assets,
    })
}

/// Published per-user Inno Setup asset name for a release version
/// (`involvex-term-Windows-<version>-Setup.exe`; see `scripts/build-installer.ps1`).
pub fn windows_setup_asset_name(version: &str) -> String {
    format!(
        "involvex-term-Windows-{}-Setup.exe",
        normalize_version(version)
    )
}

/// Select the exact versioned Windows Setup asset plus its `.sha256` sidecar.
/// Fails when either asset is absent: an update without a published checksum
/// must never be downloaded.
pub fn select_windows_update(release: &LatestRelease) -> Result<WindowsUpdate, String> {
    let version = normalize_version(&release.tag);
    if version.is_empty() {
        return Err("GitHub release has an empty version tag".into());
    }
    let setup_name = windows_setup_asset_name(&version);
    let checksum_name = format!("{setup_name}.sha256");
    let setup = release
        .assets
        .iter()
        .find(|asset| asset.name == setup_name)
        .cloned()
        .ok_or_else(|| {
            format!(
                "release {} has no Windows Setup asset {setup_name}",
                release.tag
            )
        })?;
    let checksum = release
        .assets
        .iter()
        .find(|asset| asset.name == checksum_name)
        .cloned()
        .ok_or_else(|| {
            format!(
                "release {} is missing the SHA-256 checksum asset {checksum_name}; \
                 refusing to update without it",
                release.tag
            )
        })?;
    for asset in [&setup, &checksum] {
        if !asset.browser_download_url.starts_with("https://") {
            return Err(format!(
                "release asset {} does not use an https download URL",
                asset.name
            ));
        }
    }
    Ok(WindowsUpdate {
        tag: release.tag.clone(),
        html_url: release.html_url.clone(),
        setup,
        checksum,
    })
}

/// Normalize a SHA-256 digest (`<64 hex>` or `sha256:<64 hex>`, any case) to
/// lowercase hex. Empty, short, overlong, or non-hex input is rejected.
pub fn normalize_sha256_digest(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("missing SHA-256 checksum".into());
    }
    let hex = match trimmed.get(..7) {
        Some(prefix) if prefix.eq_ignore_ascii_case("sha256:") => trimmed[7..].trim(),
        _ => trimmed,
    };
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!(
            "invalid SHA-256 checksum `{raw}`: expected 64 hex characters"
        ));
    }
    Ok(hex.to_ascii_lowercase())
}

/// Parse a published `.sha256` sidecar (`<hash>  <name>` per `sha256sum` /
/// `build-installer.ps1`, optionally `<hash> *<name>` binary mode) and return
/// the expected digest for `expected_filename`. A bare `<hash>` line (digest
/// form) is accepted. Lines naming a different file never match.
pub fn parse_sha256_checksum_file(
    content: &str,
    expected_filename: &str,
) -> Result<String, String> {
    let expected = Path::new(expected_filename)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(expected_filename)
        .trim()
        .to_string();
    if expected.is_empty() {
        return Err("missing expected checksum filename".into());
    }
    let mut saw_line = false;
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        saw_line = true;
        let (hash_token, file_token) = match line.find(char::is_whitespace) {
            Some(index) => (
                &line[..index],
                line[index..].trim().trim_start_matches('*').trim(),
            ),
            None => (line, ""),
        };
        if !file_token.is_empty() {
            let named = Path::new(file_token)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(file_token);
            if named != expected {
                continue;
            }
        }
        return normalize_sha256_digest(hash_token)
            .map_err(|err| format!("invalid SHA-256 checksum for {expected}: {err}"));
    }
    if !saw_line {
        return Err(format!(
            "missing SHA-256 checksum for {expected}: checksum file is empty"
        ));
    }
    Err(format!(
        "SHA-256 checksum file does not name {expected}; refusing to trust it"
    ))
}

/// Stream a file through SHA-256 and return its lowercase hex digest.
pub fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path)
        .map_err(|err| format!("could not open {} for hashing: {err}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|err| format!("could not read {} for hashing: {err}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Verify a file on disk against an expected digest. The digest is validated
/// before the file is read; a mismatch names both values.
pub fn verify_sha256_file(path: &Path, expected: &str) -> Result<String, String> {
    let expected = normalize_sha256_digest(expected)?;
    let actual = sha256_file_hex(path)?;
    if actual != expected {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("download");
        return Err(format!(
            "SHA-256 mismatch for {name}: expected {expected}, got {actual}; download discarded"
        ));
    }
    Ok(actual)
}

/// Default scratch directory for verified update downloads.
pub fn update_download_dir() -> PathBuf {
    std::env::temp_dir().join("involvex-term-update")
}

fn fetch_url_bytes(url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err(format!("refusing non-https download URL: {url}"));
    }
    let mut response = download_agent()
        .get(url)
        .header("User-Agent", "involvex-term-rune")
        .call()
        .map_err(|err| err.to_string())?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("download returned HTTP {status}"));
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_UPDATE_DOWNLOAD_BYTES + 1)
        .read_to_vec()
        .map_err(|err| err.to_string())?;
    if bytes.len() as u64 > MAX_UPDATE_DOWNLOAD_BYTES {
        return Err("download exceeds the maximum update size; discarded".into());
    }
    Ok(bytes)
}

/// Download the Setup asset for `update` into `dest_dir`, verify it against
/// the published `.sha256` sidecar, and only then publish it under its final
/// asset name. Every failure removes the temporary file and returns `Err`;
/// no unverified file is ever handed back.
pub fn download_and_verify_windows_update(
    update: &WindowsUpdate,
    dest_dir: &Path,
) -> Result<VerifiedDownload, String> {
    download_and_verify_with(update, dest_dir, fetch_url_bytes)
}

fn download_and_verify_with<F>(
    update: &WindowsUpdate,
    dest_dir: &Path,
    mut fetch: F,
) -> Result<VerifiedDownload, String>
where
    F: FnMut(&str) -> Result<Vec<u8>, String>,
{
    let setup_name = update.setup.name.trim();
    if setup_name.is_empty()
        || setup_name.contains(['/', '\\'])
        || !setup_name.to_ascii_lowercase().ends_with(".exe")
    {
        return Err(format!(
            "invalid Windows Setup asset name `{}`",
            update.setup.name
        ));
    }
    if update.checksum.name != format!("{setup_name}.sha256") {
        return Err(format!(
            "checksum asset `{}` does not belong to Setup asset {setup_name}",
            update.checksum.name
        ));
    }

    // Checksum first: a missing or malformed sidecar aborts before the
    // Setup asset is fetched, and no file is created on this path.
    let checksum_bytes = fetch(&update.checksum.browser_download_url).map_err(|err| {
        format!(
            "could not download SHA-256 checksum {}: {err}",
            update.checksum.name
        )
    })?;
    let checksum_text = String::from_utf8(checksum_bytes).map_err(|err| {
        format!(
            "SHA-256 checksum {} is not valid UTF-8: {err}",
            update.checksum.name
        )
    })?;
    let expected = parse_sha256_checksum_file(&checksum_text, setup_name)?;

    let setup_bytes = fetch(&update.setup.browser_download_url)
        .map_err(|err| format!("could not download Windows Setup asset {setup_name}: {err}"))?;
    if update.setup.size > 0 && setup_bytes.len() as u64 != update.setup.size {
        return Err(format!(
            "downloaded Setup asset {setup_name} has {} bytes, expected {}; download discarded",
            setup_bytes.len(),
            update.setup.size
        ));
    }

    fs::create_dir_all(dest_dir)
        .map_err(|err| format!("could not create {}: {err}", dest_dir.display()))?;
    let temp_path = dest_dir.join(format!(".{setup_name}.{}.tmp", std::process::id()));
    let cleanup = |path: &Path| {
        let _ = fs::remove_file(path);
    };
    if let Err(err) = fs::write(&temp_path, &setup_bytes) {
        cleanup(&temp_path);
        return Err(format!(
            "could not write downloaded Setup asset {setup_name}: {err}"
        ));
    }
    // Hash the bytes as written on disk, not the in-memory buffer.
    let actual = match verify_sha256_file(&temp_path, &expected) {
        Ok(actual) => actual,
        Err(err) => {
            cleanup(&temp_path);
            return Err(err);
        }
    };

    let final_path = dest_dir.join(setup_name);
    if final_path.exists()
        && let Err(err) = fs::remove_file(&final_path)
    {
        cleanup(&temp_path);
        return Err(format!(
            "could not replace previous download {}: {err}",
            final_path.display()
        ));
    }
    if let Err(err) = fs::rename(&temp_path, &final_path) {
        cleanup(&temp_path);
        return Err(format!(
            "could not publish verified Setup asset to {}: {err}",
            final_path.display()
        ));
    }
    Ok(VerifiedDownload {
        path: final_path,
        file_name: setup_name.to_string(),
        sha256: actual,
        bytes: setup_bytes.len() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sha256("abc")` — an independently known test vector.
    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const SETUP: &str = "involvex-term-Windows-0.2.0-Setup.exe";

    fn release_with_assets(assets: &[(&str, &str, u64)]) -> LatestRelease {
        LatestRelease {
            tag: "v0.2.0".into(),
            html_url: "https://github.com/involvex/involvex-term-rune/releases/tag/v0.2.0".into(),
            assets: assets
                .iter()
                .map(|(name, url, size)| ReleaseAsset {
                    name: (*name).to_string(),
                    browser_download_url: (*url).to_string(),
                    size: *size,
                })
                .collect(),
        }
    }

    fn windows_update() -> WindowsUpdate {
        select_windows_update(&release_with_assets(&[
            (SETUP, "https://example.test/setup.exe", 3),
            (
                "involvex-term-Windows-0.2.0-Setup.exe.sha256",
                "https://example.test/setup.exe.sha256",
                80,
            ),
        ]))
        .unwrap()
    }

    fn dir_entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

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
        assert!(parsed.assets.is_empty());
    }

    #[test]
    fn parse_rejects_missing_tag() {
        assert!(parse_latest_release(r#"{"html_url":"https://example"}"#).is_err());
    }

    #[test]
    fn parses_release_assets_with_size() {
        let parsed = parse_latest_release(
            r#"{"tag_name":"v0.2.0","html_url":"https://example.test/v0.2.0","assets":[
                {"name":"involvex-term-Windows-0.2.0-Setup.exe","browser_download_url":"https://example.test/setup.exe","size":21},
                {"name":"broken","size":1},
                {"name":"involvex-term-Windows-0.2.0-Setup.exe.sha256","browser_download_url":"https://example.test/setup.exe.sha256"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(parsed.assets.len(), 2);
        assert_eq!(parsed.assets[0].name, SETUP);
        assert_eq!(parsed.assets[0].size, 21);
        assert_eq!(parsed.assets[1].size, 0);
    }

    #[test]
    fn selects_exact_versioned_setup_and_checksum() {
        let update = windows_update();
        assert_eq!(update.tag, "v0.2.0");
        assert_eq!(update.setup.name, SETUP);
        assert_eq!(update.checksum.name, format!("{SETUP}.sha256"));
        assert_eq!(windows_setup_asset_name("v0.2.0"), SETUP);
        assert_eq!(windows_setup_asset_name("0.2.0"), SETUP);
    }

    #[test]
    fn select_rejects_missing_checksum_asset() {
        let release = release_with_assets(&[(SETUP, "https://example.test/setup.exe", 3)]);
        let err = select_windows_update(&release).unwrap_err();
        assert!(err.contains("missing the SHA-256 checksum asset"), "{err}");
    }

    #[test]
    fn select_rejects_missing_setup_asset() {
        let release = release_with_assets(&[(
            "involvex-term-Windows-0.2.0-Setup.exe.sha256",
            "https://example.test/setup.exe.sha256",
            80,
        )]);
        let err = select_windows_update(&release).unwrap_err();
        assert!(err.contains("has no Windows Setup asset"), "{err}");
    }

    #[test]
    fn select_rejects_non_https_asset_url() {
        let release = release_with_assets(&[
            (SETUP, "http://example.test/setup.exe", 3),
            (
                "involvex-term-Windows-0.2.0-Setup.exe.sha256",
                "https://example.test/setup.exe.sha256",
                80,
            ),
        ]);
        let err = select_windows_update(&release).unwrap_err();
        assert!(err.contains("https"), "{err}");
    }

    #[test]
    fn checksum_parser_accepts_published_formats() {
        // `sha256sum` two-space and binary-star forms, bare digest, `sha256:`
        // prefix, uppercase hex, surrounding blank lines.
        let two_space = format!("{ABC_SHA256}  {SETUP}\n");
        assert_eq!(
            parse_sha256_checksum_file(&two_space, SETUP).unwrap(),
            ABC_SHA256
        );
        let star = format!("{ABC_SHA256} *{SETUP}\n");
        assert_eq!(
            parse_sha256_checksum_file(&star, SETUP).unwrap(),
            ABC_SHA256
        );
        let bare = format!("\n{ABC_SHA256}\n");
        assert_eq!(
            parse_sha256_checksum_file(&bare, SETUP).unwrap(),
            ABC_SHA256
        );
        let prefixed = format!("sha256:{}  {SETUP}", ABC_SHA256.to_uppercase());
        assert_eq!(
            parse_sha256_checksum_file(&prefixed, SETUP).unwrap(),
            ABC_SHA256
        );
    }

    #[test]
    fn checksum_parser_finds_matching_line_among_many() {
        let content =
            format!("{ABC_SHA256}  involvex-term-explorer-0.2.0.msix\n{ABC_SHA256}  {SETUP}\n");
        assert_eq!(
            parse_sha256_checksum_file(&content, SETUP).unwrap(),
            ABC_SHA256
        );
    }

    #[test]
    fn checksum_parser_rejects_missing_invalid_and_wrong_file() {
        assert!(parse_sha256_checksum_file("", SETUP).is_err());
        assert!(parse_sha256_checksum_file("  \n\n", SETUP).is_err());
        assert!(parse_sha256_checksum_file("abcd", SETUP).is_err());
        let non_hex = format!("{}  {SETUP}", "z".repeat(64));
        assert!(parse_sha256_checksum_file(&non_hex, SETUP).is_err());
        let short = format!("{}  {SETUP}", &ABC_SHA256[..63]);
        assert!(parse_sha256_checksum_file(&short, SETUP).is_err());
        let wrong_file = format!("{ABC_SHA256}  involvex-term-windows-x64.exe\n");
        let err = parse_sha256_checksum_file(&wrong_file, SETUP).unwrap_err();
        assert!(err.contains("does not name"), "{err}");
    }

    #[test]
    fn verify_sha256_file_matches_known_vector() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("payload.bin");
        fs::write(&path, b"abc").unwrap();
        assert_eq!(verify_sha256_file(&path, ABC_SHA256).unwrap(), ABC_SHA256);
        assert_eq!(
            verify_sha256_file(&path, &ABC_SHA256.to_uppercase()).unwrap(),
            ABC_SHA256
        );
        let err = verify_sha256_file(&path, &"0".repeat(64)).unwrap_err();
        assert!(err.contains("SHA-256 mismatch"), "{err}");
        assert!(verify_sha256_file(&path, "not-hex").is_err());
        assert!(verify_sha256_file(&path, "").is_err());
    }

    #[test]
    fn download_verifies_and_publishes_final_file() {
        let dir = tempfile::tempdir().unwrap();
        let update = windows_update();
        let fetched: Vec<String> = Vec::new();
        let fetched = std::cell::RefCell::new(fetched);
        let checksum_text = format!("{ABC_SHA256}  {SETUP}\n");
        let result = download_and_verify_with(&update, dir.path(), |url| {
            fetched.borrow_mut().push(url.to_string());
            if url.ends_with(".sha256") {
                Ok(checksum_text.as_bytes().to_vec())
            } else {
                Ok(b"abc".to_vec())
            }
        })
        .unwrap();
        assert_eq!(result.file_name, SETUP);
        assert_eq!(result.sha256, ABC_SHA256);
        assert_eq!(result.bytes, 3);
        assert_eq!(fs::read(&result.path).unwrap(), b"abc");
        // Checksum is fetched before the Setup asset, and no temp file remains.
        assert_eq!(fetched.borrow().len(), 2);
        assert!(fetched.borrow()[0].ends_with(".sha256"));
        assert_eq!(dir_entries(dir.path()), vec![SETUP.to_string()]);
    }

    #[test]
    fn download_mismatch_aborts_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let update = windows_update();
        let wrong = "0".repeat(64);
        let checksum_text = format!("{wrong}  {SETUP}\n");
        let err = download_and_verify_with(&update, dir.path(), |url| {
            if url.ends_with(".sha256") {
                Ok(checksum_text.as_bytes().to_vec())
            } else {
                Ok(b"abc".to_vec())
            }
        })
        .unwrap_err();
        assert!(err.contains("SHA-256 mismatch"), "{err}");
        assert!(dir_entries(dir.path()).is_empty());
    }

    #[test]
    fn download_missing_checksum_aborts_before_fetching_setup() {
        let dir = tempfile::tempdir().unwrap();
        let update = windows_update();
        let mut fetched_setup = false;
        let err = download_and_verify_with(&update, dir.path(), |url| {
            if url.ends_with(".sha256") {
                Ok(Vec::new())
            } else {
                fetched_setup = true;
                Ok(b"abc".to_vec())
            }
        })
        .unwrap_err();
        assert!(err.contains("missing SHA-256 checksum"), "{err}");
        assert!(!fetched_setup);
        assert!(dir_entries(dir.path()).is_empty());
    }

    #[test]
    fn download_invalid_checksum_format_aborts_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let update = windows_update();
        let err = download_and_verify_with(&update, dir.path(), |url| {
            if url.ends_with(".sha256") {
                Ok(b"not-a-digest  involvex-term-Windows-0.2.0-Setup.exe\n".to_vec())
            } else {
                Ok(b"abc".to_vec())
            }
        })
        .unwrap_err();
        assert!(err.contains("invalid SHA-256 checksum"), "{err}");
        assert!(dir_entries(dir.path()).is_empty());
    }

    #[test]
    fn download_checksum_for_other_file_aborts_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let update = windows_update();
        let checksum_text = format!("{ABC_SHA256}  involvex-term-windows-x64.exe\n");
        let err = download_and_verify_with(&update, dir.path(), |url| {
            if url.ends_with(".sha256") {
                Ok(checksum_text.as_bytes().to_vec())
            } else {
                Ok(b"abc".to_vec())
            }
        })
        .unwrap_err();
        assert!(err.contains("does not name"), "{err}");
        assert!(dir_entries(dir.path()).is_empty());
    }

    #[test]
    fn download_setup_fetch_failure_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let update = windows_update();
        let checksum_text = format!("{ABC_SHA256}  {SETUP}\n");
        let err = download_and_verify_with(&update, dir.path(), |url| {
            if url.ends_with(".sha256") {
                Ok(checksum_text.as_bytes().to_vec())
            } else {
                Err("connection reset".into())
            }
        })
        .unwrap_err();
        assert!(
            err.contains("could not download Windows Setup asset"),
            "{err}"
        );
        assert!(dir_entries(dir.path()).is_empty());
    }

    #[test]
    fn download_size_mismatch_aborts_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        // Asset advertises 99 bytes but the fetch returns 3.
        let release = release_with_assets(&[
            (SETUP, "https://example.test/setup.exe", 99),
            (
                "involvex-term-Windows-0.2.0-Setup.exe.sha256",
                "https://example.test/setup.exe.sha256",
                80,
            ),
        ]);
        let update = select_windows_update(&release).unwrap();
        let checksum_text = format!("{ABC_SHA256}  {SETUP}\n");
        let err = download_and_verify_with(&update, dir.path(), |url| {
            if url.ends_with(".sha256") {
                Ok(checksum_text.as_bytes().to_vec())
            } else {
                Ok(b"abc".to_vec())
            }
        })
        .unwrap_err();
        assert!(err.contains("download discarded"), "{err}");
        assert!(dir_entries(dir.path()).is_empty());
    }

    #[test]
    fn download_replaces_previous_verified_file() {
        let dir = tempfile::tempdir().unwrap();
        let update = windows_update();
        let checksum_text = format!("{ABC_SHA256}  {SETUP}\n");
        let fetch = |url: &str| {
            if url.ends_with(".sha256") {
                Ok(checksum_text.as_bytes().to_vec())
            } else {
                Ok(b"abc".to_vec())
            }
        };
        download_and_verify_with(&update, dir.path(), fetch).unwrap();
        let second = download_and_verify_with(&update, dir.path(), fetch).unwrap();
        assert_eq!(fs::read(&second.path).unwrap(), b"abc");
        assert_eq!(dir_entries(dir.path()), vec![SETUP.to_string()]);
    }
}
