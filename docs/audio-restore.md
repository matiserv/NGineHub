# AudioNGine session volume recovery

The direct Windows mixer adds every application to Game unless it is on the Chat
list or the user set it to **None**. Windows system sounds are not an application
and join a channel only when assigned. Chat takes precedence if an imported
profile puts an application on several lists. An application set to **None** keeps
its own volume and bypasses the equaliser, even if the profile still contains a
volume override for it. Setting it to **None** restores its base level. Releases
0.4.2 to 0.4.4 did not store that choice, so set such applications to **None**
again after updating. AudioNGine leaves the endpoint master volume and session
mute state alone.

## Volume changes

The session target is `V = Vbase × G`. The gain includes the channel balance,
the application setting, Game ducking and, when needed, the gain from the
equaliser. Each calculation starts from the same base. The Windows slider shows
the effective volume. Increasing it from 40% to 42% at 50% gain updates the base
from 80% to 84%. The base is capped at 100%. Removing an assignment preserves the
latest user adjustment.

The Windows volume mixer and Xbox Game Bar move the same session slider, and it
stays where the user puts it. When the requested level is above what the channel
allows, the base becomes 100% and the application setting takes the rest. At 12%
channel gain, moving the slider to 50% stores an application setting above 100%.
The setting is saved about 0.3 seconds after the slider stops and appears in the
**Mixer** page. **Match volumes** clears it. Later channel and dial changes scale
from the new level. Once the channel alone reaches 100%, the excess is dropped so
the dial works over its full travel. Lowering the slider removes the excess before
it lowers the base.

Three cases keep the channel in control. Below 0.1% channel gain, for example with
Game muted, the slider sets the base directly and stays silent. While Game is
ducked, a higher level takes effect after the conversation. During the first two
seconds of a session a change counts as the base, because players write their own
100% when they start.

Every session write carries a dedicated [Core Audio event context](https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nf-audiopolicy-iaudiosessionevents-onsimplevolumechanged).
The listener ignores AudioNGine's own changes and mute-only events. It only
signals the worker. The worker reads back the slider, checks it again just
before writing, and checks it on release. This also covers late or missing
notifications. Windows offers no atomic compare-and-set on the slider, so a
simultaneous change during the final system call can still race.

## Journal and recovery

`glosnosci.json` lives beside the engine executable. An exclusive file handle
prevents two workers from taking control at once. Each record belongs to a
specific output, [session](https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nf-audiopolicy-iaudiosessioncontrol2-getsessionidentifier)
and [instance](https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nf-audiopolicy-iaudiosessioncontrol2-getsessioninstanceidentifier).
The two session identifiers are stored as deterministic fingerprints to avoid
writing application paths to disk. A process ID is never a recovery key.
Concurrent or restarted sessions can inherit a saved base if the endpoint,
session identifier and last applied level match and the matching bases agree.
Each live instance keeps a separate record. Ambiguous bases are never swapped.

A new base or identity triggers one durable checkpoint. While only gains change,
the worker appends proposed and confirmed values to `glosnosci.json.steps`.
Recovery replays only the last complete record with the matching generation.
A steady level or 512 records triggers compaction. These intermediate writes
use the OS cache, so sudden power loss can lose recent steps. The durable
checkpoint uses write-through replacement with bounded sharing retries. A
failed journal write stops further attenuation. The journal stores the base
and target before calling Windows. When replacing an existing target it also
keeps the previous confirmed value until readback. A crash during that call
can leave either value in Windows. Once confirmed, only the last applied
value permits recovery. A different slider position is preserved.

The worker releases sessions on exit, including when a channel is disabled,
a program disappears or an output fails. Recovery retries available sessions
on startup and can also run after the worker stops, before removal or after
a crash. Call `sessions::recover()` from the engine directory with COM
initialised, after joining the worker. An unavailable or disconnected session
cannot be restored until Windows exposes it again. Its record stays pending.
Removing the application directory also removes any records left there.

A running hub watches the engine over a local pipe, so Audio needs only one
process. When the pipe closes without a farewell, the hub runs
`audiongine-engine.exe --audio-recover`, which restores the sound and exits.
Without the hub, or with a hub from another folder, the engine starts a small
companion of its own. The engine looks for a hub every five seconds and swaps
the watchers in either direction without a gap. Recovery waits until the owner
lock is free. If the engine and its watcher are killed together, startup
provides the next opportunity. On a device change the mixer worker revisits
pending sessions on other outputs without releasing its current output.
It retries about every five seconds because an application can start after
the output reappears. When the mixer is off, the running audio engine also
retries pending recovery on that interval.

The files `audiongine-output.state`, `audiongine-input.state` and
`audiongine-mute.state` track temporary default devices and microphone mute.
Each role is restored only if Windows still points to the device assigned by
AudioNGine. An unresolved default or damaged record prevents a new takeover
from replacing its baseline. During an active mix, retries skip the roles
and microphone currently in use. A microphone already muted when acquired
stays muted. When AudioNGine observes a manual unmute it relinquishes its
claim, preserving a later user mute. Two changes between observations or
while the engine is down cannot be distinguished from an unchanged mute.

Old journals contained only an executable name and a base volume. Those
entries survive under `legacy` when the journal is next saved. They lack the
output and last applied value needed to authorise automatic restoration.
The **Mixer** page shows the original levels. Select an output, run one instance
of the application, then restore its level or explicitly keep the current
setting. Mixing pauses for this operation. An unreadable session list, two
matching names or a changed output cancels restoration. A truncated file
blocks new attenuation until the user chooses to keep a .broken backup and
start again. A readable, unsupported format stays untouched.

Unmatched session records expire 30 days after the last observation. Older
records without timestamps get this full interval on first use. While the
mixer runs the **Mixer** page groups missing sessions by output. If a device returns
after expiry, check its Windows mixer manually. After an unexpected shutdown
AudioNGine leaves the microphone muted and flags it for review. Unmute in
Windows only when it is safe to do so.

## Removing NGineHub

Turn off **Separate EQs without added latency** and **Clean audio directly on the mic**
in AudioNGine first. The uninstaller does not remove these system effects. If one is
still installed, it asks whether to continue, with **No** as the default answer. A silent
uninstall stops with exit code 2.

After ordinary shutdown, the uninstaller runs
`audiongine-engine.exe --audio-restore-before-uninstall`. It waits up to
two seconds for ownership, makes one final restoration attempt, and checks
the remaining session and device records. Normal exit and updates do not
require every endpoint to be present. Legacy name-only entries need manual
recovery and keep the warning active until reviewed.

If recovery is incomplete, the interactive uninstaller offers three choices.

- **Yes** retries. Reconnect the affected devices and open the affected apps first.
- **No** continues removal. Recovery files remain in the installation directory.
  Windows volume or routing may still need manual adjustment. Automatic recovery
  becomes available again if AudioNGine is installed in that directory.
- **Cancel** retains the installation. Silent uninstall takes this option.
  To observe the child process exit code 2 on failure, run the NSIS
  uninstaller directly with `/S _?=C:\Users\example\AppData\Local\NGineHub`.
  Use the actual install path as the final unquoted argument. Without `_?=`
  the launcher can exit before the temporary copy finishes. With `_?=` the
  uninstaller executable may need separate cleanup after a successful exit.
  Removing the entire installation directory also removes the recovery files.

## Verification

Automated tests use temporary files, synthetic session identifiers, simulated
volume transitions and a local COM event sink. They cover interrupted writes,
recovery, independent outputs and instances, repeated turns, manual changes
at zero gain and on exit, excluded applications, observed manual unmute and
bounded retries for the owner lock. There was no sleep/resume, interactive
uninstall or physical headset test during this change.

An ignored test moves a real Windows session slider. It plays silence from a
second process and leaves other applications on that output out of the mix. Use a
virtual cable.

```powershell
$env:NGINE_TEST_OUTPUT = "CABLE Input"
cargo test -p steelngine-engine --lib a_real_windows_slider -- --ignored
```
