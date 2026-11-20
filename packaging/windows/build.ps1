# Builds Encore for Windows into dist\ at the repository root:
#   EncoreSetup-<version>.exe                  the installer (Inno Setup 6, encore.iss): the stub as Encore.exe, the app as
#                                              versions\<version>\Encore.exe with the in-game Guide (FH2MPGuide.dll) and AvatarDriver.dll
#                                              beside it
#   Encore-<version>-windows-x64.zip           the update (selfupdate.rs Kind::App): Encore.exe, the app, FH2MPGuide.dll and
#                                              AvatarDriver.dll, unpacked by a running Encore into versions\<version>\
#   Encore-<version>-windows-x64-portable.zip  Encore without Setup, the FH2MP Launcher's portable update (FH2MP manifest flavour
#                                              windows-x64-portable): the stub as Encore.exe and as fh2mp-launcher.exe, the app, the
#                                              Guide and AvatarDriver.dll in versions\<version>\, the licences
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1 [-SkipBuild] [-Signed <dir>] [-Notice <file>] [-Force]
# A version's files already in dist\ (what was shipped under that name) are never replaced unless -Force.
# -Signed <dir>: package encore-stub.exe, encore-launcher.exe, FH2MPGuide.dll and AvatarDriver.dll from <dir> (signed by the Signer,
#   encore-signer) instead of building; the installer itself is then signed by the Signer too. -Notice: THIRD-PARTY-NOTICES.txt to
#   install beside LICENSE.txt. -SkipBuild: the exes as cargo last built them, guide\build\FH2MPGuide.dll as guide/build.sh and
#   avatar-driver\build\AvatarDriver.dll as avatar-driver/build.sh left them.
# Needs: cargo with the stable-x86_64-pc-windows-gnu toolchain, MSYS2 (C:\msys64) with mingw64's gcc, g++, binutils and opus for the
# Guide and AvatarDriver.dll (pacman -S mingw-w64-x86_64-gcc mingw-w64-x86_64-opus) and windres (C:\msys64\mingw64\bin is put on PATH;
# encore-winres compiles the icon and version resource with it), Inno Setup 6 (winget install JRSoftware.InnoSetup).
# CARGO_TARGET_DIR is used when set, else <repo>\target.
# Setup replaces the FH2MP Launcher (the Python launcher; encore.iss RemoveOldLauncher); -KeepOldLauncher builds one that leaves it.
# -OldAppId/-OldName/-OldExe replace the FH2MP Launcher's identity in the build, for testing the replacement against a fake install only.
# -TestInstall: a Setup with an identity of its own (encore.iss TestInstall), for test installs beside a real Encore; -OutDir <dir>: the
#   three files go there instead of dist (a test build that leaves dist as it is).
# -Sign: Authenticode on this PC with Azure Artifact Signing through the maintainer's own az login (the certificate profile in
#   <SigningDir>\metadata.json; signtool and Microsoft's dlib from the SDK and Trusted Signing packages unpacked there; SigningDir
#   defaults to FH2MP's scratch\signing, or ENCORE_SIGNING_DIR): the stub, the app and both DLLs are signed in a copy before
#   anything is packed or hashed, so both zips and Setup hold the signed files, then Setup itself; every one must then be Valid. For
#   a release without the Signer (2.1.0, 2026-11-20); the Signer's own path is -Signed.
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
    [string]$OutDir,
    [switch]$Sign,
    [string]$SigningDir = $(if ($env:ENCORE_SIGNING_DIR) { $env:ENCORE_SIGNING_DIR } else { 'S:\Forza\Projects\FH2MP\scratch\signing' })
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
if ($Sign -and $Signed) { throw '-Sign signs here, -Signed takes files the Signer signed: one or the other' }

# Authenticode through Azure Artifact Signing (-Sign): one signtool run for the files, each then checked to be Valid and timestamped
function Invoke-Sign([string[]]$files) {
    $signtool = Get-ChildItem (Join-Path $SigningDir 'sdk\bin') -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -like '*\x64\signtool.exe' } | Sort-Object FullName | Select-Object -Last 1
    $dlib = Join-Path $SigningDir 'ts\bin\x64\Azure.CodeSigning.Dlib.dll'
    $metadata = Join-Path $SigningDir 'metadata.json'
    if (-not $signtool -or -not (Test-Path $dlib) -or -not (Test-Path $metadata)) {
        throw "no signtool, Azure.CodeSigning.Dlib.dll or metadata.json under $SigningDir (-SigningDir)"
    }
    # the az login the dlib signs with (AzureCliCredential)
    $azcli = 'C:\Program Files\Microsoft SDKs\Azure\CLI2\wbin'
    if ((Test-Path $azcli) -and ($env:PATH -notlike "*$azcli*")) { $env:PATH = "$azcli;$env:PATH" }
    & $signtool.FullName sign /q /fd SHA256 /tr http://timestamp.acs.microsoft.com /td SHA256 /dlib $dlib /dmdf $metadata @files
    if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE): is the az login current (az login)?" }
    foreach ($f in $files) {
        $s = Get-AuthenticodeSignature $f
        if ($s.Status -ne 'Valid' -or -not $s.TimeStamperCertificate) { throw "$f is $($s.Status) after signing" }
        Write-Host "signed: $(Split-Path $f -Leaf) by $($s.SignerCertificate.Subject)"
    }
}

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
    $driver = Join-Path $bin 'AvatarDriver.dll'
} else {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $bin = Join-Path $target 'release'
    $guide = Join-Path $root 'guide\build\FH2MPGuide.dll'
    $driver = Join-Path $root 'avatar-driver\build\AvatarDriver.dll'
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
            # AvatarDriver.dll with the same toolchain's gcc
            & $bash -lc 'bash avatar-driver/build.sh'
            if ($LASTEXITCODE -ne 0) { throw "avatar-driver/build.sh failed ($LASTEXITCODE)" }
        } finally { Pop-Location }
    }
}
$app = Join-Path $bin 'encore-launcher.exe'
$stub = Join-Path $bin 'encore-stub.exe'
foreach ($f in $app, $stub, $guide, $driver) { if (-not (Test-Path $f)) { throw "no $f" } }
$guide = (Resolve-Path $guide).Path
$driver = (Resolve-Path $driver).Path

$dist = if ($OutDir) { [IO.Path]::GetFullPath($OutDir) } else { Join-Path $root 'dist' }
New-Item -ItemType Directory -Force $dist | Out-Null
# a version's files are what was shipped under its name: never replaced without -Force
$setup = Join-Path $dist "EncoreSetup-$version.exe"
$zip = Join-Path $dist "Encore-$version-windows-x64.zip"
$portable = Join-Path $dist "Encore-$version-windows-x64-portable.zip"
$there = @(@($setup, $zip, $portable) | Where-Object { Test-Path $_ })
if ($there.Count -and -not $Force) { throw "dist already has $($there -join ', '): raise the version, or pass -Force to replace them" }
if ($Sign) {
    # signed in a copy (cargo's own files stay as it built them), before anything is packed or hashed
    $signedBin = Join-Path $dist ".signed-$version"
    Remove-Item -Recurse -Force $signedBin -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $signedBin | Out-Null
    Copy-Item $app, $stub, $guide, $driver $signedBin
    $app = Join-Path $signedBin 'encore-launcher.exe'
    $stub = Join-Path $signedBin 'encore-stub.exe'
    $guide = Join-Path $signedBin 'FH2MPGuide.dll'
    $driver = Join-Path $signedBin 'AvatarDriver.dll'
    Invoke-Sign @($stub, $app, $guide, $driver)
}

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
    # the update: the app as Encore.exe at the zip's root and the Guide and AvatarDriver.dll beside it (selfupdate.rs unpacks exactly
    # the files its signed entry lists)
    Remove-Item -Recurse -Force $staging -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $staging | Out-Null
    Copy-Item $app (Join-Path $staging 'Encore.exe')
    Copy-Item $guide (Join-Path $staging 'FH2MPGuide.dll')
    Copy-Item $driver (Join-Path $staging 'AvatarDriver.dll')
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
    Copy-Item $driver (Join-Path $vdir 'AvatarDriver.dll')
    Copy-Item (Join-Path $root 'LICENSE') (Join-Path $staging 'LICENSE.txt')
    Copy-Item (Join-Path $root 'guide\third_party\imgui\LICENSE.txt') (Join-Path $staging 'licenses\Dear ImGui.txt')
    Copy-Item (Join-Path $root 'guide\third_party\material-icons\LICENSE') (Join-Path $staging 'licenses\Material Icons.txt')
    Copy-Item (Join-Path $root 'guide\third_party\opus\COPYING') (Join-Path $staging 'licenses\libopus.txt')
    Copy-Item (Join-Path $root 'avatar-driver\third_party\fh2-mod-platform\LICENSE') (Join-Path $staging 'licenses\FH2 Mod Platform.txt')
    Copy-Item (Join-Path $root 'crates\encore-fh2-driver\third_party\go\LICENSE') (Join-Path $staging 'licenses\Go.txt')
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

$defines = @("/DAppVersion=$version", "/DNumericVersion=$numeric", "/DAppExe=$app", "/DStubExe=$stub", "/DGuideDll=$guide",
    "/DAvatarDriverDll=$driver")
if ($Notice) { $defines += "/DNotice=$((Resolve-Path $Notice).Path)" }
if ($KeepOldLauncher) { $defines += "/DKeepOldLauncher" }
if ($OldAppId) { $defines += "/DOldAppId=$OldAppId" }
if ($OldName) { $defines += "/DOldName=$OldName" }
if ($OldExe) { $defines += "/DOldExe=$OldExe" }
if ($TestInstall) { $defines += "/DTestInstall" }
& $iscc /Q "/O$dist" @defines (Join-Path $PSScriptRoot 'encore.iss')
if ($LASTEXITCODE -ne 0) { throw "ISCC failed ($LASTEXITCODE)" }
if ($Sign) {
    Invoke-Sign @($setup)
    Remove-Item -Recurse -Force $signedBin
}
Get-Item $setup, $zip, $portable | Select-Object FullName, Length
