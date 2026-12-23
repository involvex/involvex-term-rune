# Fail if rune, rune-kit, rune-theme-opencode, and any remaining
# [patch.crates-io] git entries are not on one git URL + rev.
# Cargo treats each URL/rev pair as a different source.

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$cargoToml = Join-Path $root "Cargo.toml"
$cargoLock = Join-Path $root "Cargo.lock"
$pinJson = Join-Path $root ".rune-pin.json"

if (-not (Test-Path $cargoToml)) {
    Write-Error "Cargo.toml not found at $cargoToml"
}

$text = Get-Content -Raw -Path $cargoToml
$corePattern = '(?m)^(?:rune|rune-kit|rune-theme-opencode)\s*=\s*\{[^}]*git\s*=\s*"([^"]+)"[^}]*rev\s*=\s*"([^"]+)"'
$coreMatches = [regex]::Matches($text, $corePattern)

if ($coreMatches.Count -lt 3) {
    Write-Error "Expected rune, rune-kit, and rune-theme-opencode git pins in Cargo.toml, found $($coreMatches.Count)."
}

$patchSection = [regex]::Match($text, '(?ms)^\[patch\.crates-io\]\s*(.*?)(?=^\[|\z)')
$patchMatches = @()
if ($patchSection.Success) {
    $patchPattern = '(?m)^([A-Za-z0-9_-]+)\s*=\s*\{[^}]*git\s*=\s*"([^"]+)"[^}]*rev\s*=\s*"([^"]+)"'
    $patchMatches = [regex]::Matches($patchSection.Groups[1].Value, $patchPattern)
}

$requiredPatches = @()
if (Test-Path $pinJson) {
    $pin = Get-Content -Raw -Path $pinJson | ConvertFrom-Json
    if ($pin.required_patches) {
        $requiredPatches = @($pin.required_patches)
    }
}

$actualPatches = @($patchMatches | ForEach-Object { $_.Groups[1].Value })
$missing = @($requiredPatches | Where-Object { $actualPatches -notcontains $_ })
$extra = @($actualPatches | Where-Object { $requiredPatches -notcontains $_ })
if ($missing.Count -gt 0) {
    Write-Error "Missing [patch.crates-io] entries required by .rune-pin.json: $($missing -join ', ')"
}
if ($extra.Count -gt 0) {
    Write-Error "Stale [patch.crates-io] entries not listed in .rune-pin.json: $($extra -join ', ')"
}

$urls = @($coreMatches | ForEach-Object { $_.Groups[1].Value })
$revs = @($coreMatches | ForEach-Object { $_.Groups[2].Value })
if ($patchMatches.Count -gt 0) {
    $urls += @($patchMatches | ForEach-Object { $_.Groups[2].Value })
    $revs += @($patchMatches | ForEach-Object { $_.Groups[3].Value })
}
$urls = $urls | Select-Object -Unique
$revs = $revs | Select-Object -Unique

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

if (Test-Path $pinJson) {
    $pin = Get-Content -Raw -Path $pinJson | ConvertFrom-Json
    if ($pin.repo -and $pin.repo -ne $url) {
        Write-Error ".rune-pin.json repo $($pin.repo) does not match Cargo.toml $url"
    }
    if ($pin.rev -and $pin.rev -ne $rev) {
        Write-Error ".rune-pin.json rev $($pin.rev) does not match Cargo.toml $rev"
    }
}

if (Test-Path $cargoLock) {
    $lock = Get-Content -Raw -Path $cargoLock
    $lockNeedle = "git+${url}?rev=${rev}#${rev}"
    if ($lock -notlike "*$lockNeedle*") {
        Write-Error "Cargo.lock does not contain pinned rune source $lockNeedle"
    }
}

Write-Output "Rune pins OK: $url @ $rev"
