# SPDX-License-Identifier: MIT
# MSVC Build Tools with Desktop C++ and Windows SDK. No Logitech redistributables.
[CmdletBinding()]
param(
    [string]$Out = (Join-Path $PSScriptRoot '..\..\..\target\lgs-test'),
    [switch]$Tests
)
$ErrorActionPreference = 'Stop'
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) { throw 'MSVC x86 and x64 build tools are required.' }
$vcVersion = (Get-Content -LiteralPath "$vs\VC\Auxiliary\Build\Microsoft.VCToolsVersion.default.txt" -Raw).Trim()
$vc = "$vs\VC\Tools\MSVC\$vcVersion"
$kits = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots').KitsRoot10
$sdk = Get-ChildItem -LiteralPath "$kits\Lib" -Directory |
    Where-Object { $_.Name -match '^10\.0\.\d+\.\d+$' -and (Test-Path "$($_.FullName)\um\x86\kernel32.lib") } |
    Sort-Object { [Version]$_.Name } -Descending | Select-Object -First 1 -ExpandProperty Name
if (!$sdk) { throw 'A Windows 10 or 11 SDK is required.' }
$bin = [IO.Directory]::CreateDirectory($Out).FullName
foreach ($arch in 'x86','x64') {
    $compiler = "$vc\bin\Hostx64\$arch\cl.exe"
    $flags = @('/nologo','/std:c++17','/W4','/WX','/MT','/O2','/EHsc','/utf-8','/guard:cf',
        "/I$vc\include", "/I$kits\Include\$sdk\shared", "/I$kits\Include\$sdk\um", "/I$kits\Include\$sdk\ucrt")
    $libs = @('/link','/INCREMENTAL:NO','/GUARD:CF','/DYNAMICBASE','/NXCOMPAT',
        "/LIBPATH:$vc\lib\$arch", "/LIBPATH:$kits\Lib\$sdk\um\$arch", "/LIBPATH:$kits\Lib\$sdk\ucrt\$arch")
    $dll = "$bin\ngine_led_$arch"
    & $compiler @flags /LD "$PSScriptRoot\provider.cpp" "/Fo$dll.obj" "/Fe$dll.dll" @libs "/IMPLIB:$dll.lib"
    if ($LASTEXITCODE) { throw "Cannot build $arch LED provider." }
    if ($Tests) {
        $test = "$bin\led_client_$arch"
        & $compiler @flags "$PSScriptRoot\tests\client.cpp" "/Fo$test.obj" "/Fe$test.exe" @libs
        if ($LASTEXITCODE) { throw "Cannot build $arch LED test client." }
    }
}
