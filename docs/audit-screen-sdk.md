# ScreenNGine and SDK audit follow-up

These are implementation and software-test results. No physical display, headset,
controller or external sensor was used. SCR-08 tracks the same Switchblade issue
as DRA-09. It is included below to keep the cross-reference visible.

## ScreenNGine

| ID | Status | Change and verification boundary |
| --- | --- | --- |
| SCR-01 | Fixed | Check HWiNFO's four signature bytes in memory order and validate the version, bounds, sample age and units. Synthetic headers cover both byte orders. |
| SCR-02 | Fixed in code | Set authentication and impersonation on the WMI service and enumerator. Keep the COM apartment alive until the cached connection is released. Requires a local sensor publisher. |
| SCR-03 | Fixed | Catch unwinding from each output individually, discard the failed handle and wait before reopening it. A simulated panic leaves the next display usable. |
| SCR-04 | Fixed in code | On resume, reopen shared outputs and invalidate cached images on both primary and additional SteelSeries OLEDs. Reopening does not assume the previous frame survived. |
| SCR-05 | Fixed | New SteelSeries OLED projects and first SDK leases inherit one-pixel shifting and ten-minute inactivity blanking on Windows. Existing user choices remain authoritative. |
| SCR-06 | Bounded | Limit GIF dimensions, compressed input, total decoder reservations and fitted frame caching. Decoding adapts to demand. The 96 MiB reservation estimates decoder memory. Total process memory includes other allocations. |
| SCR-07 | Fixed | Retry failed sources with backoff and check file size and modification time. A test creates a previously missing image and observes recovery in the same renderer. |
| SCR-08 | Shared fix | See DRA-08 and DRA-09. Release borrowed handles before USB capture. After a partial Switchblade transfer, wait for a fresh connection before sending a new frame. |
| SCR-09 | Fixed in code | Retry Windows replacement errors 5 and 32 for up to 200 ms. Only persistent layouts request a durable flush. Unresolved collisions still return an error. |
| SCR-10 | Fixed | Playback skips unknown widget kinds. The editor flags unsupported or broken input and blocks replacement. Tests verify the original file survives unchanged. |
| SCR-11 | Fixed in code | An additional OLED that fails to open or write waits two seconds before retrying. Other instances keep their own schedules. |
| SCR-12 | Fixed | Inspect every mapped region before reading RTSS or HWiNFO. Reject uncommitted, guarded and inaccessible ranges. Tests check page protection and offset arithmetic. |
| SCR-13 | Fixed | Distinguish current numeric readings, expired readings and missing data. Zero remains valid. The five-second threshold applies independently to sources. |
| SCR-14 | Isolated | Separate workers for CPU and RAM, CPU temperature, GPU, FPS and player metadata. Linux playerctl and WinRT async waits have deadlines. A stalled provider can still delay its own group. |
| SCR-15 | Fixed in code | Release an unsuccessful NVML handle and retry after 30 seconds. Hardware reset behavior still requires a real driver test. |
| SCR-16 | Fixed | Check local path syntax before file metadata or reads in both the CSV and media paths. Reject UNC paths including forward slashes. A mapped drive may still refer to remote storage. |
| SCR-17 | Fixed | Check the output's deadline first. Cache layouts by file size and modification time and check lease age even without a file change. |
| SCR-18 | Updated | Corrected the four UI languages and [rendering guide](screen-renderer.md) for rule notices, pixel shift, timing, media and telemetry. |

Windows implementation references include
[WMI proxy security](https://learn.microsoft.com/en-us/windows/win32/wmisdk/setting-the-security-on-iwbemservices-and-other-proxies)
and [VirtualQuery](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualquery).

## Public SDK and local API

| ID | Status | Change and verification boundary |
| --- | --- | --- |
| SDK-01 | Already fixed | Confirmed the Windows archive and CI include the session client, both examples, README and tests. CI runs discovery after extracting the archive. |
| SDK-02 | Fixed | AudioNGine stores the temporary balance in memory with its own eight-second deadline. Ending a lease never rewrites the user's audio profile. Simulations cover interruption and local override. |
| SDK-03 | Fixed | The initial HTTP request has one five-second deadline for headers and body. A reader test verifies the deadline wins even when bytes are available. |
| SDK-04 | Fixed | Three event streams and three SDK sessions per key, with independent totals of 16 and 12 within the 32-connection budget. A second key can still open a stream. |
| SDK-05 | Fixed | Register streams under the grant lock, remove the grant before disconnecting streams, recheck before each event and clean up on exit. Tests cover late registration. |
| SDK-06 | Fixed | Before applying a command, check its deadline, exact grant, server generation and cancellation state on the UI thread. A 503 for queued work prevents its later execution. |
| SDK-07 | Fixed | A lost screen releases its own lease. Heartbeats and unrelated commands continue. Python tests cover a recoverable error during keepalive. |
| SDK-08 | Fixed | Set [SO_EXCLUSIVEADDRUSE](https://learn.microsoft.com/en-us/windows/win32/winsock/so-exclusiveaddruse) before Windows bind. A local socket test checks loopback exclusivity. |
| SDK-09 | Fixed | RGB Studio identifies the controlling program. Selecting a saved look ends the external lease. The latest lighting rule waits for release unless the user chooses another look. |
| SDK-10 | Fixed | Wake and join the listener on shutdown. A loopback test reopens the port immediately. An unrelated application already holding the port still prevents startup. |
| SDK-11 | Fixed in code | Use a private cache directory and atomic replacement from a private temporary file. The POSIX test checks directory mode 0700 and key mode 0600. |
| SDK-12 | Fixed | Limit waits for session input to 100 ms before rechecking cancellation. A loopback test revokes an idle connection without sending another heartbeat. |
| SDK-13 | Fixed | Invalid lighting updates preserve an existing lease. A failed first write releases its claim. |
| SDK-14 | Fixed | Ignore optional greeting fields. Distinguish malformed greetings from incompatible protocol versions. Both paths have loopback tests. |
| SDK-15 | Fixed | Python waits up to eight seconds for socket operations. Each internal pipe exchange shares one two-second budget between connecting and receiving. |
| SDK-16 | Fixed | Report connection and malformed-reply failures as SessionError. Cache separately per permission and forget a revoked key after 401. Never replay a command automatically. |
| SDK-17 | Fixed | Reject every Origin header, including the literal null. The HTTP regression test also retains direct local access. |
| SDK-18 | Fixed for the running host | Keep a revoked grant out of memory even when saving fails. A failed write is reported. Restore write access and save before restarting to persist the revocation. |
| SDK-19 | Fixed | Renew only the display lease timestamp and read profile summaries in a background task. A lease heartbeat does not signal a lighting change. |
| SDK-20 | Fixed | The legacy pipe and CLI accept only four public commands. Internal requests have a separate local transport. Legacy access still depends on the Windows session and does not require SDK keys. |
| SDK-21 | Fixed | Pairing requests and notifications describe the requested action in all four languages. Reject invisible or direction-changing names. |
| SDK-22 | Fixed for new saves | Separate SDK grants from legacy grants in api.json. Preserve unknown scopes without granting any rights. A downgrade that rewrites the file may discard newer fields. |
| SDK-23 | Fixed | Test a missing display followed by release_mix and ping. The Windows adapter can release the mix even after losing its screen. |
| SDK-24 | Fixed | Include assignments for devices in the latest inventory. Return unavailable for unreadable profile data. Expose executable basenames and flags, excluding full paths and macro contents. |

The ChatMix portion of AUD-22 also logs listener errors and retries after a
one-second delay. A client timeout cannot be used to infer whether an operation
already delivered to hardware took effect. Query state before retrying a step.

## Reproducible checks

```text
cargo test --locked --offline -p ngine-core -p ngine-ui -p steelngine-engine --lib -- api:: chatmix:: remote:: screen:: screens:: telemetry:: extra_oled:: game_profiles::
python -B -m unittest discover -s sdk/hub-api
python -B scripts/check_ui_architecture.py
python -B -m unittest discover -s scripts -p test_ui_architecture.py
```

See the [session API](../sdk/hub-api/README.md), [HTTP guide](api.md),
[ChatMix CLI](chatmix.md) and [OLED guide](screen-oled.md) for client behavior.
