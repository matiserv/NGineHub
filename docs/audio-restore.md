# AudioNGine session volume recovery

The direct Windows mixer changes only the sessions assigned to Game or Chat.
Chat takes precedence if an imported profile puts an application on both lists.
An unassigned application keeps its own volume and bypasses the equaliser, even
if the profile still contains a volume override for it. Moving a session off
both lists restores its base level. AudioNGine leaves the endpoint master
volume and session mute state alone.

## Volume changes

The session target is `V = Vbase × G`. The gain includes the channel balance,
the application setting, Game ducking and, when needed, the gain from the
equaliser. Each calculation starts from the same base. Moving the Windows
slider to 80% sets a new base of 80%, including at zero gain. At 50% gain the
resulting output is 40%. Disabling the mix returns it to 80%.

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
A restarted program can inherit its record when exactly one matching instance
and one record exist on that output.

All new attenuations in a mixer step share an atomic file replacement. A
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

An engine companion watches a private pipe. Unexpected EOF triggers recovery
once the owner lock is free. If both processes are killed together, startup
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
The old values remain available for manual recovery in the Windows mixer.
A malformed journal is left untouched and blocks new attenuation.

## Removing NGineHub

After ordinary shutdown, the uninstaller runs
`audiongine-engine.exe --audio-restore-before-uninstall`. It waits up to
two seconds for ownership, makes one final restoration attempt, and checks
the remaining session and device records. Normal exit and updates do not
require every endpoint to be present. Legacy name-only entries need manual
recovery and are excluded from this check.

If recovery is incomplete, the interactive uninstaller offers three choices.

- **Yes** retries. Reconnect the affected devices and open the affected apps first.
- **No** continues removal. Recovery files remain in the installation directory.
  Windows volume or routing may still need manual adjustment. Automatic recovery
  becomes available again if AudioNGine is installed in that directory.
- **Cancel** retains the installation. Silent uninstall takes this option and
  returns exit code 2 when the check fails.

## Verification

Automated tests use temporary files, synthetic session identifiers, simulated
volume transitions and a local COM event sink. They cover interrupted writes,
recovery, independent outputs and instances, repeated turns, manual changes
at zero gain and on exit, unassigned applications, observed manual unmute and
bounded retries for the owner lock. There was no live endpoint, sleep/resume,
interactive uninstall or physical headset test during this change.
