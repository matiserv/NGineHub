$ErrorActionPreference = 'Stop'
$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework\v4.0.30319'
$compiler = Join-Path $framework 'csc.exe'
if (-not (Test-Path -LiteralPath $compiler -PathType Leaf)) {
    throw "Missing .NET Framework 4 compiler: $compiler"
}

# Każdy przykład to jeden plik Provider.cs. Pozostałe pliki trafiają do paczki.
foreach ($sample in 'sample-light', 'sample-mouse') {
    $source = Join-Path $PSScriptRoot $sample
    $package = Join-Path (Split-Path -Parent $PSScriptRoot) "target\sdk\$sample"
    New-Item -ItemType Directory -Force -Path $package | Out-Null
    $exe = Join-Path $package 'provider.exe'
    & $compiler /nologo /target:exe /optimize+ /warnaserror+ /codepage:65001 `
        /reference:System.Web.Extensions.dll "/out:$exe" (Join-Path $source 'Provider.cs')
    if ($LASTEXITCODE -ne 0) { throw "Compiler failed with exit code $LASTEXITCODE" }
    Get-ChildItem -LiteralPath $source -File | Where-Object Extension -in '.json', '.svg' |
        Copy-Item -Destination $package
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'LICENSE') -Destination $package
    Write-Host "Built $package"
}
