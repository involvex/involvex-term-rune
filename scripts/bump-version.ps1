#!/usr/bin/env pwsh
<#
.SYNOPSIS
  Set the workspace crate version.

.PARAMETER Version
  Semver without a leading v (e.g. 0.1.0).
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Version
)

$ErrorActionPreference = "Stop"

$normalized = $Version.Trim()
if ($normalized.StartsWith("v") -or $normalized.StartsWith("V")) {
    $normalized = $normalized.Substring(1)
}
if ($normalized -notmatch '^\d+\.\d+\.\d+$') {
    Write-Error "Version must look like 0.1.2 (got: $Version)"
}

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$cargoToml = Join-Path $root "Cargo.toml"
$toml = Get-Content -Raw -LiteralPath $cargoToml
if ($toml -notmatch '(?ms)\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"') {
    Write-Error "Could not read [workspace.package].version from Cargo.toml"
}

$updated = [regex]::Replace(
    $toml,
    '(?ms)(\[workspace\.package\][^\[]*?^version\s*=\s*")[^"]+(")',
    "`${1}$normalized`${2}",
    1
)
if ($updated -eq $toml -and $Matches[1] -ne $normalized) {
    Write-Error "Failed to write [workspace.package].version in Cargo.toml"
}

$utf8 = New-Object System.Text.UTF8Encoding $false
[System.IO.File]::WriteAllText($cargoToml, $updated, $utf8)

$crateTomls = @(
    "crates/app/Cargo.toml",
    "crates/desktop/Cargo.toml",
    "crates/term/Cargo.toml",
    "crates/session/Cargo.toml"
)
foreach ($relative in $crateTomls) {
    $path = Join-Path $root $relative
    $crate = Get-Content -Raw -LiteralPath $path
    if ($crate -match '(?m)^version\.workspace\s*=\s*true\s*$') {
        continue
    }
    if ($crate -notmatch '(?m)^version\s*=\s*"[^"]+"') {
        Write-Error "Could not read version from $relative"
    }
    $rewritten = [regex]::Replace($crate, '(?m)^version\s*=\s*"[^"]+"', "version = `"$normalized`"", 1)
    [System.IO.File]::WriteAllText($path, $rewritten, $utf8)
}

Write-Host "Workspace version set to $normalized"
