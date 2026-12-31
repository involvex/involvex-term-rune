# Bundled ConPTY

Windows inbox ConPTY (`kernel32`) consumes OSC 52 itself: it may write the
system clipboard and it drops clipboard queries, so the terminal never sees a
read. This folder vendors Microsoft's redistributable host from
`Microsoft.Windows.Console.ConPTY` 1.25.261218001 (MIT,
https://github.com/microsoft/terminal):

- `conpty.dll`
- `x64/OpenConsole.exe`

The vendored `portable-pty` loads this pair from beside the desktop exe, or
from this folder while developing. Both files must stay together; a lone
`conpty.dll` falls back to inbox conhost.
