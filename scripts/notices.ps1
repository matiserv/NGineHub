[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string] $Out
)

$ErrorActionPreference = 'Stop'
$destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
& python -X utf8 (Join-Path $PSScriptRoot 'notices.py') --out $destination
if ($LASTEXITCODE -ne 0) {
    throw "THIRD-PARTY-NOTICES generation failed (exit $LASTEXITCODE)."
}
