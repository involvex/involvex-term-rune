# Explorer command (Win11 modern menu)

Sparse-package shell extension so **Open in involvex-term** appears in the
Windows 11 top-level Explorer context menu (not only under “Show more options”).

Identity (`dev.involvex.term.explorer`), Publisher (`CN=involvex`), and CLSID
(`A1B2C3D4-E5F6-7890-ABCD-EF1234567890`) match the Electron sibling. The DLL
launches `involvex-term.exe` beside itself, so Rune and Electron installs stay
interchangeable; last external-location registration wins. Drive roots stay on
classic HKCU verbs — the Win11 schema has no Drive ItemType.

## Build (Windows + VS Build Tools + Windows SDK)

```powershell
pwsh -File scripts/build-explorer-command.ps1
```

Outputs under `native/explorer-command/out/`:

- `InvolvexTermExplorerCommand.dll`
- `InvolvexTermExplorerCommand.msix` (unsigned sparse package unless signed)
- `AppxManifest.xml` + `Assets/`

Optional signing: set `INVOLVEX_SIGN_PFX` (a `.pfx` path, or a base64 blob)
and `INVOLVEX_SIGN_PASSWORD` before the script runs `signtool`. The password
is expanded from the environment inside a temp `.bat`; it is never passed on
argv or logged.

## Install

Classic HKCU verbs remain the default (Settings → Window on the portable exe,
or the Inno installer). Modern registration:

```powershell
Add-AppxPackage -Path InvolvexTermExplorerCommand.msix -ExternalLocation <install-dir>
```

Unsigned packages need Developer Mode (or a trusted cert). The Inno setup
exe registers the sparse package best-effort and always writes the classic
HKCU verbs as fallback.
