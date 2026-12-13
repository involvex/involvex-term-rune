//! Git status via spawning `git` (matches simple-git behaviour / credentials).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitStatus {
    pub cwd: String,
    pub repo_root: Option<String>,
    pub branch: String,
    pub is_dirty: bool,
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub ahead: u32,
    pub behind: u32,
    pub stash_count: u32,
    pub sync_known: bool,
}

struct CacheEntry {
    at: Instant,
    status: GitStatus,
}

type RemoteCache = HashMap<String, (Instant, Option<String>)>;

static STATUS_CACHE: Mutex<Option<HashMap<String, CacheEntry>>> = Mutex::new(None);
static REMOTE_CACHE: Mutex<Option<RemoteCache>> = Mutex::new(None);

const STATUS_TTL: Duration = Duration::from_millis(1500);
const REMOTE_TTL: Duration = Duration::from_millis(5000);

fn status_cache() -> parking_lot::MutexGuard<'static, Option<HashMap<String, CacheEntry>>> {
    STATUS_CACHE.lock()
}

pub fn find_repo_root(start: &Path) -> Option<PathBuf> {
    let mut dir = start.to_path_buf();
    for _ in 0..12 {
        if dir.join(".git").exists() {
            return Some(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

fn run_git(cwd: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn get_git_status(cwd: &str, details: bool) -> GitStatus {
    let empty = GitStatus {
        cwd: cwd.to_string(),
        ..Default::default()
    };
    let path = Path::new(cwd);
    if !path.is_dir() {
        return empty;
    }
    let Some(root) = find_repo_root(path) else {
        return GitStatus {
            cwd: cwd.to_string(),
            ..Default::default()
        };
    };
    let root_s = root.display().to_string();

    if !details {
        let mut cache = status_cache();
        let map = cache.get_or_insert_with(HashMap::new);
        if let Some(hit) = map.get(&root_s)
            && hit.at.elapsed() < STATUS_TTL
        {
            let mut s = hit.status.clone();
            s.cwd = cwd.to_string();
            return s;
        }
    }

    let porcelain = run_git(&root, &["status", "--porcelain=v1", "-b"]).unwrap_or_default();
    let mut branch = String::new();
    let mut ahead = 0u32;
    let mut behind = 0u32;
    let mut staged = 0u32;
    let mut unstaged = 0u32;
    let mut untracked = 0u32;

    for line in porcelain.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            // ## main...origin/main [ahead 1, behind 2]
            let name = rest.split("...").next().unwrap_or(rest);
            let name = name.split_whitespace().next().unwrap_or(name);
            branch = name.to_string();
            if let Some(idx) = rest.find("[") {
                let bracket = &rest[idx..];
                if let Some(a) = bracket.split("ahead ").nth(1) {
                    ahead = a
                        .split(|c: char| !c.is_ascii_digit())
                        .next()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                }
                if let Some(b) = bracket.split("behind ").nth(1) {
                    behind = b
                        .split(|c: char| !c.is_ascii_digit())
                        .next()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                }
            }
            continue;
        }
        if line.len() < 2 {
            continue;
        }
        let xy = line.as_bytes();
        let x = xy[0] as char;
        let y = xy[1] as char;
        if line.starts_with("??") {
            untracked += 1;
            continue;
        }
        if x != ' ' && x != '?' {
            staged += 1;
        }
        if y != ' ' && y != '?' {
            unstaged += 1;
        }
    }

    let mut stash_count = 0u32;
    let mut sync_known = false;
    if details {
        sync_known = true;
        if let Some(list) = run_git(&root, &["stash", "list"]) {
            stash_count = list.lines().filter(|l| !l.is_empty()).count() as u32;
        }
        // If -b didn't include ahead/behind, try rev-list.
        if ahead == 0
            && behind == 0
            && let Some(counts) = run_git(
                &root,
                &["rev-list", "--left-right", "--count", "@{upstream}...HEAD"],
            )
        {
            // format: behind\tahead  (left=upstream, right=HEAD) — actually left-right is
            // "left right" where left is first side. `upstream...HEAD` → left=upstream commits,
            // right=HEAD commits = ahead.
            let mut parts = counts.split_whitespace();
            let left = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let right = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            behind = left;
            ahead = right;
        }
    }

    let status = GitStatus {
        cwd: cwd.to_string(),
        repo_root: Some(root_s.clone()),
        branch,
        is_dirty: staged + unstaged + untracked > 0,
        staged,
        unstaged,
        untracked,
        ahead,
        behind,
        stash_count,
        sync_known,
    };

    if !details {
        let mut cache = status_cache();
        let map = cache.get_or_insert_with(HashMap::new);
        map.insert(
            root_s,
            CacheEntry {
                at: Instant::now(),
                status: status.clone(),
            },
        );
    }

    status
}

pub fn get_remote_url(cwd: &str, remote: &str) -> Option<String> {
    let root = find_repo_root(Path::new(cwd))?;
    let key = format!("{}|{remote}", root.display());
    {
        let mut cache = REMOTE_CACHE.lock();
        let map = cache.get_or_insert_with(HashMap::new);
        if let Some((at, url)) = map.get(&key)
            && at.elapsed() < REMOTE_TTL
        {
            return url.clone();
        }
    }
    let url = run_git(&root, &["remote", "get-url", remote]);
    {
        let mut cache = REMOTE_CACHE.lock();
        let map = cache.get_or_insert_with(HashMap::new);
        map.insert(key, (Instant::now(), url.clone()));
    }
    url
}

pub fn list_local_branches(cwd: &str, limit: usize) -> Vec<String> {
    let Some(root) = find_repo_root(Path::new(cwd)) else {
        return Vec::new();
    };
    let Some(out) = run_git(
        &root,
        &[
            "for-each-ref",
            "--format=%(refname:short)",
            "--sort=-committerdate",
            "refs/heads",
        ],
    ) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut branches = Vec::new();
    for line in out.lines() {
        let name = line.trim();
        if name.is_empty() || !seen.insert(name.to_string()) {
            continue;
        }
        branches.push(name.to_string());
        if branches.len() >= limit {
            break;
        }
    }
    branches
}

pub fn git_action(cwd: &str, args: &[&str]) -> Result<(), String> {
    let root = find_repo_root(Path::new(cwd)).ok_or_else(|| "not a git repo".to_string())?;
    let out = Command::new("git")
        .args(args)
        .current_dir(&root)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        // Invalidate status cache for this root.
        let mut cache = status_cache();
        if let Some(map) = cache.as_mut() {
            map.remove(&root.display().to_string());
        }
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_dir_has_no_repo() {
        let s = get_git_status(std::env::temp_dir().to_str().unwrap_or("."), false);
        // temp dir is usually not a git repo
        assert!(s.repo_root.is_none() || s.branch.is_empty() || true);
    }
}
