# A SteelSeries panel in Rust and GPUI

This historical plan dates from 12/25/2026. The first implementation followed that day. See [README.md](README.md) for current behavior.

## Changes from the original plan

- audio does not pass through the app by default (0 ms), and cables are optional;
- the window uses GPUI directly, without `gpui-component`;
- a Windows audio effect (`effect`) handles separate low-latency Game and Chat equalizers.
- clean voice goes to Discord through the microphone effect, and the cable is optional.
- the app is called SteelNgine.
- the microphone uses the faster DeepFilterNet3 model (about 10 instead of 30 ms).

## 1. Decisions

| Topic | Choice |
| --- | --- |
| SteelSeries GG / Sonar | full replacement; GG runs alongside until we pass point 7 |
| ChatMix | separate Game and Chat channels, each with its own equalizer |
| Voice Cleaning | NVIDIA AFX and DeepFilterNet3, switched live |
| Add-ons | Shared RGB, macros, assignments, OLED screens, in-game effects |

## 2. Settings to preserve

| Element | Current setting |
| --- | --- |
| Arctis Nova Pro Wireless (`1038:12E0`) | high boost, microphone 10/10, sidetone 0, disable after 30 min, "speed" mode, OLED 10/10 |
| Apex 7 TKL (`1038:1618`) | 5 configurations, custom OLED graphics in the first, 0 macros and 0 bindings in the GG database |
| Rival 5 (`1038:183C`) | 5000 DPI, 1000 Hz, three buttons as F1, F2, F3 |
| Game Channel | "headset" profile: parametric equalizer, +12 dB boost, 36% volume |
| Chat Channel | flat equalizer |
| Microphone | HyperX QuadCast 2 (not Arctis), "Less Nasal" profile: AI 100%, noise reduction 100%, impact 100%, gate -45 dB, stabilizer 50%, 10-band equalizer |
| Disabled on the reference system | Media, Aux, spatial audio, Smart Volume, echo removal, streamer mode, PrismSync, Moments |

The Media and Aux channels are disabled, so three virtual cables are enough: Game, Chat, Microphone.

## 3. Original architecture

```
Games, system ──► Game cable ──► EQ ─┐
                                      ├─ ChatMix ─► limiter ─► Nova Pro headset
Discord       ──► Chat cable ──► EQ ─┘      ▲
                                             │ base station dial (USB)

QuadCast 2 ─► low-cut filter ─► AI (NVIDIA | DeepFilterNet3) ─► gate ─► stabilizer
           ─► EQ ─► limiter ─► Microphone cable ─► Discord, games
```

- **engine**: audio, USB devices, OLED, system tray. Runs constantly, without a window.
- **panel**: GPUI window. Can be closed or may crash, but audio continues playing.

| Layer | With |
| --- | --- |
| Window | `gpui` 0.3 + `gpui-component` 1.1 (pinned exactly to 0.3.0) |
| Devices | `hidapi` 2.6 |
| Audio | `wasapi` 0.28, `biquad` equalizers, `rubato` clock matching |
| Voice cleaning | `deep_filter` from repository (version on crates.io is from 2022), NVIDIA AFX via C API |
| Cables | VB-CABLE + A+B packet |

GPUI 0.3 already works on this computer: today's QuadCast Control was built on it. We will take proven solutions from there (USB reconnection, system tray, single instance, `LNK1104` error bypass). QuadCast Control remains a separate program for now.

### Reasons for choosing virtual cables

- A custom driver requires Microsoft signature. Test mode requires disabling Secure Boot and can be blocked by anti-cheats.
- According to SteelSeries help, Sonar devices disappear when turned off, so we cannot rely on them.

## 4. Hardware Status

| Device | Known | Unknown |
| --- | --- | --- |
| Nova Pro Wireless | ChatMix knob, headset and spare battery, sidetone, boost, microphone, 10-band equalizer, Bluetooth, radio mode, line output, sleep, OLED 128×64 | switching ANC from computer (we only know the read; the button on the headset works independently) |
| Rival 5 | DPI, frequency, 10 LED zones, color reaction, button assignments, mouse save | nothing that would block |
| Apex 7 TKL | live color of every key, brightness, profile change, OLED 128×40 | saving effects and macros to keyboard memory, Rapid Tap |

Implication for keyboard: the engine draws effects live, and macros run programmatically. When the engine fails, the keyboard displays the profile saved by GG. If we want to save to memory, we need to examine the USB traffic from GG.

We take protocols from open projects as knowledge, and we write the code from scratch. HeadsetControl, ggoled, Linux-Arctis-Manager, and OpenRGB are under the GPL license, so copying their code would impose it on this program.

## 5. Stages

Each stage ends with something usable. First, your priorities.

### Stage 0: three attempts that may change the plan

1. **Knob**: ChatMix read from the station with GG closed.
2. **Delay**: measuring the path cable → engine → headset and the same measurement for Sonar as a reference point.
3. **Voice**: one raw recording from QuadCast passed through Sonar, NVIDIA, and DeepFilterNet3, a blind listening comparison.

Passing condition: knob works, game audio has at most 20 ms additional delay, and no more than Sonar, and at least one voice engine sounds no worse than Sonar to you.

### Stage 1: ChatMix

- Game and Chat channels, equalizers, limiter, smooth volume change without clicks.
- Import "headset" profile and channel volume from Sonar.
- Game as default output, Chat as default communication device, as it is today.
- Simple window: sliders, balance, meters, equalizer.
- Upon closing or engine failure, the default output returns to the headset.

### Stage 2: microphone

- The entire track from point 3, import "Less Nasal", engine switch, and sidetone.
- When NVIDIA fails, the engine automatically switches to DeepFilterNet3 without interrupting conversation.
- The same cleaning for speakers' voices on the Chat channel, by default disabled.

### Stage 3: Nova Pro and OLED screens

- All known station settings, batteries, low-battery notification.
- Content on both screens: clock, battery, ChatMix, music, computer statistics, custom graphics or GIF, Discord.

### Stage 4: mouse, keyboard, profiles

- Rival 5 entirely. Apex 7 TKL: colors, effects, key reaction, profile change.
- Macro and assignment editor and profiles switched after game launch.

### Stage 5: game effects

- Local server compatible with GameSense, which games connect to. First, the Minecraft mod, because Minecraft is in the library, then CS2.
- Starts only after closing GG, because both programs use the same file with the address.

### Stage 6: disabling GG

- List from point 7, installer, autostart. You uninstall GG only when everything is correct.

## 6. Risks

| Risk | What we do about it |
| --- | --- |
| No engine matches Sonar's AI | resolve blind listening at stage 0; if they lose, we revert to the hybrid variant |
| Engine fails during the game and silence sets in | separate process, automatic restart, return default output to headsets; Discord is hardcoded to the cable until engine restart |
| Clock drift on cable, microphone, and headsets | continuous sampling rate adjustment, multi-hour testing |
| NVIDIA latency | documentation does not provide it, so we measure; for DeepFilterNet3, secondary sources indicate approx. 40 ms, and there is a faster variant |
| NVIDIA model license | we did not find distribution terms, so you download the models yourself and they will not go into the installer |
| Software macros in games with anti-cheat | some games may ignore or penalize them; macros are disabled per game |
| Discord on OLED | access to conversation status may require a dedicated Discord application; we will check at stage 3 |
| GPUI before version 1.0 | versions are pinned, update is intentional |

## 7. Before uninstalling GG

- [ ] ChatMix works for a week without glitches
- [ ] Game equalizer sounds like "headsets" in Sonar
- [ ] conversation partners do not hear microphone degradation
- [ ] Nova Pro, Rival 5, and Apex 7 TKL settings from point 2 are restored
- [ ] OLED graphics and keyboard configurations are migrated
- [ ] effects work in the games you play
- [ ] Sonar profiles you want to keep are exported

Without GG, we lose: firmware updates (you need to install them temporarily), AI ClearCast, ready game presets from the cloud, Moments, and 3D Aim Trainer. We are not planning for spatial audio or streamer mode because you have them disabled.

## 8. Prerequisites for stage 0

1. Close GG during the knob testing and measurements.
2. Install [VB-CABLE](https://vb-audio.com/Cable/); one free cable is enough for testing, package A+B is only at stage 1.
3. [NVIDIA NGC](https://catalog.ngc.nvidia.com/) key, entered by you, not on the chat.
4. A one-minute voice recording with typical noise: keyboard, fan.

## Sources

- Nova Pro: [Linux-Arctis-Manager](https://github.com/elegos/Linux-Arctis-Manager), [HeadsetControl](https://github.com/Sapd/HeadsetControl), [nova-chatmix-linux](https://github.com/Dymstro/nova-chatmix-linux), [ggoled](https://github.com/JerwuQu/ggoled)
- Rival 5: [rivalcfg](https://github.com/flozz/rivalcfg). Apex 7 TKL: [apex-tux](https://github.com/not-jan/apex-tux), [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB)
- Voice: [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet), [NVIDIA AFX](https://docs.nvidia.com/maxine/afx/latest/WindowsAFXSDK/GetStartedOnWindows.html)
- Cables: [VB-Audio license](https://vb-audio.com/Services/licensing.htm). Sonar devices: [SteelSeries support](https://support.steelseries.com/hc/en-us/articles/29437606008973-Sonar-Virtual-Devices-Not-Appearing)
- Games: [GameSense SDK](https://github.com/SteelSeries/gamesense-sdk). Window: [GPUI](https://github.com/zed-industries/gpui), [GPUI Kit](https://github.com/longbridge/gpui-kit)

## Other SteelSeries devices

- [x] model descriptions in tables (`core/src/{mice,keyboards,lamps,headsets,nova}.rs`)
- [x] 76 mouse packet variants byte-for-byte with rivalcfg (602 patterns)
- [x] separate settings for each model, without saving before consent
- [ ] testing on hardware other than Nova Pro Wireless, Rival 5, and Apex 7 TKL

## Effects

- [x] 33 lighting effects, 10 color sets, pattern direction and size
- [x] 17 OLED animations, 8 element movement types, 7 transitions, dimmer
