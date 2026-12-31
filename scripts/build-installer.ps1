#!/usr/bin/env pwsh
<#
.SYNOPSIS
  Build the Windows setup exe and sparse Explorer MSIX.

.DESCRIPTION
  Builds (unless -SkipCargoBuild) the release desktop binary, the
  IExplorerCommand DLL + sparse MSIX, then compiles installer/windows/involvex-term.iss.
  Optional signing when INVOLVEX_SIGN_PFX is set (path or base64).

.PARAMETER Version
  3-part version. Defaults to [workspace.package].version in Cargo.toml.

.PARAMETER SkipCargoBuild
  Reuse target/release/involvex-term.exe instead of running cargo.

.PARAMETER OutputDir
  Directory for the setup exe, standalone MSIX, and sha256 files.
  Defaults to dist/installer.
#>
[CmdletBinding()]
param(
    [string]$Version,
    [switch]$SkipCargoBuild,
    [string]$OutputDir
)

$ErrorActionPreference = "Stop"

if ($env:OS -ne "Windows_NT") {
    Write-Error "build-installer.ps1 is Windows-only."
}

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location -LiteralPath $root

function Get-WorkspaceVersion {
    $toml = Get-Content -Raw -LiteralPath (Join-Path $root "Cargo.toml")
    if ($toml -notmatch '(?ms)\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"') {
        Write-Error "Could not read [workspace.package].version from Cargo.toml"
    }
    return $Matches[1]
}

function Get-CargoTargetDir {
    $json = & cargo metadata --format-version 1 --no-deps --locked
    if ($LASTEXITCODE -ne 0) {
        Write-Error "cargo metadata failed with exit code $LASTEXITCODE"
    }
    $meta = $json | ConvertFrom-Json
    if ([string]::IsNullOrWhiteSpace($meta.target_directory)) {
        Write-Error "cargo metadata did not report target_directory"
    }
    return $meta.target_directory
}

function ConvertTo-ReleaseVersion {
    param([string]$Value)
    $normalized = $Value.Trim()
    if ($normalized.StartsWith("v") -or $normalized.StartsWith("V")) {
        $normalized = $normalized.Substring(1)
    }
    if ($normalized -notmatch '^\d+\.\d+\.\d+$') {
        Write-Error "Version must look like 0.1.0 (got: $Value)"
    }
    return $normalized
}

function Find-Iscc {
    $candidates = @(
        (Get-Command iscc -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
        (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
        (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")
    )
    foreach ($candidate in $candidates) {
        if ([string]::IsNullOrWhiteSpace($candidate)) {
            continue
        }
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return $candidate
        }
    }
    Write-Error "ISCC.exe (Inno Setup 6) not found. Install Inno Setup 6 and ensure iscc is on PATH."
}

function Find-KitExe {
    param([string]$Basename)

    $roots = @(
        (Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"),
        (Join-Path $env:ProgramFiles "Windows Kits\10\bin")
    )
    foreach ($kitRoot in $roots) {
        if (-not (Test-Path -LiteralPath $kitRoot -PathType Container)) {
            continue
        }
        $versions = @(Get-ChildItem -LiteralPath $kitRoot -Directory |
            Where-Object { $_.Name -match '^\d+\.' } |
            Sort-Object Name -Descending)
        foreach ($ver in $versions) {
            $candidate = Join-Path $ver.FullName (Join-Path "x64" $Basename)
            if ((Test-Path -LiteralPath $candidate -PathType Leaf) -and
                ([System.IO.Path]::GetFileName($candidate) -eq $Basename)) {
                return $candidate
            }
        }
    }
    return $null
}

function Resolve-SignPfx {
    $raw = $env:INVOLVEX_SIGN_PFX
    if ([string]::IsNullOrWhiteSpace($raw)) {
        return $null
    }
    $trimmed = $raw.Trim()
    if ((Test-Path -LiteralPath $trimmed -PathType Leaf) -and
        ([System.IO.Path]::GetExtension($trimmed).ToLowerInvariant() -eq ".pfx")) {
        return @{
            Path      = [System.IO.Path]::GetFullPath($trimmed)
            Temporary = $false
        }
    }
    $tempPath = Join-Path $env:TEMP ("involvex-sign-" + [guid]::NewGuid().ToString() + ".pfx")
    try {
        [System.IO.File]::WriteAllBytes($tempPath, [Convert]::FromBase64String($trimmed))
    }
    catch {
        Write-Error "INVOLVEX_SIGN_PFX is neither a .pfx path nor valid base64."
    }
    return @{
        Path      = $tempPath
        Temporary = $true
    }
}

function Invoke-OptionalSign {
    param(
        [Parameter(Mandatory = $true)]
        [string]$FileToSign
    )
    $pfx = Resolve-SignPfx
    if (-not $pfx) {
        Write-Host "[installer] unsigned (set INVOLVEX_SIGN_PFX to sign)"
        return
    }
    $signTool = Find-KitExe -Basename "signtool.exe"
    if (-not $signTool) {
        Write-Warning "[installer] signtool missing — left unsigned"
        if ($pfx.Temporary) {
            Remove-Item -LiteralPath $pfx.Path -Force -ErrorAction SilentlyContinue
        }
        return
    }

    $workDir = Split-Path -Parent $FileToSign
    $pfxLocalName = "_sign.pfx"
    $signBatName = "_sign.bat"
    $pfxLocal = Join-Path $workDir $pfxLocalName
    $signBat = Join-Path $workDir $signBatName
    Copy-Item -LiteralPath $pfx.Path -Destination $pfxLocal -Force
    $fileName = [System.IO.Path]::GetFileName($FileToSign)
    @"
@echo off
if defined INVOLVEX_SIGN_PASSWORD (
  "$signTool" sign /fd SHA256 /f "$pfxLocalName" /p %INVOLVEX_SIGN_PASSWORD% "$fileName"
) else (
  "$signTool" sign /fd SHA256 /f "$pfxLocalName" "$fileName"
)
exit /b %ERRORLEVEL%
"@ | Set-Content -LiteralPath $signBat -Encoding ascii

    try {
        Write-Host "> signtool sign /fd SHA256 /f $workDir\_sign.pfx [/p ***] $fileName"
        $prev = Get-Location
        try {
            Set-Location -LiteralPath $workDir
            & cmd.exe /d /c $signBatName
            $code = $LASTEXITCODE
        }
        finally {
            Set-Location -LiteralPath $prev
        }
        if ($code -ne 0) {
            Write-Error "signtool exited $code"
        }
        Write-Host "[installer] signed $FileToSign"
    }
    finally {
        Remove-Item -LiteralPath $signBat, $pfxLocal -Force -ErrorAction SilentlyContinue
        if ($pfx.Temporary) {
            Remove-Item -LiteralPath $pfx.Path -Force -ErrorAction SilentlyContinue
        }
    }
}

function Write-Sha256File {
    param([string]$Path)
    $hash = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    $name = [System.IO.Path]::GetFileName($Path)
    $line = "$hash  $name"
    Set-Content -LiteralPath ($Path + ".sha256") -Value $line -Encoding ascii
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $Version = Get-WorkspaceVersion
}
$Version = ConvertTo-ReleaseVersion -Value $Version

if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $OutputDir = Join-Path $root "dist\installer"
}
elseif (-not [System.IO.Path]::IsPathRooted($OutputDir)) {
    $OutputDir = Join-Path $root $OutputDir
}

$exeSrc = Join-Path (Get-CargoTargetDir) "release\involvex-term.exe"
$explorerOut = Join-Path $root "native\explorer-command\out"
$dllSrc = Join-Path $explorerOut "InvolvexTermExplorerCommand.dll"
$msixSrc = Join-Path $explorerOut "InvolvexTermExplorerCommand.msix"
$stageDir = Join-Path $OutputDir "stage"

if (-not $SkipCargoBuild) {
    Write-Host "> cargo build --release --locked -p desktop --bin involvex-term"
    & cargo build --release --locked -p desktop --bin involvex-term
    if ($LASTEXITCODE -ne 0) {
        Write-Error "cargo build failed with exit code $LASTEXITCODE"
    }
}

if (-not (Test-Path -LiteralPath $exeSrc -PathType Leaf)) {
    Write-Error "Missing $exeSrc. Run without -SkipCargoBuild, or build the desktop binary first."
}

& (Join-Path $PSScriptRoot "build-explorer-command.ps1") -Version $Version
if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) {
    Write-Error "build-explorer-command.ps1 failed with exit code $LASTEXITCODE"
}

foreach ($required in @($dllSrc, $msixSrc, $exeSrc)) {
    if (-not (Test-Path -LiteralPath $required -PathType Leaf)) {
        Write-Error "Missing $required"
    }
}

if (Test-Path -LiteralPath $stageDir) {
    Remove-Item -LiteralPath $stageDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
Copy-Item -LiteralPath $exeSrc -Destination (Join-Path $stageDir "involvex-term.exe") -Force
Copy-Item -LiteralPath $dllSrc -Destination (Join-Path $stageDir "InvolvexTermExplorerCommand.dll") -Force
Copy-Item -LiteralPath $msixSrc -Destination (Join-Path $stageDir "InvolvexTermExplorerCommand.msix") -Force
$conptyDll = Join-Path $root "native\conpty\conpty.dll"
$conptyHost = Join-Path $root "native\conpty\x64\OpenConsole.exe"
if (-not (Test-Path -LiteralPath $conptyDll -PathType Leaf) -or -not (Test-Path -LiteralPath $conptyHost -PathType Leaf)) {
    Write-Error "Missing native ConPTY files under native\conpty (conpty.dll and x64\OpenConsole.exe)."
}
New-Item -ItemType Directory -Force -Path (Join-Path $stageDir "x64") | Out-Null
Copy-Item -LiteralPath $conptyDll -Destination (Join-Path $stageDir "conpty.dll") -Force
Copy-Item -LiteralPath $conptyHost -Destination (Join-Path $stageDir "x64\OpenConsole.exe") -Force

$iscc = Find-Iscc
$iss = Join-Path $root "installer\windows\involvex-term.iss"
$stageAbs = (Resolve-Path -LiteralPath $stageDir).Path
$outAbs = (Resolve-Path -LiteralPath $OutputDir).Path
Write-Host "> $iscc /DAppVersion=$Version /DSourceDir=$stageAbs /DOutputDir=$outAbs $iss"
& $iscc /Qp "/DAppVersion=$Version" "/DSourceDir=$stageAbs" "/DOutputDir=$outAbs" $iss
if ($LASTEXITCODE -ne 0) {
    Write-Error "ISCC exited $LASTEXITCODE"
}

$setupName = "involvex-term-Windows-$Version-Setup.exe"
$setupPath = Join-Path $outAbs $setupName
if (-not (Test-Path -LiteralPath $setupPath -PathType Leaf)) {
    Write-Error "Inno Setup did not produce $setupPath"
}

Invoke-OptionalSign -FileToSign $setupPath

$msixName = "involvex-term-explorer-$Version.msix"
$msixOut = Join-Path $outAbs $msixName
Copy-Item -LiteralPath $msixSrc -Destination $msixOut -Force

Write-Sha256File -Path $setupPath
Write-Sha256File -Path $msixOut

Write-Host "[installer] setup  $setupPath"
Write-Host "[installer] msix   $msixOut"
Write-Host "[installer] version $Version"
