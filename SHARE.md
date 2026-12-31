# Share draft

## Audience
People who run long sessions and want to jump back to the previous command the way Windows Terminal and VS Code do.

## Announcement
Involvex Term’s Rune desktop now records OSC 133 and OSC 633 prompt marks. Built-in PowerShell, bash, zsh, and WSL profiles emit those marks, so `Ctrl+Shift+Up` and `Ctrl+Shift+Down` jump to the previous or next prompt in the focused pane without an extra shell-integration script. `Ctrl+Shift+M` still plants a mark by hand. Command text from OSC 633 `E`, or from the typed line when `E` is missing, feeds shell memory. Repo: https://github.com/involvex/involvex-term-rune

## OSC 52 clipboard
People who copy from remote shells or Neovim and want the terminal to reach the local clipboard without silently exposing it.

Involvex Term’s Rune desktop can now honor OSC 52 clipboard requests when Settings → Terminal → Allow programs to use the clipboard is on. The setting is off by default. When it is on, a program may write the clipboard (stores also enter clipboard history) and every clipboard read asks first. Deny or Escape sends nothing back. Repo: https://github.com/involvex/involvex-term-rune

## Free channels (pick one)
- GitHub README / Discussions / release notes
- Relevant Discord or forum (no spam)
- Personal social post (human posts this)

## Do not
- Paid ads, boosts, or new SaaS accounts
- Cold-message strangers at scale
