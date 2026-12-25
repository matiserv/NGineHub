# Pakowanie gotowych plików. Kompilację aplikacji wykonuje nadrzędny skrypt.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Bin,
    [Parameter(Mandatory)][ValidatePattern('^(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})$')][string]$Version,
    [Parameter(Mandatory)][string]$Out
)

$ErrorActionPreference = 'Stop'
foreach ($number in $Version.Split('.')) {
    if ([int]$number -gt 65535) { throw 'Each Windows version field must fit in 16 bits.' }
}

$source = Get-Item -LiteralPath $Bin
if (-not $source.PSIsContainer) { throw "Expected a directory: $Bin" }
$outputPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
if ([IO.Path]::GetExtension($outputPath) -ne '.exe') { throw "Expected an .exe file: $Out" }
[void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($outputPath))

function Find-NSISCompiler {
    $tool = Get-Command makensis.exe -CommandType Application -ErrorAction SilentlyContinue
    if ($tool) { return $tool.Source }
    foreach ($root in @(${env:ProgramFiles(x86)}, $env:ProgramFiles)) {
        $toolPath = "$root\NSIS\makensis.exe"
        if (Test-Path -LiteralPath $toolPath -PathType Leaf) { return $toolPath }
    }
    foreach ($root in @($env:LOCALAPPDATA, "$env:USERPROFILE\AppData\Local")) {
        $cache = "$root\electron-builder\Cache\nsis"
        if (Test-Path -LiteralPath $cache -PathType Container) {
            $tool = Get-ChildItem -LiteralPath $cache -Directory |
                Sort-Object Name -Descending |
                ForEach-Object { Join-Path $_.FullName 'makensis.exe' } |
                Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
                Select-Object -First 1
            if ($tool) { return $tool }
        }
    }
    throw 'Install NSIS 3 and add makensis.exe to PATH. https://nsis.sourceforge.io/'
}

$compiler = Find-NSISCompiler
& $compiler /V2 /WX /INPUTCHARSET UTF8 "/DBIN=$($source.FullName)" "/DVERSION=$Version" "/DOUT=$outputPath" "$PSScriptRoot\setup.nsi"
if ($LASTEXITCODE -ne 0) { throw "NSIS failed (exit code $LASTEXITCODE)." }
$installer = Get-Item -LiteralPath $outputPath
if ($installer.Length -eq 0) { throw 'NSIS returned an empty installer.' }
$installer
