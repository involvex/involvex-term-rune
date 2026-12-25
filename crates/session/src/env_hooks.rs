//! Opt-in agent env injected on PTY spawn.

use crate::git::{GitStatus, get_remote_url};
use crate::settings::AgentEnvHooks;
use serde_json::json;

pub fn build_env_hooks(
    opts: &AgentEnvHooks,
    pane_id: &str,
    cwd: &str,
    version: &str,
    git: Option<&GitStatus>,
) -> Vec<(String, String)> {
    if !opts.enabled {
        return Vec::new();
    }
    let version = if version.trim().is_empty() {
        "0.0.0"
    } else {
        version.trim()
    };
    let mut env = vec![
        ("TERM_PROGRAM".into(), "involvex-term".into()),
        ("TERM_PROGRAM_VERSION".into(), version.into()),
        ("INVOLVEX_TERM".into(), "1".into()),
        ("INVOLVEX_TERM_VERSION".into(), version.into()),
        ("INVOLVEX_TERM_PANE_ID".into(), pane_id.into()),
        ("INVOLVEX_TERM_CWD".into(), cwd.into()),
    ];
    let mut git_payload = serde_json::Value::Null;
    if opts.include_git
        && let Some(g) = git
        && let Some(root) = g.repo_root.as_deref()
    {
        let remote = get_remote_url(cwd, "origin");
        env.push(("INVOLVEX_TERM_GIT_ROOT".into(), root.into()));
        env.push(("INVOLVEX_TERM_GIT_BRANCH".into(), g.branch.clone()));
        env.push((
            "INVOLVEX_TERM_GIT_DIRTY".into(),
            if g.is_dirty { "1" } else { "0" }.into(),
        ));
        env.push(("INVOLVEX_TERM_GIT_AHEAD".into(), g.ahead.to_string()));
        env.push(("INVOLVEX_TERM_GIT_BEHIND".into(), g.behind.to_string()));
        env.push(("INVOLVEX_TERM_GIT_STAGED".into(), g.staged.to_string()));
        env.push(("INVOLVEX_TERM_GIT_UNSTAGED".into(), g.unstaged.to_string()));
        env.push((
            "INVOLVEX_TERM_GIT_UNTRACKED".into(),
            g.untracked.to_string(),
        ));
        env.push(("INVOLVEX_TERM_GIT_STASH".into(), g.stash_count.to_string()));
        if let Some(r) = remote.as_deref().filter(|s| !s.is_empty()) {
            env.push(("INVOLVEX_TERM_GIT_REMOTE".into(), r.into()));
        }
        git_payload = json!({
            "root": root,
            "branch": g.branch,
            "dirty": g.is_dirty,
            "ahead": g.ahead,
            "behind": g.behind,
            "staged": g.staged,
            "unstaged": g.unstaged,
            "untracked": g.untracked,
            "stash": g.stash_count,
            "remote": remote,
        });
    }
    let context = json!({
        "v": 1,
        "program": "involvex-term",
        "version": version,
        "paneId": pane_id,
        "cwd": cwd,
        "git": git_payload,
    });
    env.push(("INVOLVEX_TERM_CONTEXT".into(), context.to_string()));
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_hooks_emit_nothing() {
        let opts = AgentEnvHooks {
            enabled: false,
            include_git: true,
        };
        assert!(build_env_hooks(&opts, "p1", "D:/repos", "0.1.0", None).is_empty());
    }

    #[test]
    fn enabled_hooks_include_pane_and_cwd() {
        let opts = AgentEnvHooks {
            enabled: true,
            include_git: false,
        };
        let env = build_env_hooks(&opts, "p1", "D:/repos", "0.1.0", None);
        assert!(
            env.iter()
                .any(|(k, v)| k == "INVOLVEX_TERM_PANE_ID" && v == "p1")
        );
        assert!(
            env.iter()
                .any(|(k, v)| k == "INVOLVEX_TERM_CWD" && v == "D:/repos")
        );
        assert!(env.iter().any(|(k, _)| k == "INVOLVEX_TERM_CONTEXT"));
    }
}
