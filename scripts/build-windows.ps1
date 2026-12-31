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

function New-SdkArchive([string]$Path, [string[]]$Entries, [switch]$Flat, [hashtable]$Extra = @{}) {
    # Package only named source files. A developer directory may contain local providers.
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $buffer = [IO.MemoryStream]::new()
    try {
        $zip = [IO.Compression.ZipArchive]::new($buffer, [IO.Compression.ZipArchiveMode]::Create, $true)
        try {
            foreach ($entry in $Entries) {
                $source = Join-Path $root $entry
                $name = if ($Flat) { [IO.Path]::GetFileName($entry) } else { $entry }
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $source, $name)
            }
            foreach ($name in $Extra.Keys) {
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $Extra[$name], $name)
            }
        } finally {
            $zip.Dispose()
        }
        [IO.File]::WriteAllBytes($Path, $buffer.ToArray())
    } finally {
        $buffer.Dispose()
    }
}

Push-Location -LiteralPath $root
try {
    if ($Offline) { $env:CARGO_NET_OFFLINE = 'true' }
    $version = Get-WorkspaceVersion
    if ($Tag -and $Tag -cne "v$version") {
        throw "Tag $Tag does not match Cargo.toml (expected v$version)."
    }
    $metadata = & cargo metadata --format-version 1 --no-deps --locked
    if ($LASTEXITCODE -ne 0) { throw 'Could not locate the Cargo target directory.' }
    $target = ($metadata | ConvertFrom-Json).target_directory
    if ($env:CARGO_BUILD_TARGET) { $target = Join-Path $target $env:CARGO_BUILD_TARGET }
    $bin = Join-Path $target 'release'
    # Check the locked dependency sources before the three release builds.
    $notices = Join-Path $bin 'THIRD-PARTY-NOTICES.txt'
    & "$PSScriptRoot\notices.ps1" -Out $notices
    if ((Get-Item -LiteralPath $notices).Length -eq 0) { throw 'Empty third-party notices.' }

    if (-not $SkipBuild) {
        # Keep the feature set identical for all three builds. Only the crates
        # reading these compile-time values (and dependents) need rebuilding.
        $oldEffect = $env:NGINE_EFFECT_SHA256
        $oldHelper = $env:NGINE_AUDIO_SHA256
        try {
            $env:NGINE_AUDIO_SHA256 = $null
            $env:NGINE_EFFECT_SHA256 = $null
            & cargo build --release --workspace --locked
            if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
            $effect = Join-Path $bin 'steelngine_effect.dll'
            $helper = Join-Path $bin 'audiongine-engine.exe'
            $env:NGINE_EFFECT_SHA256 = (Get-FileHash -LiteralPath $effect -Algorithm SHA256).Hash
            & cargo build --release --workspace --locked
            if ($LASTEXITCODE -ne 0) { throw 'Audio helper build failed.' }
            $env:NGINE_AUDIO_SHA256 = (Get-FileHash -LiteralPath $helper -Algorithm SHA256).Hash
            & cargo build --release --workspace --locked
            if ($LASTEXITCODE -ne 0) { throw 'Audio panel build failed.' }
            if ((Get-FileHash -LiteralPath $effect -Algorithm SHA256).Hash -ne $env:NGINE_EFFECT_SHA256 -or
                (Get-FileHash -LiteralPath $helper -Algorithm SHA256).Hash -ne $env:NGINE_AUDIO_SHA256) {
                throw 'Audio payload changed during packaging.'
            }
        } finally {
            $env:NGINE_EFFECT_SHA256 = $oldEffect
            $env:NGINE_AUDIO_SHA256 = $oldHelper
        }
    }
    $payload = @(
        'nginehub.exe', 'audiongine.exe', 'steelngine.exe', 'hyperngine.exe', 'logingine.exe',
        'gigangine.exe', 'gainngine.exe', 'razengine.exe', 'nubingine.exe', 'darkngine.exe', 'genengine.exe', 'asungine.exe', 'corsngine.exe',
        'lumingine.exe', 'wootngine.exe', 'qmkngine.exe', 'rocngine.exe', 'endongine.exe', 'coolngine.exe', 'mystngine.exe', 'aimngine.exe', 'padngine.exe',
        'ngine-chatmix.exe',
        'audiongine-engine.exe', 'steelngine-engine.exe', 'logingine-engine.exe', 'momentsngine.exe',
        'steelngine_effect.dll', 'lifengine_ets2.dll'
    )
    foreach ($name in $payload) {
        Assert-X64Binary (Join-Path $bin $name)
    }

    # Also validate prebuilt files supplied by -SkipBuild. Never execute them.
    & python -IB "$PSScriptRoot\check_audio_pins.py" $bin
    if ($LASTEXITCODE -ne 0) { throw 'Audio package integrity check failed.' }

    $payload += 'THIRD-PARTY-NOTICES.txt'
    $bundleArgs = @('windows', $bin)
    if ($Offline) { $bundleArgs += '--offline' }
    & python -IB "$PSScriptRoot\openrgb.py" @bundleArgs
    if ($LASTEXITCODE -ne 0) { throw 'OpenRGB verification failed.' }
    $previousTestDir = $env:NGINE_TEST_OPENRGB_DIR
    try {
        $env:NGINE_TEST_OPENRGB_DIR = $bin
        & cargo test --locked -p ngine-core --lib openrgb::managed::tests::real_server_without_hardware -- --ignored --exact
        if ($LASTEXITCODE -ne 0) { throw 'OpenRGB private server test failed.' }
    } finally {
        $env:NGINE_TEST_OPENRGB_DIR = $previousTestDir
    }
    $payload += 'OpenRGB.zip', 'OpenRGB-LICENSE.txt', 'OpenRGB-source.tar.gz'

    # -Offline is propagated by CARGO_NET_OFFLINE above. Stage the standalone
    # console only, without installing Intel's service or running its binaries.
    & python -IB "$PSScriptRoot\presentmon.py" $bin
    if ($LASTEXITCODE -ne 0) { throw 'PresentMon verification failed.' }
    Assert-X64Binary (Join-Path $bin 'PresentMon.exe')
    $payload += 'PresentMon.exe', 'PresentMon-LICENSE.txt', 'PresentMon-THIRD_PARTY.txt'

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
    # Controller authors can use a small client bundle with a running hub.
    $chatMixSdk = Join-Path $dist 'NGineHub-ChatMix-SDK.zip'
    $client = @(
        (Join-Path $bin 'ngine-chatmix.exe'),
        (Join-Path $root 'examples\chatmix.py'),
        (Join-Path $root 'docs\chatmix.md'),
        $notices
    )
    Compress-Archive -LiteralPath $client -DestinationPath $chatMixSdk -Force
    # The C# sample expects sdk/ and target/ side by side. Python demos run in place.
    $integrationSdk = Join-Path $dist 'NGineHub-Integration-SDK.zip'
    New-SdkArchive -Path $integrationSdk -Entries @(
        'sdk/LICENSE', 'sdk/README.md', 'sdk/build.ps1', 'sdk/test.ps1',
        'sdk/sample-light/Provider.cs', 'sdk/sample-light/integration.json',
        'sdk/sample-mouse/Provider.cs', 'sdk/sample-mouse/integration.json',
        'sdk/sample-mouse/mouse.svg',
        'sdk/sample-device/integration.json', 'sdk/sample-device/keyboard.svg'
    )
    $oledSdk = Join-Path $dist 'NGineHub-OLED-SDK.zip'
    New-SdkArchive -Path $oledSdk -Flat -Entries @(
        'sdk/LICENSE', 'sdk/oled/README.md', 'sdk/oled/oled.py', 'sdk/oled/demo.py',
        'sdk/oled/test_oled.py', 'sdk/oled/test_pipe.py'
    )
    $gameRgbSdk = Join-Path $dist 'NGineHub-Game-RGB-SDK.zip'
    $chroma = Join-Path $bin 'ngine_chroma.dll'
    Assert-X64Binary $chroma
    New-SdkArchive -Path $gameRgbSdk -Flat -Extra @{
        'ngine_chroma.dll' = $chroma
        'native/README.md' = (Join-Path $root 'sdk/game-rgb/native/README.md')
        'logitech/README.md' = (Join-Path $root 'sdk/game-rgb/logitech/README.md')
        'THIRD-PARTY-NOTICES.txt' = $notices
    } -Entries @(
        'sdk/game-rgb/LICENSE', 'sdk/game-rgb/README.md', 'sdk/game-rgb/game_rgb.py',
        'sdk/game-rgb/demo.py', 'sdk/game-rgb/test_game_rgb.py',
        'sdk/game-rgb/lightsync.py', 'sdk/game-rgb/test_lightsync.py',
        'sdk/game-rgb/events.py', 'sdk/game-rgb/test_events.py'
    )
    $apiSdk = Join-Path $dist 'NGineHub-API-SDK.zip'
    New-SdkArchive -Path $apiSdk -Flat -Entries @(
        'sdk/LICENSE', 'docs/api.md', 'sdk/hub-api/hub.py', 'sdk/hub-api/demo.py',
        'sdk/hub-api/test_hub.py', 'sdk/hub-api/README.md', 'sdk/hub-api/ngine_sdk.py',
        'sdk/hub-api/chatmix.py', 'sdk/hub-api/oled_text.py', 'sdk/hub-api/test_session.py'
    )
    $effectSdk = Join-Path $dist 'NGineHub-RGB-Effect-SDK.zip'
    New-SdkArchive -Path $effectSdk -Entries @(
        'sdk/rgb-effect/LICENSE', 'sdk/rgb-effect/README.md',
        'sdk/rgb-effect/examples/aurora.txt', 'sdk/rgb-effect/examples/embers.txt',
        'sdk/rgb-effect/examples/equalizer.txt', 'sdk/rgb-effect/examples/fireworks.txt',
        'sdk/rgb-effect/examples/lighthouse.txt', 'sdk/rgb-effect/examples/rain.txt'
    )
    $archives = @(
        $portable, $chatMixSdk, $integrationSdk, $oledSdk, $gameRgbSdk, $apiSdk, $effectSdk
    )
    $lines = foreach ($path in (@($installer) + $archives)) {
        $digest = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $([IO.Path]::GetFileName($path))"
    }
    [IO.File]::WriteAllText($checksums, ($lines -join "`n") + "`n", [Text.Encoding]::ASCII)
    Get-Item -LiteralPath ($archives + $checksums)
} finally {
    $env:CARGO_NET_OFFLINE = $previousOffline
    Pop-Location
}
