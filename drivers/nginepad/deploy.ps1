# SPDX-License-Identifier: MPL-2.0
#Requires -Version 5.1
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)][ValidateSet('Install', 'Remove')][string]$Action,
    [Parameter(Mandatory)][string]$PackageDirectory,
    [ValidateRange(1, 4)][int]$Count = 1
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not [Environment]::Is64BitProcess -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64' -or
    $env:PROCESSOR_ARCHITEW6432 -or [Environment]::OSVersion.Version.Build -lt 22000) {
    throw 'Use native x64 Windows PowerShell on Windows 11 x64.'
}
if ($Action -eq 'Remove' -and $PSBoundParameters.ContainsKey('Count')) {
    throw 'Remove applies to the whole selected package. Omit -Count.'
}

# SetupAPI registers fixed, repeatable instance IDs. No test-only DevGen or
# external service is needed. WinTrust computes the catalog (SIP) hash for
# each file. A flat file hash is not an Authenticode hash for a PE image.
if (-not ('NGinePad.Deployment' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

[assembly: DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
namespace NGinePad {
    public static class Deployment {
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct Signer {
            public uint Size;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Catalog;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Publisher;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Version;
            public uint Score;
        }
        [StructLayout(LayoutKind.Sequential)]
        struct Device {
            public uint Size;
            public Guid Class;
            public uint Instance;
            public UIntPtr Reserved;
        }

        [DllImport("setupapi.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        static extern bool SetupVerifyInfFile(string inf, IntPtr platform, ref Signer signer);
        [DllImport("wintrust.dll", SetLastError = true, ExactSpelling = true, CharSet = CharSet.Unicode)]
        static extern IntPtr CryptCATOpen(string name, uint flags, IntPtr provider, uint version, uint encoding);
        [DllImport("wintrust.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
        static extern IntPtr CryptCATGetMemberInfo(IntPtr catalog, string tag);
        [DllImport("wintrust.dll")]
        static extern bool CryptCATClose(IntPtr catalog);
        [DllImport("wintrust.dll", SetLastError = true, ExactSpelling = true, CharSet = CharSet.Unicode)]
        static extern bool CryptCATAdminAcquireContext2(out IntPtr context, IntPtr subsystem, string hash, IntPtr policy, uint flags);
        [DllImport("wintrust.dll", SetLastError = true)]
        static extern bool CryptCATAdminCalcHashFromFileHandle2(IntPtr context, SafeFileHandle file, ref uint length, [Out] byte[] hash, uint flags);
        [DllImport("wintrust.dll")]
        static extern bool CryptCATAdminReleaseContext(IntPtr context, uint flags);
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool IsWow64Process2(IntPtr process, out ushort emulated, out ushort native);

        public static void CheckMembers(string inf, string cat, string dll) {
            ushort emulated, native;
            if (!IsWow64Process2(new IntPtr(-1), out emulated, out native)) throw new Win32Exception();
            if (emulated != 0 || native != 0x8664) throw new PlatformNotSupportedException("Native x64 required.");
            IntPtr context;
            if (!CryptCATAdminAcquireContext2(out context, IntPtr.Zero, "SHA256", IntPtr.Zero, 0))
                throw new Win32Exception();
            try {
                IntPtr catalog = CryptCATOpen(cat, 4, IntPtr.Zero, 0, 0); // CRYPTCAT_OPEN_EXISTING
                if (catalog == new IntPtr(-1)) throw new Win32Exception();
                try {
                    foreach (string path in new [] { inf, dll }) {
                        using (var stream = File.OpenRead(path)) {
                            uint size = 32;
                            var hash = new byte[size];
                            if (!CryptCATAdminCalcHashFromFileHandle2(context, stream.SafeFileHandle, ref size, hash, 0))
                                throw new Win32Exception();
                            string tag = BitConverter.ToString(hash).Replace("-", "");
                            if (size != 32 || CryptCATGetMemberInfo(catalog, tag) == IntPtr.Zero)
                                throw new InvalidDataException("Missing SHA-256 catalog entry for " + path);
                        }
                    }
                } finally { CryptCATClose(catalog); }
            } finally { CryptCATAdminReleaseContext(context, 0); }
        }

        public static string VerifySigner(string inf) {
            var signer = new Signer { Size = (uint)Marshal.SizeOf(typeof(Signer)) };
            if (!SetupVerifyInfFile(inf, IntPtr.Zero, ref signer)) throw new Win32Exception();
            // SIGNERSCORE_WHQL class. A locally trusted Authenticode signer
            // or a test certificate is insufficient for this installer.
            if ((signer.Score & 0xff000000u) != 0x0d000000u)
                throw new InvalidDataException("A Windows release-signed driver package is required.");
            return signer.Catalog;
        }

        [DllImport("setupapi.dll", SetLastError = true)]
        static extern IntPtr SetupDiCreateDeviceInfoList(ref Guid deviceClass, IntPtr window);
        [DllImport("setupapi.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        static extern bool SetupDiCreateDeviceInfo(IntPtr set, string instance, ref Guid deviceClass, string description, IntPtr parent, uint flags, ref Device device);
        [DllImport("setupapi.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        static extern bool SetupDiSetDeviceRegistryProperty(IntPtr set, ref Device device, uint property, byte[] bytes, uint size);
        [DllImport("setupapi.dll", SetLastError = true)]
        static extern bool SetupDiCallClassInstaller(uint function, IntPtr set, ref Device device);
        [DllImport("setupapi.dll")]
        static extern bool SetupDiDestroyDeviceInfoList(IntPtr set);

        public static void Register(int index) {
            if (index < 0 || index > 3) throw new ArgumentOutOfRangeException("index");
            Guid system = new Guid("4d36e97d-e325-11ce-bfc1-08002be10318");
            IntPtr set = SetupDiCreateDeviceInfoList(ref system, IntPtr.Zero);
            if (set == new IntPtr(-1)) throw new Win32Exception();
            try {
                var device = new Device { Size = (uint)Marshal.SizeOf(typeof(Device)) };
                string instance = @"ROOT\NGinePad\000" + index;
                byte[] ids = Encoding.Unicode.GetBytes("ROOT\\NGinePad\0\0");
                if (!SetupDiCreateDeviceInfo(set, instance, ref system, "NGinePad Virtual Controller", IntPtr.Zero, 0, ref device)
                    || !SetupDiSetDeviceRegistryProperty(set, ref device, 1, ids, (uint)ids.Length) // SPDRP_HARDWAREID
                    || !SetupDiCallClassInstaller(0x19, set, ref device)) // DIF_REGISTERDEVICE
                    throw new Win32Exception();
            } finally { SetupDiDestroyDeviceInfoList(set); }
        }
    }
}
'@
}

function Get-NGinePadPackage {
    $found = @(Get-WindowsDriver -Online | Where-Object {
        [IO.Path]::GetFileName($_.OriginalFileName) -eq 'NGinePad.inf'
    })
    if (!$found.Count) { return }
    if ($found.Count -ne 1 -or $found[0].Driver -notmatch '^oem[0-9]+\.inf$' -or
        $found[0].ProviderName -ne 'NGineHub' -or $found[0].ClassName -ne 'System') {
        throw 'Ambiguous or unrelated NGinePad package in the Driver Store.'
    }
    $store = [IO.Path]::GetDirectoryName($found[0].OriginalFileName)
    foreach ($name in $hashes.Keys) {
        if ((Get-FileHash -LiteralPath (Join-Path $store $name) -Algorithm SHA256).Hash -ne $hashes[$name]) {
            throw 'Different installed package. Remove it first with the matching signed release.'
        }
    }
    return $found[0].Driver
}

function Get-NGinePadNodes {
    param([string]$Published)
    foreach ($node in Get-PnpDevice) {
        if ($node.InstanceId -notlike 'ROOT\NGinePad\*' -and $node.HardwareID -notcontains 'ROOT\NGinePad') {
            continue
        }
        if (!$Published -or $node.InstanceId -notmatch '^ROOT\\NGinePad\\000[0-3]$' -or
            [guid]$node.ClassGuid -ne [guid]'4d36e97d-e325-11ce-bfc1-08002be10318' -or
            @($node.HardwareID).Count -ne 1 -or $node.HardwareID -notcontains 'ROOT\NGinePad') {
            throw "Unexpected device with the NGinePad ID: $($node.InstanceId)"
        }
        $driver = Get-PnpDeviceProperty -InstanceId $node.InstanceId -KeyName 'DEVPKEY_Device_DriverInfPath'
        if ($driver.Data -ne $Published) { throw "Different driver on $($node.InstanceId)." }
        $node
    }
}

function Invoke-NGinePadPnp {
    param([string[]]$Arguments)
    & (Join-Path ([Environment]::SystemDirectory) 'pnputil.exe') @Arguments
    if ($LASTEXITCODE -eq 3010) { throw 'Windows requires a restart. Restart and repeat the command.' }
    if ($LASTEXITCODE -ne 0) { throw "PnPUtil failed ($LASTEXITCODE)." }
}

if ($PackageDirectory -notmatch '^[A-Za-z]:[\\/]') { throw 'An absolute local package path is required.' }
$dir = [IO.DirectoryInfo]::new([IO.Path]::GetFullPath($PackageDirectory))
if ([IO.DriveInfo]::new($dir.Root.FullName).DriveType -ne [IO.DriveType]::Fixed) {
    throw 'Use a local fixed drive.'
}
for ($parent = $dir; $null -ne $parent; $parent = $parent.Parent) {
    if (!$parent.Exists -or $parent.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Package directories must exist and must not be links.'
    }
}
$locks = @()
$hashes = @{}
$inf = Join-Path $dir.FullName 'NGinePad.inf'
$cat = Join-Path $dir.FullName 'NGinePad.cat'
$dll = Join-Path $dir.FullName 'NGinePad.dll'
try {
    foreach ($file in @($inf, $cat, $dll)) {
        if ([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReparsePoint) {
            throw "Linked package file: $file"
        }
        $locks += [IO.File]::OpenRead($file)
        $hashes[[IO.Path]::GetFileName($file)] = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
    }
    $expected = Join-Path $PSScriptRoot 'NGinePad.inf'
    if ($hashes['NGinePad.inf'] -ne (Get-FileHash -LiteralPath $expected -Algorithm SHA256).Hash) {
        throw 'Use deploy.ps1 and NGinePad.inf from the exact same release.'
    }
    [NGinePad.Deployment]::CheckMembers($inf, $cat, $dll)
    if ((Get-AuthenticodeSignature -LiteralPath $cat).Status -ne 'Valid') {
        throw 'NGinePad.cat does not have a valid trusted signature.'
    }
    $verified = [NGinePad.Deployment]::VerifySigner($inf)
    if ((Get-FileHash -LiteralPath $verified -Algorithm SHA256).Hash -ne $hashes['NGinePad.cat']) {
        throw 'Windows verified a different catalog.'
    }
    $requested = @(0..($Count - 1) | ForEach-Object { "ROOT\NGinePad\000$_" })
    if ($WhatIfPreference) {
        $target = if ($Action -eq 'Install') { $requested -join ', ' } else { $dir.FullName }
        [void]$PSCmdlet.ShouldProcess($target, "$Action NGinePad")
        return
    }
    $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if (!$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Installation and removal require an elevated x64 Windows PowerShell.'
    }
    $published = Get-NGinePadPackage
    $nodes = @(Get-NGinePadNodes -Published $published)
    $ids = @($nodes | ForEach-Object { $_.InstanceId })
    if ($Action -eq 'Remove') {
        if (!$published) { Write-Output 'NGinePad is already absent.'; return }
        if (!$PSCmdlet.ShouldProcess("$published ($($ids -join ', '))", 'Remove NGinePad')) { return }
        foreach ($id in $ids) {
            Invoke-NGinePadPnp -Arguments @('/remove-device', $id)
        }
        # No /force or /uninstall. A package still in use must remain installed.
        Invoke-NGinePadPnp -Arguments @('/delete-driver', $published)
        if (Get-NGinePadPackage) { throw 'The package remains in the Driver Store.' }
        Write-Output 'NGinePad removed.'
        return
    }
    if (@($ids | Where-Object { $_ -notin $requested }).Count) {
        throw 'Remove NGinePad and install again to reduce the number of slots.'
    }
    if (!$PSCmdlet.ShouldProcess(($requested -join ', '), 'Install NGinePad')) { return }
    if (!$published) {
        Invoke-NGinePadPnp -Arguments @('/add-driver', $inf)
        $published = Get-NGinePadPackage
        if (!$published) { throw 'The verified package was not staged.' }
    }
    $created = @()
    try {
        for ($i = 0; $i -lt $Count; $i++) {
            if ($requested[$i] -notin $ids) {
                [NGinePad.Deployment]::Register($i)
                $created += $requested[$i]
            }
        }
        Invoke-NGinePadPnp -Arguments @('/add-driver', $inf, '/install')
        # UMDF may still be starting just after PnPUtil returns.
        for ($attempt = 0; ; $attempt++) {
            $current = @(Get-NGinePadNodes -Published $published)
            if ($current.Count -eq $Count -and !@($current | Where-Object {
                $_.Status -ne 'OK' -or $_.InstanceId -notin $requested
            }).Count) { break }
            if ($attempt -ge 9) { throw 'Windows did not start every requested NGinePad instance.' }
            Start-Sleep -Milliseconds 500
        }
    } catch {
        foreach ($id in $created) {
            try { Invoke-NGinePadPnp -Arguments @('/remove-device', $id) }
            catch { Write-Warning "Could not roll back newly registered $id. $_" }
        }
        throw
    }
    Write-Output "NGinePad ready ($published). $($requested -join ', ')"
} finally {
    foreach ($stream in $locks) { $stream.Dispose() }
}
