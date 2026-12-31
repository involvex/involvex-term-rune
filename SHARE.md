# Share draft

## Audience
People who copy from remote shells or Neovim and want the terminal to reach the local clipboard without silently exposing it.

## Announcement
Involvex Term’s Rune desktop can now honor OSC 52 clipboard requests when Settings → Terminal → Allow programs to use the clipboard is on. The setting is off by default. When it is on, a program may write the clipboard (stores also enter clipboard history) and every clipboard read asks first. Deny or Escape sends nothing back. Repo: https://github.com/involvex/involvex-term-rune
People who keep several shells open and want each tab to be easy to tell apart.

## Prompt marks
People who run long sessions and want to jump back to the previous command the way Windows Terminal and VS Code do.

Involvex Term’s Rune desktop now records OSC 133 and OSC 633 prompt marks. `Ctrl+Shift+Up` and `Ctrl+Shift+Down` jump to the previous or next prompt in the focused pane and paint that command block. `Ctrl+Shift+M` plants a mark when the shell does not emit integration sequences. Command text from OSC 633 `E` still feeds shell memory. Try it with a VS Code-style shell integration script, or plant marks by hand. Repo: https://github.com/involvex/involvex-term-rune

## Free channels (pick one)
- GitHub README / Discussions / release notes
- Relevant Discord or forum (no spam)
- Personal social post (human posts this)

## Do not
- Paid ads, boosts, or new SaaS accounts
- Cold-message strangers at scale
