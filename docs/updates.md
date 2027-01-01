# NGineHub updates on Windows x64

Select **Check for updates** at the bottom of the **Dashboard**. NGineHub does not check on its own. If there is a newer version, **Download and install** starts the steps below.

The hub reads the [latest release metadata](https://docs.github.com/en/rest/releases/releases#get-the-latest-release) from the public GitHub API for [matiserv/NGineHub](https://github.com/matiserv/NGineHub/releases). It needs no token. The hub treats HTTP 404 as no available release. A private repository can produce the same response. GitHub rate limits, network problems and invalid metadata appear as errors.

## Installation checks

- The hub compares the `vMAJOR.MINOR.PATCH` tag with the running version using SemVer. It skips equal and older versions and rejects drafts, prereleases and tags with suffixes.
- A release must have exactly one asset named `NGineHub-Setup-x64.exe`. The hub checks the [GitHub asset metadata](https://docs.github.com/en/rest/releases/assets#get-a-release-asset) for the `uploaded` state, a size between 1 byte and 512 MiB and a SHA-256 `digest`. The URL must match `https://github.com/matiserv/NGineHub/releases/download/vMAJOR.MINOR.PATCH/NGineHub-Setup-x64.exe`.
- After confirmation, the hub downloads the installer into a random subdirectory of `%LOCALAPPDATA%\Temp\NGineHub`. It checks the length and SHA-256 digest of the file on disk. It [blocks writes and deletion](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew) from the start of verification until the wizard launches.
- The wizard installs NGineHub for the current user. A successful launch does not guarantee that installation finished. Portable users can download `NGineHub-portable-x64.zip` from the releases page.
- On failure, the hub tries to remove the download immediately. Windows locks an installer while it is running. The next update check removes leftover installers older than 10 minutes and leaves other files alone.

## Transport and trust

The hub locates the system copy of `curl.exe` through [GetSystemDirectoryW](https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getsystemdirectoryw), ignoring `PATH` and `.curlrc`. The check requires a version that supports [HTTPS and HTTP status reporting through `%{stderr}`](https://curl.se/docs/manpage.html#-w). The metadata request allows 2 MiB and 20 seconds with no redirects. The installer download allows 300 seconds and up to three HTTPS redirects for GitHub file delivery. Connections time out after 10 seconds.

This process trusts GitHub and accounts that can publish releases. A checksum from the same release detects corruption or changes to the downloaded file. It cannot independently establish publisher identity. Release files have no Authenticode signature, so SmartScreen may warn about an unknown publisher. Maintainers can enable [immutable releases](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases) in the repository.

## Build provenance

Starting with 0.2.0, GitHub Actions signs release provenance through [artifact attestations](https://docs.github.com/en/actions/security-for-github-actions/using-artifact-attestations/using-artifact-attestations-to-establish-provenance-for-builds). An attestation identifies the commit and workflow in this repository that produced the file. Verify it manually with the [GitHub CLI](https://cli.github.com/).

```powershell
gh attestation verify NGineHub-Setup-x64.exe --repo matiserv/NGineHub
```

Neither Windows nor the hub performs this attestation check automatically.

## Testing

Run `cargo test -p ngine-ui update::tests --locked` for offline tests that leave the installer untouched. Before publishing a release, verify the full upgrade on a Windows x64 test machine, from detection of a newer tag through startup of the updated hub. The [GitHub Actions workflow](../.github/workflows/windows.yml) builds packages and publishes releases from new tags.

## Updating or removing v0.5.1 on Windows

The desktop installer does not install or remove virtual controller drivers. [Analogue Xbox output](keyboard-controls.md#analogue-xbox-axes-on-windows) requires a separately installed driver. The pressure preview works without one.

Finish any clip exports before updating. If the recorder is still writing a clip or exporting a copy, the [installer](../installer/moments.nsh) waits up to about 30 seconds for the executable in that installation. Choose **Retry** after the export finishes, or cancel and try again later. A silent installation stops if the executable stays busy.

When removing the hub, the interactive uninstaller offers to restore the previous [LIGHTSYNC registrations](../sdk/game-rgb/logitech/README.md) if the NGine provider is installed. Windows may also ask to remove the locally trusted Chroma certificate. Silent removal skips these prompts. Both modes delete the local Chroma certificate file and its protected key. To undo the optional integrations before silent removal, turn them off in RGB Studio first.

## Installer recovery

Quit other installed or portable copies in this Windows session before
updating. Shutdown events use the application's identity throughout the
session and can close a portable copy running in another directory.
Keep the installer for the same version if an update is interrupted.
On rerun it checks `.nginehub-setup`, restores the old files recorded by
the active transaction, then retries the upgrade. A different version
stops on the recovery directory so that its payload list cannot be used to
remove another version's files. Back up files from `old` before manual repair.

The Windows packaging script builds the effect, pins its SHA-256 digest in
the audio helper, then pins the helper in the panel. The panel verifies and
holds the helper file through the elevation request. The helper verifies the
DLL before stopping audio and copies bytes from the verified handle. Use
`scripts/build-windows.ps1` for a complete package. Unpinned development
builds cannot install the effect. Hashes check build consistency. They do
not authenticate a replaced installation or replace publisher signatures.

The uninstaller checks [audio recovery](audio-restore.md) before returning
Logitech settings. It removes unchanged extracted OpenRGB files and leaves
modified directories, profiles and unresolved recovery records for inspection.
It also removes recent cached installers from recognised download directories
when Windows allows deletion. Other files and directory links are left alone.
PawnIO has its own installer and remains installed. Turn off the system audio
effects in AudioNGine [before you uninstall](audio-restore.md#removing-nginehub).
