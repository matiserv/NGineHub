$ErrorActionPreference = 'Stop'
$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework\v4.0.30319'
$compiler = Join-Path $framework 'csc.exe'
if (-not (Test-Path -LiteralPath $compiler -PathType Leaf)) {
    throw "Missing .NET Framework 4 compiler: $compiler"
}

$source = Join-Path $PSScriptRoot 'sample-light'
$package = Join-Path (Split-Path -Parent $PSScriptRoot) 'target\sdk\sample-light'
New-Item -ItemType Directory -Force -Path $package | Out-Null
$exe = Join-Path $package 'provider.exe'
& $compiler /nologo /target:exe /optimize+ /warnaserror+ /codepage:65001 `
    /reference:System.Web.Extensions.dll "/out:$exe" (Join-Path $source 'Provider.cs')
if ($LASTEXITCODE -ne 0) { throw "Compiler failed with exit code $LASTEXITCODE" }
Copy-Item -LiteralPath (Join-Path $source 'integration.json') -Destination $package
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'LICENSE') -Destination $package
Write-Host "Built $package"
