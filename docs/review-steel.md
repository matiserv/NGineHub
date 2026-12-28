# SteelNGine — overview and verification

The [integration catalog](../integrations/steel/README.md#devices) includes 179 entries with 178 distinct names: 56 headsets, 71 mice, 37 keyboards, 11 mouse pads, 2 microphones, and 2 speaker sets. Separate receivers, wired versions, and hardware revisions may have different USB identifiers. The original project reported hardware tests with Arctis Nova Pro Wireless, Rival 5 and Apex 7 TKL. No commands were sent to the devices during this review.

## Device settings

Mouse, keyboard, headset, mouse pad, microphone and speaker controls use the shared device panel. Open **Tools → Screens** for [OLED projects](screen-oled.md), **Tools → AudioNGine** for the mixer, software equalizer and microphone, or **Macros** for input sequences.

- The HID handle belongs to the engine. The panel sends it a query for one instance, indicated by a USB identifier, and the engine returns it to the thread holding the device. A second unit of the same model gets its own short-lived connection.
- Writing occurs only upon clicking. Timers that saved station and headset settings after two seconds have been removed. Nothing is sent without changes.
- After writing, the engine reads the device up to four times and compares values. The engine reports a mismatch as an error. Only reading is repeated.
- A save sends only what the user changed, also on a device that never reports its settings. The initial values on the page are a guess, so they stay out of the device.
- Apex 5, 7 and Pro report their active profile. If it is not the one on the page, the engine writes nothing and asks for a new read.
- Nova Pro stations take the stream levels together, and the equalizer bands together. The engine reads the current ones first, so a change made in the station menu survives.
- Writing also saves lighting. During this time, the engine replaces the animation frame with a selected solid color or sends the lighting to the keyboard, then restores the animation.
- Values that the device does not provide are marked by the panel. It then shows what the app itself saved in this instance (`saved` in `steelngine.json`). Changing the profile on the keyboard removes these values.

### Mice

Sensitivity, polling rate, buttons, and idle times are saved to the mouse memory with a write command specific to each of the 76 variants. The app sends only the changed parts and one write command.

- Only the save button triggers a write. Connection, game, and lighting effects change at most the volatile memory.
- All DPI levels go to the mouse in one save, and so do all buttons. Until the app has saved them once, the panel warns that the mouse will get the values on the page.
- A sleeping wireless mouse loses commands, so it must respond to a battery query before writing.
- Game sensitivity works after the first sensitivity save from the panel, because only then is it known what to revert to.
- Until the first panel save, the app continues to load the legacy file on connection. The first save transfers the entire profile to the mouse.
- Rival 5 (`183C`, `183E`) can save colors itself, so it receives 30 frames per second unless you choose 60 Hz in the RGB zone settings.
- Commands `91` and `D1` restore factory settings and save them immediately. The test ensures no mouse receives them.

### Onboard persistence

| Devices | Write |
|---|---|
| 76 mouse variants, Rival 50 MSI, The Sims 4, Aerox 3 Wireless Gen 2 via cable | in mouse |
| Apex 5 and 7 (`161C`, `1650`, `1612`, `1652`, `1618`) | `09 <profile>` in active profile; unknown profile number prevents write |
| Apex Pro, Pro TKL, Pro Gen 3 (`1610`, `1614`, `1640`) | as above, but only for version 4.16, for which commands are described |
| Apex 3, 150, 100, M400, M500, M800, 350, 300, [RAW], (2014) | `09 00` |
| Arctis and Nova with write command, Nova Pro stations, Alias, Alias Pro, Arena 7 and 9 | in headset, station, or device |
| Arctis Pro Wireless (`1290`) | `90 AA`, according to the corrected source |
| QcK Prism, hard (`1507`) | `09` |

Settings on the following models last until power is disconnected — Apex Pro TKL 2023 and Gen 3, all Apex Pro Mini and wireless TKL, Apex 3 TKL, 9, M650 and M750, QcK cloth mouse pads, Arctis 5 and related, Siberia, Sensei Wireless, Sensei [RAW] Optical, and Aerox 3 Wireless Gen 2 via receiver.

### Hall Effect Keyboards

- Actuation point and Rapid Trigger use the [steelmc](https://github.com/milescoviello/steelmc) (MIT) tables, separate for each model. The dependency is not linear, so the app does not calculate anything between values.
- In Apex Pro, Pro TKL, and Pro Gen 3, Rapid Tap pairs set elsewhere remain in place. In other models, there is one switch that uses pairs saved on the keyboard, factory default A and D.
- Wired Apex Pro TKL 2023 (`1628`) and Gen 3 (`1642`) work differently. They take values for individual keys from a profile preview. See [SteelNGine and Apex Pro TKL](steel-keys.md) (in Polish).

### Nova Pro Stations

Noise reduction switches `06 BD <0–2>`, and reads `06 B0`. The source describes this for `12E0`, and only this model has this setting. Headsets must be connected. The station may not remember the mode after shutdown, and the panel indicates this.

### OLED Screens

Apex Pro TKL 2023 (`1628`) and Gen 3 (`1642`) receive the image with the same command, but in a different bit order. The first receives rows, as verified by OpenMouse on a real keyboard. The second receives pages of eight pixels according to [ggez](https://github.com/sourcekris/ggez). `1F 82` returns control of the display to the keyboard. We have not tested any of these variants ourselves.

## New models

- **Keyboards:** Apex 5 and 7 from 2024, Apex Pro Mini, Mini Gen 3 and Mini Wireless, Apex 150, 100, 300, [RAW], M400, M500, M650, M750 TKL, M800 and their variants, OMEN Keyboard.
- **Mice:** Aerox 3 Wireless Gen 2 (polling rate and battery), Sensei Wireless (lift-off distance), Rival 50 MSI, The Sims 4, Sensei [RAW] Optical (polling rate).
- **Headsets:** Arctis 5 PUBG and Dota 2, Arctis Pro, Siberia 150, v2 Frost Blue, v3 Prism and [RAW] Prism, Diablo III, The Sims 4, Dell Performance AE2.
- **Other:** Alias and Alias Pro microphones, Arena 7 and 9 speakers, QcK Prism and Prism Cloth Dota 2 mouse pads.

The Siberia 350 lights never turned on because the engine was looking in the wrong HID collection. The model now provides the correct one.

## Unsupported features

- **Save in Apex Pro TKL 2023 and Gen 3.** Requires clearing and saving the entire settings image. An interrupted save could damage the profile, and we do not have equipment to test.
- **48 V Power in Alias Pro.** Enabling it accidentally could damage the microphone, and the shared panel does not ask for confirmation of a single setting.
- **99 SteelSeries controllers in MSI laptops.** They have the weakest sources.
- **Separate entries for wired headsets.** Settings are held by the receiver, so the same headset would be listed twice.
- **Aerox 3 Wireless Gen 2 sensitivity and save via its receiver.** The source does not provide the command or determine which is correct.
- **Macros and key changes in keyboard memory.** Program macros remain.
- **Apex Pro TKL wireless lights on wired (`1632`, `1646`).** Sources provide `61` and `21`. The existing code `61` remains.

## Fixes

- **Microphone and mute.** When changing input or closing the engine, the app could unmute a device the user had muted. Unmuting now requires confirmation that the microphone was open before the change. A failure to read the state preserves mute. The icon distinguishes hardware lock, application mute, and waiting for the talk button.
- **HID reads.** A truncated report could combine new bytes with the end of the previous response. Decoders check the actual length and required fields. Wired stations skip the wireless connection status. The icon shows headset and mouse battery levels from reports and charging. Lack of battery in wired headsets does not mean disconnection.
- **Device selection.** A matching interface number is no longer sufficient to send a manufacturer command to the standard multimedia keyboard collection. Reading loops of pending reports end after a maximum of 32 attempts so that continuous device movement does not block commands.
- **Headset return.** The engine only requested the ChatMix knob once, at startup, from the station or receiver. Now it requests it upon headset return to range and after computer sleep, half a second after the last connection, so a series of short disconnections results in one command. The station detects disconnected output via a meter error and reopens it, instead of reading the error as silence. Headsets or microphones in a different USB port receive a new identifier in Windows. Selection automatically moves to it when the old entry disappears and exactly one device matches. **Refresh devices** in the mixer does the same on demand. Knob requests are tested without hardware. The station's behavior after headset disconnection is not described by any known source.
- **Background operation.** Disconnected devices no longer maintain RGB animations and keyboard reads for their needs. OLED rendering considers the model's presence and capabilities. Spectrum analysis waits until needed. CPU savings have not been quantified.
- **Shutdown and settings.** `steelngine-engine.exe --quit` sends a request via IPC and waits up to 10 seconds for the connection to close. The absence of an active engine is the correct result. Resource error and engine thread failure terminate the other side. The `steelngine.json` file removes conflict with LogiNGine. Older configurations must contain `channels` and `mic` objects.

## System effects

The ability to disable AudioDG protection from the panel and engine command was removed. When removing the last effect, support for cleaning up the entry set by the older version remained. The engine, launched with administrator privileges, searches for the `net.exe` tool via [GetSystemDirectoryW](https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getsystemdirectoryw). The VB-CABLE link opens the manufacturer's site and does not run the installer found next to the app.

Previously, other accounts could modify shared effect data. Permissions for `efekt.bin` and voice memory are now linked to [SID of the installing account](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-gettokeninformation), administrators, and [system accounts](https://learn.microsoft.com/en-us/windows/win32/secauthz/well-known-sids). The effect rejects [previously created memory with the same name](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-createfilemappingw).

The audio effect still applies to the whole Windows device. On an older installation, turn effects off and on again to replace the system copy of the DLL and refresh permissions. If you enter another administrator’s credentials at the UAC prompt, permissions go to that account. Installation, rollback and multi-user behavior still need separate testing on Windows.

## Comparison with public sources

| Family | Comparison |
|---|---|
| Arctis Nova Pro Wireless | Issues [HeadsetControl # 221](https://github.com/Sapd/HeadsetControl/issues/221) and [nr 375](https://github.com/Sapd/HeadsetControl/issues/375) document variants `1038:12E0`, `1038:12E5` and HID interface collection 4. |
| Rival 5 | [rivalcfg history](https://github.com/flozz/rivalcfg/releases) contains `1038:183C` and Destiny Edition `1038:183E`. [Issue # 165](https://github.com/flozz/rivalcfg/issues/165) documents mouse commands. Tests compare packets with saved patterns for 76 variants. |
| Apex 7 TKL | Identifier `1038:1618` can be compared with [USB listing](https://discussion.fedoraproject.org/t/wifi-driver-issue/78775) and [keyboard description](https://hex-dump.github.io/perihub/devices/steelseries-apex-7-tkl.html). |
| Keyboards, older mice, Alias, Arena | [steelmc](https://github.com/milescoviello/steelmc) (MIT), and for keyboards also [OpenMouse](https://github.com/OpenMouse-Project/keyboard-protocol/blob/main/docs/steelseries-support.md) and [ggez](https://github.com/sourcekris/ggez). |
| Nova Pro Wireless Noise Reduction | [nova-anc](https://github.com/sromer1992/nova-anc/blob/main/docs/technical.md) |
| QcK Prism Cloth XL | Identifier `1038:150D` appears in [SignalRGB issue](https://forum.signalrgb.com/t/wrong-mousepad-size/973) and [OpenRGB rules](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/d6e9ee39780e5f3cc60a47156404fd6d48b071aa/60-openrgb.rules). |

## Test coverage

We did not test any new commands or writes on hardware. Tests compare bytes with sources on device emulators.

Regressions include short reports, HID collection selection, wired connection, mute, inactive screens and RGB, system tray data, configuration migration, SID syntax, and system directory selection. Identifier or packet pattern compliance does not confirm operation on every firmware.

On hardware, we should test changing USB to radio receiver, disconnecting during animation, resuming after sleep, closing during conversation, and maintaining mute after input change. Load should be compared with the panel closed in three cases—without devices, with constant lighting, and with active spectrum and OLED.

## Multiple mice

- The engine selects the HID collection separately for each physical USB. Two mice with the same PID receive two connections and independent queues. Disconnecting invalidates the session number, also for pending DPI and color changes.
- Connecting, selecting a game profile, and changing an effect do not force a permanent write to the mouse. Only the write button does this. An older profile without established identity requires assignment checking.
- The lighting driver distinguishes zones on both sides of the Rival 5. Stopping the animation in local hardware mode may leave the last frame. Restoring the factory pattern requires the firmware to handle the appropriate command.

## Device cards in the hub

- The keyboard and mouse lead to macros and game profiles. Mixer, Equalizer and Microphone are on the shared Audio page. The Audio switch still determines if the module should operate. Installation of separate equalizers can be triggered from an edited channel.
- The **Screens** shortcut on a supported keyboard or station opens its display in the same editor as **Tools → Screens**. The standalone window has a **Screens** button. Importing old pages leaves the original settings intact. App sharing requires a fresh [per-display approval](screen-oled.md#allow-local-apps).
- The support list numbers identical mice by instance key and shows both headset families. The driver and lighting data for these same headsets are one entry.

## QcK and headset lighting

The mouse pad and headsets use separate connections and settings. When loading an older profile, the first detected model initializes the separation of saved colors. Shared RGB and inactivity fade control the mouse pad. Headsets receive only static settings matching the model number, after 800 ms without changes. Returning to the device effect cancels the pending write.

Hardware testing remains to be done. We must connect QcK and RGB headsets in both orders, run a wave on QcK, and check if changing the headset color keeps the wave active. The engine still supports one mouse pad and one RGB headset model simultaneously. Separate connections for identical instances are available for mice.
