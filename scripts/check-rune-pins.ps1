# Fail if rune, rune-kit, rune-theme-opencode, and [patch.crates-io] are not
# on one git URL + rev. Cargo treats each URL/rev pair as a different source.

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$cargoToml = Join-Path $root "Cargo.toml"
$cargoLock = Join-Path $root "Cargo.lock"

if (-not (Test-Path $cargoToml)) {
    Write-Error "Cargo.toml not found at $cargoToml"
}

$text = Get-Content -Raw -Path $cargoToml
$pattern = '(?m)^(?:rune|rune-kit|rune-theme-opencode|naga|parley_engine|sctk-adwaita|wgpu-hal|winit)\s*=\s*\{[^}]*git\s*=\s*"([^"]+)"[^}]*rev\s*=\s*"([^"]+)"'
$matches = [regex]::Matches($text, $pattern)

if ($matches.Count -lt 8) {
    Write-Error "Expected at least 8 pinned rune git entries in Cargo.toml, found $($matches.Count)."
}

$urls = $matches | ForEach-Object { $_.Groups[1].Value } | Select-Object -Unique
$revs = $matches | ForEach-Object { $_.Groups[2].Value } | Select-Object -Unique

if (@($urls).Count -ne 1) {
    Write-Error "Rune pin URLs differ: $($urls -join ', ')"
}
if (@($revs).Count -ne 1) {
    Write-Error "Rune pin revs differ: $($revs -join ', ')"
}

$url = @($urls)[0]
$rev = @($revs)[0]

if ($url -ne "https://github.com/anomalyco/rune") {
    Write-Error "Unexpected rune git URL: $url"
}
if ($rev -notmatch '^[0-9a-f]{40}$') {
    Write-Error "Rune rev is not a 40-char git SHA: $rev"
}

if (Test-Path $cargoLock) {
    $lock = Get-Content -Raw -Path $cargoLock
    $lockNeedle = "git+${url}?rev=${rev}#${rev}"
    if ($lock -notlike "*$lockNeedle*") {
        Write-Error "Cargo.lock does not contain pinned rune source $lockNeedle"
    }
}

Write-Output "Rune pins OK: $url @ $rev"
