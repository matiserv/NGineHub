# SPDX-License-Identifier: MPL-2.0
# Compile and validate an unsigned UMDF driver, without registering anything.
[CmdletBinding()]
param(
    [string] $WdkRoot = "$PSScriptRoot\..\..\target\padtools\wdk\c",
    [string] $SdkRoot = "${env:ProgramFiles(x86)}\Windows Kits\10",
    [string] $Sdk = '10.0.26100.0',
    [string] $Target = "$PSScriptRoot\..\..\target\nginepad"
)
$ErrorActionPreference = 'Stop'
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) { throw 'MSVC x64 build tools are required' }
$version = (Get-Content "$vs\VC\Auxiliary\Build\Microsoft.VCToolsVersion.default.txt" -Raw).Trim()
$vc = "$vs\VC\Tools\MSVC\$version"
$tools = "$vc\bin\Hostx64\x64"
$kit = (Resolve-Path -LiteralPath $WdkRoot).Path
$out = (New-Item -ItemType Directory -Force -Path $Target).FullName
$objects = (New-Item -ItemType Directory -Force -Path "$out-obj").FullName
$includes = @("$vc\include", "$kit\Include\wdf\umdf\2.33", "$kit\Include\$Sdk\um", "$kit\Include\$Sdk\shared",
              "$SdkRoot\Include\$Sdk\um", "$SdkRoot\Include\$Sdk\shared", "$SdkRoot\Include\$Sdk\ucrt")
$flags = @('/nologo', '/std:c++17', '/O2', '/MT', '/W4', '/WX', '/utf-8', '/guard:cf', '/GS', '/permissive-')
$flags += $includes | ForEach-Object { "/external:I$_" }
$flags += @('/external:W0','/DWIN32_LEAN_AND_MEAN','/D_AMD64_', '/D_WIN32_WINNT=0x0A00',
            '/DUMDF_VERSION_MAJOR=2','/DUMDF_VERSION_MINOR=33','/DUMDF_MINIMUM_VERSION_REQUIRED=33',
            '/DUMDF_USING_NTSTATUS','/DUNICODE','/D_UNICODE')
$libs = @("/LIBPATH:$vc\lib\x64","/LIBPATH:$SdkRoot\Lib\$Sdk\um\x64","/LIBPATH:$SdkRoot\Lib\$Sdk\ucrt\x64")
& "$tools\cl.exe" @flags "$PSScriptRoot\xusb_tests.cpp" "/Fo$objects\xusb_tests.obj" "/Fe$objects\xusb_tests.exe" /link @libs /guard:cf /INCREMENTAL:NO
if ($LASTEXITCODE) { throw 'Protocol test compilation failed' }
& "$objects\xusb_tests.exe"
if ($LASTEXITCODE) { throw 'Protocol checks failed' }
& "$tools\cl.exe" @flags /LD "$PSScriptRoot\driver.cpp" "/Fo$objects\NGinePad.obj" "/Fe$out\NGinePad.dll" /link @libs /SUBSYSTEM:WINDOWS /DYNAMICBASE /NXCOMPAT /guard:cf /CETCOMPAT /INCREMENTAL:NO "/IMPLIB:$objects\NGinePad.lib" "$kit\Lib\wdf\umdf\x64\2.33\WdfDriverStubUm.lib" ntdll.lib kernel32.lib
if ($LASTEXITCODE) { throw 'UMDF compilation failed' }
Copy-Item -LiteralPath "$PSScriptRoot\NGinePad.inf" -Destination $out
& "$kit\tools\$Sdk\x64\infverif.exe" /w "$out\NGinePad.inf"
if ($LASTEXITCODE) { throw 'INF validation failed' }
& "$kit\tools\$Sdk\x64\infverif.exe" /h "$out\NGinePad.inf"
if ($LASTEXITCODE) { throw 'Driver package validation failed' }
& "$kit\bin\$Sdk\x86\Inf2Cat.exe" "/driver:$out" /os:10_CO_X64,10_NI_X64,10_GE_X64
if ($LASTEXITCODE) { throw 'Catalogue generation failed' }
Write-Output "Unsigned NGinePad package built in $out"
