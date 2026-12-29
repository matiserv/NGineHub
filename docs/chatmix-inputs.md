# AudioNGine input devices and endpoint control on Windows

Choose the output in the mixer. Programs join **Game** by default and known voice apps join **Chat**. Selecting **None** returns a program's individual volume and keeps it out of direct processing. Choose the software slider for cross-brand control or the existing SteelSeries dial for its dedicated path. Selecting a source does not select a playback device. Changing the playback device keeps the balance.

## Input matrix

| Source and connection | What reaches AudioNGine | Limits |
| --- | --- | --- |
| Slider, [shortcuts](chatmix.md), [session SDK](../sdk/hub-api/README.md) | Absolute balance, relative change or center | Software mode, independent of headset brand |
| SteelSeries headset or station reporting Game and Chat | Existing SteelNGine hardware path | Dial mode owns the mix and refuses software writes |
| Ctrl+Alt+F9, F10, F11 | Toward Game, center, toward Chat | Optional global shortcuts with five-point steps |
| Standard media keys and wheels | Volume down, mute, volume up map to the same three actions | Explicit opt-in. The mapping is global. Leave it off for normal volume behavior. |
| USB keyboard or controller configured for F13, F14, F15 | Per-instance raw key events for the same three actions | The controller must report keyboard input. Protocol-specific wheels and internal audio controls may never emit those events. |
| HyperX Cloud Alpha 2 Wireless, USB dock `03F0:08BE` | Read the current Game/Chat setting through HyperNGine | Also excludes the dock sound card `03F0:0ABE` as a target for this source |
| ASUS ROG Delta II X `0B05:1DE5` | Experimental register read `12 80`, device panel write `51 80` | The physical dial and 10–20 scale direction still require a trace. No independent confirmation. |
| Logitech G35 `046D:0A15` | G1, G2 and G3 move toward Game, center and toward Chat | Five-point steps, separate for each USB instance. Close G HUB first. |
| Logitech ASTRO A50 Gen 5 `046D:0B1C` | Read the Game/Chat value | No hardware write from the mixer |
| Razer Kraken V4 Pro `0567/0568`, Kraken V4 `056B/056C`, Kraken Kitty V3 Pro `0587/0588` | Wired and wireless balance reads | [Razer PID matrix](razer-coverage.md) |
| Razer BlackShark V3 `0579/057A`, V3 Pro `0576/0577`, V3 for Xbox `0A51/0A58`, V3 Pro for Xbox `0A4E/0A55`, V3 for PlayStation `101E`, V3 Pro for PlayStation `101C/101B` | Read the balance register | A receiver has to report a valid position |
| Razer Audio Mixer `053E` | Relative level of faders 1 and 2 | Two silent channels give no reading |

The physical readback entries are candidates tested with synthetic reports. A readable setting does not establish that each turn is reported on every firmware. [HyperX documents the physical controls](https://supportcenter.hyperx.com/gl_ES/articles/cloud-alpha-2-wireless/cloud-alpha-2-wireless-controls-base-station/68f2c1b28499ea5a1e72979d). The [dock controller](https://github.com/l-r33/HyperX-Cloud-Alpha-2-Controller) also describes software access. A separate ASUS rotation event has not been confirmed. No additional proprietary Corsair or ROCCAT ChatMix report is assumed. Devices that mix internally can still use their own controls. Leave any internal mix centered when using software balance.

## Switching sources

The picker remembers up to two independent inputs in `chatmix-input.json`. A shared lock keeps two hub processes from claiming the same mapping. Global shortcuts and global media keys are mutually exclusive. Choose an exact USB instance for raw keys or hardware readback. A missing source leaves the slider available. Device readback requires an identifiable, separate output container to avoid doubling a mix. A HyperX station can therefore control a separate Logitech output when both are identifiable.

The first sample after selection, loss of a report, resume or a route change establishes a reference. Repeated samples cannot reverse a later slider change. In relative mode the next motion adds its difference. In absolute mode it follows the new position. In normal orientation the left stop always selects Game only, center restores equal gains and the right stop selects Chat only. The optional direction switch exchanges the stops. The gain curve approaches silence smoothly while preserving each application's own base volume. See [session recovery](audio-restore.md) for user changes, crashes and removal.

Local balance writes from Razer, ASUS or HyperX reset the reference for that physical source. Reads spanning a write are discarded. The selected reader reuses its HID connection until a read fails or the source changes. The HyperX station uses its existing writer. One missing SteelSeries battery reply invalidates the percentage while preserving the previous mix. Three missing connection replies mark the device offline. An explicit offline reply acts immediately.

## Endpoints and batteries

The Windows sound panel enumerates active output and input endpoints independently. A Game endpoint and a Chat endpoint can belong to the same physical device. An action targets the selected endpoint ID, direction and container. Volume, microphone level, mute, peak indication and default roles depend on Core Audio. The hardware support mask comes from `QueryHardwareSupport`. An OS control does not establish a vendor feature such as sidetone or onboard EQ. Changes to default roles are explicit. The mixer can follow the system default or stay with the selected output.

For a matching physical instance the battery panel prefers a valid recent native result, then an unambiguous Windows reading. USB battery reports require real capacities. Optional Bluetooth LE uses uncached Battery Level reads and keeps peripheral identities separate from the host radio. Unavailable or sleeping devices do not generate a synthetic percentage. A current sample is at most 75 seconds old. The settings page labels the last known value as stale after loss of the source and shows missing data when no value exists. Only current results feed notifications and the battery SDK. Both 0% and 100% are valid when actually reported. Charging can be unknown.

The automated tests use fake USB reports, a local event sink, loopback and temporary files. They do not measure perceived loudness, validate physical movement or certify recovery on an unplugged real device.
