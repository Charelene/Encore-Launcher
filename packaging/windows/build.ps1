# Builds Encore's Windows installer: the release exe (cargo build --release -p encore-launcher), then EncoreSetup-<version>.exe with
# Inno Setup 6 (encore.iss) into dist\ at the repository root.
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1 [-SkipBuild]
# Needs: cargo with the stable-x86_64-pc-windows-gnu toolchain, MSYS2's windres (C:\msys64\mingw64\bin is put on PATH when it exists;
# build.rs compiles the icon and version resource with it), Inno Setup 6 (winget install JRSoftware.InnoSetup).
# CARGO_TARGET_DIR is used when set, else <repo>\target.
# -ReplaceOldLauncher: Setup also removes the FH2MP Launcher (off for now: Encore ships with FH3MP and runs Forza Horizon 3 only).
# -OldAppId/-OldName/-OldExe replace the FH2MP Launcher's identity in the build, for testing the replacement against a fake install only.
param(
    [switch]$SkipBuild,
    [switch]$ReplaceOldLauncher,
    [string]$OldAppId,
    [string]$OldName,
    [string]$OldExe
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path

# the version: [workspace.package] version in Cargo.toml (= encore_core::VERSION)
$version = $null
$inPackage = $false
foreach ($line in Get-Content (Join-Path $root 'Cargo.toml')) {
    if ($line -match '^\s*\[') { $inPackage = ($line.Trim() -eq '[workspace.package]') }
    elseif ($inPackage -and $line -match '^\s*version\s*=\s*"([^"]+)"') { $version = $Matches[1]; break }
}
if (-not $version) { throw 'no version in [workspace.package] of Cargo.toml' }
$numbers = @(($version -split '-')[0] -split '\.' | ForEach-Object { [int]$_ })
while ($numbers.Count -lt 4) { $numbers += 0 }
$numeric = ($numbers[0..3] -join '.')

$msys = 'C:\msys64\mingw64\bin'
if ((Test-Path $msys) -and ($env:PATH -notlike "*$msys*")) { $env:PATH = "$msys;$env:PATH" }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$exe = Join-Path $target 'release\encore-launcher.exe'

if (-not $SkipBuild) {
    Push-Location $root
    try {
        & cargo build --release -p encore-launcher
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
    } finally { Pop-Location }
}
if (-not (Test-Path $exe)) { throw "no $exe" }

$iscc = @(
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) {
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) { $iscc = $cmd.Source } else { throw 'Inno Setup 6 (ISCC.exe) not found: winget install JRSoftware.InnoSetup' }
}

$defines = @("/DAppVersion=$version", "/DNumericVersion=$numeric", "/DAppExe=$exe")
if ($ReplaceOldLauncher) { $defines += "/DReplaceOldLauncher" }
if ($OldAppId) { $defines += "/DOldAppId=$OldAppId" }
if ($OldName) { $defines += "/DOldName=$OldName" }
if ($OldExe) { $defines += "/DOldExe=$OldExe" }
& $iscc /Q @defines (Join-Path $PSScriptRoot 'encore.iss')
if ($LASTEXITCODE -ne 0) { throw "ISCC failed ($LASTEXITCODE)" }
$setup = Join-Path $root "dist\EncoreSetup-$version.exe"
Get-Item $setup | Select-Object FullName, Length
