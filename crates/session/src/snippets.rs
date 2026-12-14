//! Built-in command-snippet templates for the palette (“Add snippet: …”).

use crate::settings::CommandSnippet;
use std::collections::HashSet;

/// Built-in palette templates — add to user snippets without auto-run.
pub fn snippet_templates() -> Vec<CommandSnippet> {
    vec![
        tpl("tpl-git-status", "Git status", "git status"),
        tpl("tpl-git-pull", "Git pull", "git pull --ff-only"),
        tpl("tpl-git-push", "Git push", "git push"),
        tpl("tpl-bun-install", "Bun install", "bun install"),
        tpl("tpl-bun-test", "Bun test", "bun test"),
        tpl("tpl-bun-dev", "Bun dev", "bun run dev"),
        tpl("tpl-opencode", "OpenCode", "opencode"),
        tpl("tpl-docker-ps", "Docker ps", "docker ps"),
        tpl("tpl-ls-unix", "List directory (bash)", "ls -la"),
        tpl(
            "tpl-ls-pwsh",
            "List directory (PowerShell)",
            "Get-ChildItem",
        ),
    ]
}

fn tpl(id: &str, name: &str, command: &str) -> CommandSnippet {
    CommandSnippet {
        id: id.into(),
        name: name.into(),
        command: command.into(),
        send_enter: false,
    }
}

/// Palette command id — distinct from `cmd:snippet-*` run entries.
pub fn snippet_template_palette_id(template_id: &str) -> String {
    format!("cmd:add-snippet-template-{template_id}")
}

pub fn snippet_template_already_present(
    snippets: &[CommandSnippet],
    template: &CommandSnippet,
) -> bool {
    snippets.iter().any(|s| {
        s.id == template.id
            || s.id.starts_with(&format!("{}-copy", template.id))
            || (s.command == template.command && s.name == template.name)
    })
}

pub fn snippet_templates_for_palette(snippets: &[CommandSnippet]) -> Vec<CommandSnippet> {
    snippet_templates()
        .into_iter()
        .filter(|t| !snippet_template_already_present(snippets, t))
        .collect()
}

/// Copy template fields; new id when the template id is already taken.
pub fn template_to_snippet(
    template: &CommandSnippet,
    existing_ids: &HashSet<String>,
) -> CommandSnippet {
    let mut id = template.id.clone();
    if existing_ids.contains(&id) {
        id = format!("{}-copy", template.id);
        let mut n = 2;
        while existing_ids.contains(&id) {
            id = format!("{}-copy-{n}", template.id);
            n += 1;
        }
    }
    CommandSnippet {
        id,
        name: template.name.clone(),
        command: template.command.clone(),
        send_enter: template.send_enter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_already_present_by_command_and_name() {
        let existing = vec![tpl("user-1", "Git status", "git status")];
        let avail = snippet_templates_for_palette(&existing);
        assert!(!avail.iter().any(|t| t.id == "tpl-git-status"));
        assert!(avail.iter().any(|t| t.id == "tpl-git-pull"));
    }

    #[test]
    fn filters_by_template_id_and_copy_prefix() {
        let existing = vec![tpl("tpl-bun-dev", "Bun dev", "bun run dev")];
        assert!(snippet_template_already_present(
            &existing,
            &tpl("tpl-bun-dev", "Bun dev", "bun run dev")
        ));
        let with_copy = vec![tpl("tpl-docker-ps-copy", "Docker ps", "docker ps")];
        assert!(snippet_template_already_present(
            &with_copy,
            &tpl("tpl-docker-ps", "Docker ps", "docker ps")
        ));
    }

    #[test]
    fn template_to_snippet_avoids_id_clash() {
        let mut ids = HashSet::new();
        ids.insert("tpl-opencode".into());
        let snip = template_to_snippet(&tpl("tpl-opencode", "OpenCode", "opencode"), &ids);
        assert_eq!(snip.id, "tpl-opencode-copy");
        ids.insert(snip.id.clone());
        let again = template_to_snippet(&tpl("tpl-opencode", "OpenCode", "opencode"), &ids);
        assert_eq!(again.id, "tpl-opencode-copy-2");
    }

    #[test]
    fn palette_id_prefix() {
        assert_eq!(
            snippet_template_palette_id("tpl-git-status"),
            "cmd:add-snippet-template-tpl-git-status"
        );
    }
}
