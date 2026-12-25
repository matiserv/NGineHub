# Uruchamiaj testy z osobnym profilem, bez nadpisywania ustawień użytkownika.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$original = $env:LOCALAPPDATA
Push-Location -LiteralPath $root
try {
    foreach ($language in @('pl', 'en', 'de', 'fr')) {
        $profileDir = Join-Path $root "target\language-tests\$language"
        $settings = Join-Path $profileDir 'NGineHub'
        [void][IO.Directory]::CreateDirectory($settings)
        [IO.File]::WriteAllText((Join-Path $settings 'language.txt'), $language)
        $env:LOCALAPPDATA = $profileDir
        Write-Output "Testing NGineHub ($language)"
        & cargo test --workspace --lib --locked --no-fail-fast
        if ($LASTEXITCODE -ne 0) { throw "Language tests failed ($language)." }
    }
} finally {
    $env:LOCALAPPDATA = $original
    Pop-Location
}
