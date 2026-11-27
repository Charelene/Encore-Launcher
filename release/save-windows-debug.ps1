param(
    [Parameter(Mandatory)][string]$Objcopy,
    [string]$SymbolDirectory = "release-debug",
    [string[]]$Images = @(
        "target/release/encore-launcher.exe",
        "target/release/encore-stub.exe",
        "guide/build/FH2MPGuide.dll",
        "avatar-driver/build/AvatarDriver.dll"
    )
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $SymbolDirectory | Out-Null
$Objdump = Join-Path (Split-Path -Parent $Objcopy) "objdump.exe"

function Get-PeIdentity([string]$Image) {
    $stream = [IO.File]::OpenRead((Resolve-Path -LiteralPath $Image).Path)
    try {
        $reader = [IO.BinaryReader]::new($stream)
        if ($reader.ReadUInt16() -ne 0x5A4D) { throw "Not a PE image: $Image" }
        $stream.Position = 0x3C
        $pe = $reader.ReadUInt32()
        if ($pe -gt ($stream.Length - 84)) { throw "Invalid PE header: $Image" }
        $stream.Position = $pe
        if ($reader.ReadUInt32() -ne 0x4550) { throw "Invalid PE signature: $Image" }
        $stream.Position = $pe + 8
        $timestamp = $reader.ReadUInt32()
        $stream.Position = $pe + 24 + 56
        $imageSize = $reader.ReadUInt32()
        return "{0:X8}{1:x}" -f $timestamp, $imageSize
    } finally {
        $stream.Dispose()
    }
}

$manifest = foreach ($Image in $Images) {
    $name = Split-Path -Leaf $Image
    $debug = Join-Path $SymbolDirectory "$name.debug"
    & $Objcopy --only-keep-debug $Image $debug
    if ($LASTEXITCODE -ne 0) { throw "Could not extract debug sections from $Image" }
    $sections = & $Objdump -h $debug
    if ($LASTEXITCODE -ne 0 -or -not ($sections -match '\.debug_info\s+[0-9a-f]+')) {
        throw "No DWARF debug information was retained from $Image"
    }

    $strip = if ($name.EndsWith(".dll")) { "--strip-all" } else { "--strip-debug" }
    & $Objcopy $strip $Image
    if ($LASTEXITCODE -ne 0) { throw "Could not strip debug sections from $Image" }

    [ordered]@{
        image = $name
        pe_code_id = Get-PeIdentity $Image
        image_sha256 = (Get-FileHash -LiteralPath $Image -Algorithm SHA256).Hash.ToLowerInvariant()
        debug = "$name.debug"
        debug_sha256 = (Get-FileHash -LiteralPath $debug -Algorithm SHA256).Hash.ToLowerInvariant()
    }
}
[ordered]@{
    commit = $env:GITHUB_SHA
    build = $env:GITHUB_RUN_ID
    binaries = @($manifest)
} | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 (Join-Path $SymbolDirectory "manifest.json")
