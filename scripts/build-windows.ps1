# Windows x64, Python 3.11+, Rust MSVC, NSIS 3.
# Run from anywhere. -SkipBuild packages the existing release binaries.
[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [switch]$Offline,
    [string]$Tag
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$previousOffline = $env:CARGO_NET_OFFLINE

function Get-WorkspaceVersion {
    # Use the same Python installation as notices.ps1. Read the actual table,
    # not a dependency version or the version of a standalone integration.
    $value = @'
from pathlib import Path
import tomllib
manifest = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8-sig"))
print(manifest["workspace"]["package"]["version"])
'@ | python -I -
    if ($LASTEXITCODE -ne 0 -or $value -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') {
        throw 'Expected workspace.package.version in major.minor.patch format.'
    }
    return $value
}

function Assert-X64Binary([string]$Path) {
    # Only inspect the PE headers. Never start devices or load a plugin on CI.
    $file = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($file.ReadUInt16() -ne 0x5A4D) { throw "Missing MZ signature in $Path" }
        $file.BaseStream.Position = 0x3C
        $file.BaseStream.Position = $file.ReadUInt32()
        if ($file.ReadUInt32() -ne 0x4550 -or $file.ReadUInt16() -ne 0x8664) {
            throw "Expected a Windows x64 executable or DLL: $Path"
        }
    } finally {
        $file.Dispose()
    }
}

Push-Location -LiteralPath $root
try {
    if ($Offline) { $env:CARGO_NET_OFFLINE = 'true' }
    $version = Get-WorkspaceVersion
    if ($Tag -and $Tag -cne "v$version") {
        throw "Tag $Tag does not match Cargo.toml (expected v$version)."
    }
    if (-not $SkipBuild) {
        & cargo build --release --workspace --locked
        if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
    }

    $metadata = & cargo metadata --format-version 1 --no-deps --locked
    if ($LASTEXITCODE -ne 0) { throw 'Could not locate the Cargo target directory.' }
    $target = ($metadata | ConvertFrom-Json).target_directory
    if ($env:CARGO_BUILD_TARGET) { $target = Join-Path $target $env:CARGO_BUILD_TARGET }
    $bin = Join-Path $target 'release'
    $payload = @(
        'nginehub.exe', 'steelngine.exe', 'hyperngine.exe', 'lifengine.exe',
        'gigabyte.exe', 'gainward.exe',
        'steelngine-engine.exe', 'lifengine-engine.exe',
        'steelngine_effect.dll', 'lifengine_ets2.dll'
    )
    foreach ($name in $payload) {
        Assert-X64Binary (Join-Path $bin $name)
    }

    $notices = Join-Path $bin 'THIRD-PARTY-NOTICES.txt'
    & "$PSScriptRoot\notices.ps1" -Out $notices
    if ((Get-Item -LiteralPath $notices).Length -eq 0) { throw 'Empty third-party notices.' }
    $payload += 'THIRD-PARTY-NOTICES.txt'

    $dist = Join-Path $root 'dist'
    [void][IO.Directory]::CreateDirectory($dist)
    $installer = Join-Path $dist 'NGineHub-Setup-x64.exe'
    $portable = Join-Path $dist 'NGineHub-portable-x64.zip'
    $checksums = Join-Path $dist 'SHA256SUMS.txt'
    & "$root\installer\package.ps1" -Bin $bin -Version $version -Out $installer

    # A release folder can also contain user profiles, logs and other binaries.
    # Store only named files, with no build paths or top-level directory.
    $files = foreach ($name in $payload) { Join-Path $bin $name }
    Compress-Archive -LiteralPath $files -DestinationPath $portable -Force
    $lines = foreach ($path in @($installer, $portable)) {
        $digest = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $([IO.Path]::GetFileName($path))"
    }
    [IO.File]::WriteAllText($checksums, ($lines -join "`n") + "`n", [Text.Encoding]::ASCII)
    Get-Item -LiteralPath $portable, $checksums
} finally {
    $env:CARGO_NET_OFFLINE = $previousOffline
    Pop-Location
}
