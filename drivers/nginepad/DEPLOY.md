# NGinePad on Windows 11 x64

## Build and validate

Use Visual Studio 2022 Build Tools with MSVC x64 and Windows SDK 10.0.26100.0. Obtain the [Microsoft WDK x64 NuGet package](https://www.nuget.org/packages/Microsoft.Windows.WDK.x64/10.0.26100.6584). The tested package is version 10.0.26100.6584, SHA-256 `C393D03DFB640B5C92F546B32F6770EF68CD3AAF691956E7D66D8E2C28A1B55E`. Extract it and point `-WdkRoot` to the inner `c` directory. From a normal PowerShell session in the repository root, run

```powershell
.\drivers\nginepad\build.ps1 -WdkRoot 'C:\SDKs\WDK\c'
```

The build runs the owner, watchdog and XUSB wire tests before producing the driver. See the [control protocol](../../docs/nginepad-protocol.md) and the [separate XInput process check](../../docs/keyboard-controls.md#verifying-output-from-another-process). For the latter, set `$env:NGINE_TEST_PAD = 'NGinePad'` so a compatibility backend cannot produce a false pass.

## Deployment

`build.ps1` creates an **unsigned** UMDF 2.33 package in `target\nginepad`. InfVerif checks the INF and Inf2Cat builds a catalog. Neither step signs the driver. The release must go through [Microsoft driver signing](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/driver-signing) before installation. Keep signed files outside the build output.

Use the matching release of `deploy.ps1` and its reference `NGinePad.inf`. Save `NGinePad.inf`, `NGinePad.dll` and the signed `NGinePad.cat` together in a protected directory on a local fixed drive. Keep this exact package for removal. Close NGineHub and games before changing the installation.

From the repository root, preview the package in a native x64 PowerShell session. The preview checks the files and signature before any system inventory or changes. An unsigned build must fail here.

```powershell
$package = 'C:\Drivers\NGinePad'
.\drivers\nginepad\deploy.ps1 -Action Install -PackageDirectory $package -Count 2 -WhatIf
```

For installation, use an elevated x64 Windows PowerShell with the built-in DISM and PnpDevice modules.

```powershell
.\drivers\nginepad\deploy.ps1 -Action Install -PackageDirectory 'C:\Drivers\NGinePad' -Count 2
```

Choose 1–4 slots. The default is one. Repeating the command keeps existing slots and can add more. Each slot has a persistent device under **System devices**, from `ROOT\NGinePad\0000` to `ROOT\NGinePad\0003`. Windows loads the DLL from the Driver Store via [its UMDF reflector](https://learn.microsoft.com/en-us/windows-hardware/drivers/wdf/adding-the-reflector). Local interactive processes can read and write the device. Network and Remote Desktop logons are denied. A game sees a controller only while a local client has claimed that slot. XInput assigns player numbers independently.

To remove all slots, reduce their number or change versions, first remove the installed release with the matching package.

```powershell
.\drivers\nginepad\deploy.ps1 -Action Remove -PackageDirectory 'C:\Drivers\NGinePad'
```

The script checks [Windows driver trust](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/using-setupapi-to-verify-driver-authenticode-signatures), both SHA-256 catalog entries, the published package and the exact device IDs. It refuses ambiguous or mismatched installations. On failure it tries to remove only newly created slots. A staged package can remain. If Windows requests a restart, restart manually and repeat the command. The script never forces package deletion or changes signing policy.
