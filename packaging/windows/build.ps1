# Builds Encore for Windows into dist\ at the repository root:
#   EncoreSetup-<version>.exe         the installer (Inno Setup 6, encore.iss): the stub as Encore.exe, the app as versions\<version>\Encore.exe
#   Encore-<version>-windows-x64.zip  the update (selfupdate.rs Kind::App): Encore.exe, the app, unpacked by a running Encore into versions\
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1 [-SkipBuild] [-Signed <dir>] [-Notice <file>] [-Force]
# A version's files already in dist\ (what was shipped under that name) are never replaced unless -Force.
# -Signed <dir>: package encore-stub.exe and encore-launcher.exe from <dir> (signed by the Signer, encore-signer) instead of building;
#   the installer itself is then signed by the Signer too. -Notice: THIRD-PARTY-NOTICES.txt to install beside LICENSE.txt.
# Needs: cargo with the stable-x86_64-pc-windows-gnu toolchain, MSYS2's windres (C:\msys64\mingw64\bin is put on PATH when it exists;
# encore-winres compiles the icon and version resource with it), Inno Setup 6 (winget install JRSoftware.InnoSetup).
# CARGO_TARGET_DIR is used when set, else <repo>\target.
# -ReplaceOldLauncher: Setup also removes the FH2MP Launcher (off for now: Encore ships with FH3MP and runs Forza Horizon 3 only).
# -OldAppId/-OldName/-OldExe replace the FH2MP Launcher's identity in the build, for testing the replacement against a fake install only.
param(
    [switch]$SkipBuild,
    [switch]$Force,
    [string]$Signed,
    [string]$Notice,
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
if ($Signed) {
    $bin = (Resolve-Path $Signed).Path
} else {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $bin = Join-Path $target 'release'
    if (-not $SkipBuild) {
        Push-Location $root
        try {
            & cargo build --release -p encore-launcher -p encore-stub
            if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
        } finally { Pop-Location }
    }
}
$app = Join-Path $bin 'encore-launcher.exe'
$stub = Join-Path $bin 'encore-stub.exe'
foreach ($f in $app, $stub) { if (-not (Test-Path $f)) { throw "no $f" } }

$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
# a version's files are what was shipped under its name: never replaced without -Force
$outputs = @((Join-Path $dist "EncoreSetup-$version.exe"), (Join-Path $dist "Encore-$version-windows-x64.zip"))
$there = @($outputs | Where-Object { Test-Path $_ })
if ($there.Count -and -not $Force) { throw "dist already has $($there -join ', '): raise the version, or pass -Force to replace them" }

# the update: the app alone, as Encore.exe at the zip's root (selfupdate.rs unpacks exactly the files its signed entry lists)
$zip = Join-Path $dist "Encore-$version-windows-x64.zip"
$staging = Join-Path ([IO.Path]::GetTempPath()) "encore-zip-$PID"
Remove-Item -Recurse -Force $staging -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $staging | Out-Null
try {
    Copy-Item $app (Join-Path $staging 'Encore.exe')
    Remove-Item -Force $zip -ErrorAction SilentlyContinue
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($staging, $zip, [IO.Compression.CompressionLevel]::Optimal, $false)
} finally { Remove-Item -Recurse -Force $staging -ErrorAction SilentlyContinue }

$iscc = @(
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) {
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) { $iscc = $cmd.Source } else { throw 'Inno Setup 6 (ISCC.exe) not found: winget install JRSoftware.InnoSetup' }
}

$defines = @("/DAppVersion=$version", "/DNumericVersion=$numeric", "/DAppExe=$app", "/DStubExe=$stub")
if ($Notice) { $defines += "/DNotice=$((Resolve-Path $Notice).Path)" }
if ($ReplaceOldLauncher) { $defines += "/DReplaceOldLauncher" }
if ($OldAppId) { $defines += "/DOldAppId=$OldAppId" }
if ($OldName) { $defines += "/DOldName=$OldName" }
if ($OldExe) { $defines += "/DOldExe=$OldExe" }
& $iscc /Q @defines (Join-Path $PSScriptRoot 'encore.iss')
if ($LASTEXITCODE -ne 0) { throw "ISCC failed ($LASTEXITCODE)" }
$setup = Join-Path $dist "EncoreSetup-$version.exe"
Get-Item $setup, $zip | Select-Object FullName, Length
