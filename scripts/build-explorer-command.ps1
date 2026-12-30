#!/usr/bin/env pwsh
<#
.SYNOPSIS
  Build the Win11 Explorer IExplorerCommand DLL + sparse MSIX.

.DESCRIPTION
  Windows-only. Requires MSVC (cl via VsDevCmd) and the Windows SDK
  (makeappx). Optional signing when INVOLVEX_SIGN_PFX is set.

  Version is stamped from Cargo.toml [workspace.package].version as x.y.z.0
  unless -Version is passed (already 4-part, or 3-part which this script
  expands).

.PARAMETER Version
  3-part or 4-part version. Defaults to the workspace version + ".0".
#>
[CmdletBinding()]
param(
    [string]$Version
)

$ErrorActionPreference = "Stop"

if ($env:OS -ne "Windows_NT") {
    Write-Error "build-explorer-command.ps1 is Windows-only."
}

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$srcDir = Join-Path $root "native\explorer-command"
$outDir = Join-Path $srcDir "out"
$assetsDir = Join-Path $outDir "Assets"
$iconPng = Join-Path $root "crates\desktop\resources\icon.png"

function Get-WorkspaceVersion {
    $toml = Get-Content -Raw -LiteralPath (Join-Path $root "Cargo.toml")
    if ($toml -notmatch '(?ms)\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"') {
        Write-Error "Could not read [workspace.package].version from Cargo.toml"
    }
    return $Matches[1]
}

function ConvertTo-FourPartVersion {
    param([string]$Value)
    $normalized = $Value.Trim()
    if ($normalized.StartsWith("v") -or $normalized.StartsWith("V")) {
        $normalized = $normalized.Substring(1)
    }
    if ($normalized -match '^\d+\.\d+\.\d+\.\d+$') {
        return $normalized
    }
    if ($normalized -match '^\d+\.\d+\.\d+$') {
        return "$normalized.0"
    }
    Write-Error "Version must look like 0.1.0 or 0.1.0.0 (got: $Value)"
}

function Test-TrustedFile {
    param(
        [string]$Candidate,
        [string]$ExpectedBasename
    )
    if ([string]::IsNullOrWhiteSpace($Candidate)) {
        return $null
    }
    try {
        $resolved = [System.IO.Path]::GetFullPath($Candidate)
    }
    catch {
        return $null
    }
    if (-not [System.IO.Path]::IsPathRooted($resolved)) {
        return $null
    }
    if ([System.IO.Path]::GetFileName($resolved) -ne $ExpectedBasename) {
        return $null
    }
    if (-not (Test-Path -LiteralPath $resolved -PathType Leaf)) {
        return $null
    }
    return $resolved
}

function Find-VsDevCmd {
    $vswhere = Test-TrustedFile `
        -Candidate (Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe") `
        -ExpectedBasename "vswhere.exe"
    if (-not $vswhere) {
        return $null
    }
    $install = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    $install = (($install | Out-String).Trim())
    if ([string]::IsNullOrWhiteSpace($install)) {
        return $null
    }
    $bat = Join-Path $install "Common7\Tools\VsDevCmd.bat"
    if (Test-Path -LiteralPath $bat -PathType Leaf) {
        return $bat
    }
    return $null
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
            $trusted = Test-TrustedFile -Candidate $candidate -ExpectedBasename $Basename
            if ($trusted) {
                return $trusted
            }
        }
    }
    return $null
}

function Invoke-Native {
    param(
        [Parameter(Mandatory = $true)]
        [string]$FilePath,
        [string[]]$ArgumentList = @(),
        [string]$WorkingDirectory
    )
    $display = "$FilePath $($ArgumentList -join ' ')"
    Write-Host "> $display"
    # Do not use Start-Process -Wait: it waits for descendant processes, and
    # VsDevCmd/cl leave mspdbsrv.exe running so the pack step never starts.
    $prev = Get-Location
    try {
        if ($WorkingDirectory) {
            Set-Location -LiteralPath $WorkingDirectory
        }
        & $FilePath @ArgumentList
        $code = $LASTEXITCODE
    }
    finally {
        Set-Location -LiteralPath $prev
    }
    if ($null -eq $code) {
        $code = 0
    }
    if ($code -ne 0) {
        Write-Error "$FilePath exited $code"
    }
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
        [string]$FileToSign,
        [string]$SignTool
    )
    $pfx = Resolve-SignPfx
    if (-not $pfx) {
        Write-Host "[explorer-command] unsigned (set INVOLVEX_SIGN_PFX to sign)"
        return
    }
    if (-not $SignTool) {
        Write-Warning "[explorer-command] signtool missing — left unsigned"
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
  "$SignTool" sign /fd SHA256 /f "$pfxLocalName" /p %INVOLVEX_SIGN_PASSWORD% "$fileName"
) else (
  "$SignTool" sign /fd SHA256 /f "$pfxLocalName" "$fileName"
)
exit /b %ERRORLEVEL%
"@ | Set-Content -LiteralPath $signBat -Encoding ascii

    try {
        Write-Host "> signtool sign /fd SHA256 /f out/_sign.pfx [/p ***] $fileName"
        Invoke-Native -FilePath "cmd.exe" -ArgumentList @("/d", "/c", $signBatName) -WorkingDirectory $workDir
        Write-Host "[explorer-command] signed $FileToSign"
    }
    finally {
        Remove-Item -LiteralPath $signBat, $pfxLocal -Force -ErrorAction SilentlyContinue
        if ($pfx.Temporary) {
            Remove-Item -LiteralPath $pfx.Path -Force -ErrorAction SilentlyContinue
        }
    }
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $Version = Get-WorkspaceVersion
}
$fourPart = ConvertTo-FourPartVersion -Value $Version

New-Item -ItemType Directory -Force -Path $outDir | Out-Null
New-Item -ItemType Directory -Force -Path $assetsDir | Out-Null

if (-not (Test-Path -LiteralPath $iconPng -PathType Leaf)) {
    Write-Error "Missing icon at $iconPng"
}
Copy-Item -LiteralPath $iconPng -Destination (Join-Path $assetsDir "StoreLogo.png") -Force

$manifestTemplate = Get-Content -Raw -LiteralPath (Join-Path $srcDir "AppxManifest.xml")
$manifestStamped = $manifestTemplate.Replace("__VERSION__", $fourPart)
Set-Content -LiteralPath (Join-Path $outDir "AppxManifest.xml") -Value $manifestStamped -Encoding utf8NoBOM

$dllManifestTemplate = Get-Content -Raw -LiteralPath (Join-Path $srcDir "InvolvexTermExplorerCommand.manifest")
$dllManifestStamped = $dllManifestTemplate.Replace("__VERSION__", $fourPart)
$dllManifestOut = Join-Path $outDir "InvolvexTermExplorerCommand.manifest"
Set-Content -LiteralPath $dllManifestOut -Value $dllManifestStamped -Encoding utf8NoBOM

$vsDev = Find-VsDevCmd
if (-not $vsDev) {
    Write-Error "VS Build Tools (VC Tools x86/x64) not found. Install the C++ workload to build the Explorer command DLL."
}

$dll = Join-Path $outDir "InvolvexTermExplorerCommand.dll"
$cpp = Join-Path $srcDir "dllmain.cpp"
$def = Join-Path $srcDir "InvolvexTermExplorerCommand.def"
$batName = "_build.bat"
$bat = Join-Path $outDir $batName
$batBody = @(
    "@echo off",
    "call `"$vsDev`" -arch=amd64 -host_arch=amd64",
    "if errorlevel 1 exit /b 1",
    "cd /d `"$outDir`"",
    "cl /nologo /O2 /LD /EHsc /DUNICODE /D_UNICODE `"$cpp`" /Fe:`"$dll`" /link /DEF:`"$def`" /MANIFEST:EMBED /MANIFESTINPUT:`"$dllManifestOut`" shlwapi.lib ole32.lib shell32.lib",
    "exit /b %ERRORLEVEL%",
    ""
) -join "`r`n"
Set-Content -LiteralPath $bat -Value $batBody -Encoding ascii
try {
    Invoke-Native -FilePath "cmd.exe" -ArgumentList @("/d", "/c", $batName) -WorkingDirectory $outDir
}
finally {
    Remove-Item -LiteralPath $bat -Force -ErrorAction SilentlyContinue
}

if (-not (Test-Path -LiteralPath $dll -PathType Leaf)) {
    Write-Error "cl did not produce $dll"
}

$makeappx = Find-KitExe -Basename "makeappx.exe"
if (-not $makeappx) {
    Write-Error "makeappx.exe not found under Windows Kits. Install the Windows SDK."
}

$stageName = "msix-stage"
$msixName = "InvolvexTermExplorerCommand.msix"
$stage = Join-Path $outDir $stageName
if (Test-Path -LiteralPath $stage) {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
New-Item -ItemType Directory -Force -Path (Join-Path $stage "Assets") | Out-Null
Copy-Item -LiteralPath (Join-Path $outDir "AppxManifest.xml") -Destination (Join-Path $stage "AppxManifest.xml") -Force
Copy-Item -LiteralPath (Join-Path $assetsDir "StoreLogo.png") -Destination (Join-Path $stage "Assets\StoreLogo.png") -Force

$msix = Join-Path $outDir $msixName
if (Test-Path -LiteralPath $msix) {
    Remove-Item -LiteralPath $msix -Force
}
Invoke-Native -FilePath $makeappx -ArgumentList @("pack", "/d", $stageName, "/p", $msixName, "/nv") -WorkingDirectory $outDir

if (-not (Test-Path -LiteralPath $msix -PathType Leaf)) {
    Write-Error "makeappx did not produce $msix"
}

$signTool = Find-KitExe -Basename "signtool.exe"
Invoke-OptionalSign -FileToSign $msix -SignTool $signTool

Write-Host "[explorer-command] ok → $outDir"
Write-Host "[explorer-command] version $fourPart"
