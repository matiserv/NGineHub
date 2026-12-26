# NGineHub updates on Windows x64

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

Run `cargo test -p nginehub update::tests --locked` for offline tests that leave the installer untouched. After the first release, verify the full upgrade on a Windows x64 test machine, from detection of a newer tag through startup of the updated hub. The [GitHub Actions workflow](../.github/workflows/windows.yml) builds packages and publishes releases from new tags.
