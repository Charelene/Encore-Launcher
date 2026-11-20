# Builds Encore for Windows into dist\ at the repository root:
#   EncoreSetup-<version>.exe                  the installer (Inno Setup 6, encore.iss): the stub as Encore.exe, the app as
#                                              versions\<version>\Encore.exe with the in-game Guide (FH2MPGuide.dll) beside it
#   Encore-<version>-windows-x64.zip           the update (selfupdate.rs Kind::App): Encore.exe, the app, and FH2MPGuide.dll, unpacked by
#                                              a running Encore into versions\<version>\
#   Encore-<version>-windows-x64-portable.zip  Encore without Setup, the FH2MP Launcher's portable update (FH2MP manifest flavour
#                                              windows-x64-portable): the stub as Encore.exe and as fh2mp-launcher.exe, the app and the
#                                              Guide in versions\<version>\, the licences
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1 [-SkipBuild] [-Signed <dir>] [-Notice <file>] [-Force]
# A version's files already in dist\ (what was shipped under that name) are never replaced unless -Force.
# -Signed <dir>: package encore-stub.exe, encore-launcher.exe and FH2MPGuide.dll from <dir> (signed by the Signer, encore-signer)
#   instead of building; the installer itself is then signed by the Signer too. -Notice: THIRD-PARTY-NOTICES.txt to install beside
#   LICENSE.txt. -SkipBuild: the exes as cargo last built them and guide\build\FH2MPGuide.dll as guide/build.sh left it.
# Needs: cargo with the stable-x86_64-pc-windows-gnu toolchain, MSYS2 (C:\msys64) with mingw64's g++, binutils and opus for the Guide
# (pacman -S mingw-w64-x86_64-gcc mingw-w64-x86_64-opus) and windres (C:\msys64\mingw64\bin is put on PATH; encore-winres compiles the
# icon and version resource with it), Inno Setup 6 (winget install JRSoftware.InnoSetup).
# CARGO_TARGET_DIR is used when set, else <repo>\target.
# Setup replaces the FH2MP Launcher (the Python launcher; encore.iss RemoveOldLauncher); -KeepOldLauncher builds one that leaves it.
# -OldAppId/-OldName/-OldExe replace the FH2MP Launcher's identity in the build, for testing the replacement against a fake install only.
# -TestInstall: a Setup with an identity of its own (encore.iss TestInstall), for test installs beside a real Encore; -OutDir <dir>: the
#   three files go there instead of dist (a test build that leaves dist as it is).
param(
    [switch]$SkipBuild,
    [switch]$Force,
    [string]$Signed,
    [string]$Notice,
    [switch]$KeepOldLauncher,
    [string]$OldAppId,
    [string]$OldName,
    [string]$OldExe,
    [switch]$TestInstall,
    [string]$OutDir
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
    $guide = Join-Path $bin 'FH2MPGuide.dll'
} else {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $bin = Join-Path $target 'release'
    $guide = Join-Path $root 'guide\build\FH2MPGuide.dll'
    if (-not $SkipBuild) {
        Push-Location $root
        try {
            & cargo build --release -p encore-launcher -p encore-stub
            if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
            # the Guide with MSYS2's mingw64 toolchain, as release.yml builds it (a login shell that stays in this folder: CHERE_INVOKING)
            $bash = 'C:\msys64\usr\bin\bash.exe'
            if (-not (Test-Path $bash)) { throw "no ${bash}: the Guide is built with MSYS2's mingw64 g++ and opus" }
            $env:MSYSTEM = 'MINGW64'
            $env:CHERE_INVOKING = '1'
            & $bash -lc 'bash guide/build.sh dll'
            if ($LASTEXITCODE -ne 0) { throw "guide/build.sh failed ($LASTEXITCODE)" }
        } finally { Pop-Location }
    }
}
$app = Join-Path $bin 'encore-launcher.exe'
$stub = Join-Path $bin 'encore-stub.exe'
foreach ($f in $app, $stub, $guide) { if (-not (Test-Path $f)) { throw "no $f" } }
$guide = (Resolve-Path $guide).Path

$dist = if ($OutDir) { [IO.Path]::GetFullPath($OutDir) } else { Join-Path $root 'dist' }
New-Item -ItemType Directory -Force $dist | Out-Null
# a version's files are what was shipped under its name: never replaced without -Force
$setup = Join-Path $dist "EncoreSetup-$version.exe"
$zip = Join-Path $dist "Encore-$version-windows-x64.zip"
$portable = Join-Path $dist "Encore-$version-windows-x64-portable.zip"
$there = @(@($setup, $zip, $portable) | Where-Object { Test-Path $_ })
if ($there.Count -and -not $Force) { throw "dist already has $($there -join ', '): raise the version, or pass -Force to replace them" }

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
# A zip of a staging folder: every file under its path relative to the folder with forward slashes, and no folder entries (selfupdate.rs
# and the Signer's scrutineer take plain relative paths).
function New-Zip([string]$from, [string]$to) {
    Remove-Item -Force $to -ErrorAction SilentlyContinue
    $z = [IO.Compression.ZipFile]::Open($to, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($f in Get-ChildItem -Recurse -File $from | Sort-Object FullName) {
            $name = $f.FullName.Substring($from.Length + 1).Replace('\', '/')
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z, $f.FullName, $name, [IO.Compression.CompressionLevel]::Optimal)
        }
    } finally { $z.Dispose() }
}
$staging = Join-Path ([IO.Path]::GetTempPath()) "encore-zip-$PID"
try {
    # the update: the app as Encore.exe at the zip's root and the Guide beside it (selfupdate.rs unpacks exactly the files its signed
    # entry lists)
    Remove-Item -Recurse -Force $staging -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $staging | Out-Null
    Copy-Item $app (Join-Path $staging 'Encore.exe')
    Copy-Item $guide (Join-Path $staging 'FH2MPGuide.dll')
    New-Zip $staging $zip

    # the portable folder: Setup's layout without Setup. The FH2MP Launcher's portable updater (FH2MP updater.py _apply_portable_zip)
    # copies the zip over its folder and starts fh2mp-launcher.exe there, so the stub is that exe too; Encore.exe beside it is the
    # stub Encore's own updates restart into (selfupdate.rs layout_of)
    Remove-Item -Recurse -Force $staging
    $vdir = Join-Path $staging "versions\$version"
    New-Item -ItemType Directory -Force $vdir, (Join-Path $staging 'licenses') | Out-Null
    Copy-Item $stub (Join-Path $staging 'Encore.exe')
    Copy-Item $stub (Join-Path $staging 'fh2mp-launcher.exe')
    Copy-Item $app (Join-Path $vdir 'Encore.exe')
    Copy-Item $guide (Join-Path $vdir 'FH2MPGuide.dll')
    Copy-Item (Join-Path $root 'LICENSE') (Join-Path $staging 'LICENSE.txt')
    Copy-Item (Join-Path $root 'guide\third_party\imgui\LICENSE.txt') (Join-Path $staging 'licenses\Dear ImGui.txt')
    Copy-Item (Join-Path $root 'guide\third_party\material-icons\LICENSE') (Join-Path $staging 'licenses\Material Icons.txt')
    Copy-Item (Join-Path $root 'guide\third_party\opus\COPYING') (Join-Path $staging 'licenses\libopus.txt')
    if ($Notice) { Copy-Item $Notice (Join-Path $staging 'THIRD-PARTY-NOTICES.txt') }
    New-Zip $staging $portable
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

$defines = @("/DAppVersion=$version", "/DNumericVersion=$numeric", "/DAppExe=$app", "/DStubExe=$stub", "/DGuideDll=$guide")
if ($Notice) { $defines += "/DNotice=$((Resolve-Path $Notice).Path)" }
if ($KeepOldLauncher) { $defines += "/DKeepOldLauncher" }
if ($OldAppId) { $defines += "/DOldAppId=$OldAppId" }
if ($OldName) { $defines += "/DOldName=$OldName" }
if ($OldExe) { $defines += "/DOldExe=$OldExe" }
if ($TestInstall) { $defines += "/DTestInstall" }
& $iscc /Q "/O$dist" @defines (Join-Path $PSScriptRoot 'encore.iss')
if ($LASTEXITCODE -ne 0) { throw "ISCC failed ($LASTEXITCODE)" }
Get-Item $setup, $zip, $portable | Select-Object FullName, Length
