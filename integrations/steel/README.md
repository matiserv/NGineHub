# SteelNGine

The NGineHub integration for SteelSeries headsets, mice, keyboards, mouse pads, microphones, and speakers.
On Windows, open **Tools → Audio** in NGineHub or launch `audiongine.exe` and turn on **Audio module**. The mixer, microphone processing, EQ, audio profiles and shortcuts run in `audiongine-engine.exe`. New installations start with audio off. The first launch imports audio settings from `steelngine.json` into `audiongine.json` beside the executable. The hub resumes audio only if you left it enabled. The physical ChatMix dial uses SteelNGine for compatible SteelSeries hardware. The software slider works independently.

- `steelngine.exe` opens the SteelSeries hardware panel.
- `steelngine-engine.exe` manages HID devices, lighting, OLED displays, hardware keys and macros.
- `steelngine_effect.dll` retains its name so installed Windows effects keep working. AudioNGine manages separate Game and Chat equalizers and microphone noise reduction.

## First steps

1. Close SteelSeries GG and disable its automatic startup. Both apps control the same devices.
2. Select your headset as the output in Discord. Sonar outputs disappear when GG closes.
3. Enable **Audio module** in the **Mixer** tab. Apps join Game by default and known voice apps join Chat. Set their volume here, in the Windows volume mixer or in Xbox Game Bar and try the headset dial.
4. In **Tools → Audio → Equalizer**, enable **Separate EQs without added latency** on a compatible output for separate Game and Chat curves.
5. On the **Microphone** tab, enable processing on the mic so other apps receive clean audio from your usual input. Disable Krisp in Discord. You can also use a virtual cable as described below.

## Audio Paths and Latency

| | Directly to Headset | Directly, with Windows effect | Via virtual cable |
|---|---|---|---|
| Added latency | 0 ms | 0 ms | approx 29 ms (measured) |
| ChatMix | yes | yes | yes |
| Equalizer | on headset, shared | separate for Game and Chat | separate for Game and Chat |
| Clean up incoming voices | no | no | yes |
| Requires | nothing | administrator consent | cable driver |

Direct output is the default. You can choose different paths for Game and Chat. The cable's own buffers do not
extend the Game and Chat path because the engine collects the audio at its input.

### Windows Effect

Windows loads `steelngine_effect.dll` into its own audio engine and calls it separately for
each stream before mixing them. The effect has no buffer, so it does not add latency.

- The effect does not know which program the stream is from. The engine recognizes this by levels: the
program's meter in Windows shows exactly, down to the bit, the peak of one of the last portions of its
stream. Three hits are enough, and until then, the stream plays without a equalizer.
- Microsoft effects already in the headset continue to work inside ours.
- When the engine is not running, the audio passes unchanged.
- Enabling copies the library to `Program Files\SteelNGine`, creates a shared file in
`ProgramData\SteelNGine`, changes one headset effect entry, and temporarily stops
the audio service. Disabling reverses all of this.
- Windows may refuse to load the library. The app keeps AudioDG protection enabled.
You can then use direct output or a separately installed cable.
- Installation requires administrator consent and grants access to the shared data to the account
that ran the effect installer. After upgrading from an older version, disable and re-enable the effects to update the system copy of the library and permissions.

### Microphone noise reduction

The same DLL can send microphone audio to the engine and receive the processed audio one block later (10 ms). The model adds the same processing time as in cable mode.

- This happens once before Windows distributes the audio to programs, so everyone hears the clean voice.
- When the engine is not running, the microphone works normally, without cleaning or muting in the app.
- The voice goes through shared memory and is not saved anywhere.
- The effect has passed tests in its own process. **It still needs testing with a physical microphone.**

### Virtual Cables

The **Mixer** tab, "Virtual cables" section, shows cables in the system. You assign a role (Game,
Chat, or Microphone) to each, and the app provides a name that must be selected in Discord or the game.
[VB-CABLE](https://vb-audio.com/Cable/), its pairs A+B and C+D, and AudioRelay are recognized.

Use the cable to clean up incoming voices or record separate tracks. For your own voice, the microphone effect is sufficient.

Cable drivers are installed separately. The **Mixer** tab button opens the VB-Audio page, where you will find the package and [its terms of use](https://vb-audio.com/Services/licensing.htm).

## Devices

The original version of SteelNGine listed **Arctis Nova Pro
Wireless** (`1038:12E0`), **Rival 5** (`1038:183C`), and **Apex 7 TKL** (`1038:1618`) as hardware-tested.
Commands for other models come from community documentation. See
[integration review scope](../../docs/review-steel.md).

SteelNGine uses the same settings tabs as other integrations. It reads the device before making changes and writes only when you click Save. The tab explains which settings persist after disconnection. For values the device cannot report, it shows the last value written to this particular unit.

- Enable lighting and screens individually for unverified models or use **Integration → Control new models automatically**.
- SteelNGine takes control of the ChatMix dial only when the Audio module is on. It takes control again when the headset reconnects.
- Unknown devices appear on the **Integration** tab. SteelNGine sends no commands to them.

### Device list

- **Headsets (56):** Arctis 1 Wireless, Arctis 1 Wireless Cyberpunk 2077, Arctis 1 Wireless Xbox, Arctis 1
  Wireless Xbox Cyberpunk 2077, Arctis 5, Arctis 5 (2018), Arctis 5 Dota 2, Arctis 5 PUBG, Arctis 7, Arctis 7
  (2019), Arctis 7+, Arctis 7+ Destiny 2, Arctis 7P, Arctis 7P+, Arctis 7X, Arctis 7X+, Arctis 9, Arctis 9
  (newer), Arctis GameBuds, Arctis GameBuds X, Arctis Nova 3, Arctis Nova 3P Wireless, Arctis Nova 3X
  Wireless, Arctis Nova 4, Arctis Nova 4X, Arctis Nova 5, Arctis Nova 5X, Arctis Nova 5X White, Arctis Nova 7,
  Arctis Nova 7 Diablo IV, Arctis Nova 7 Gen 2, Arctis Nova 7 WoW, Arctis Nova 7P, Arctis Nova 7P Gen 2,
  Arctis Nova 7X, Arctis Nova 7X Gen 2, Arctis Nova 7X White, Arctis Nova Elite, Arctis Nova Elite SNG, Arctis
  Nova Pro, Arctis Nova Pro Omni, Arctis Nova Pro Wireless, Arctis Nova Pro Wireless X, Arctis Nova Pro
  Wireless X White, Arctis Nova Pro Xbox, Arctis Pro, Arctis Pro + GameDAC, Arctis Pro Wireless, Dell
  Performance AE2, Diablo III, Siberia 150, Siberia 350, Siberia [RAW] Prism, Siberia v2 Frost Blue, Siberia
  v3 Prism, The Sims 4.
- **Mice (71):** Aerox 3, Aerox 3 Wireless, Aerox 3 Wireless CS2 Dragon Lore Edition, Aerox 3 Wireless Gen 2,
  Aerox 5, Aerox 5 Wireless, Aerox 5 Wireless Destiny 2 Edition, Aerox 5 Wireless Diablo IV Edition, Aerox 9
  Wireless, Aerox 9 Wireless WOW Edition, Kana v2, Kinzu v2, Prime, Prime CS:GO Neo Noir Edition, Prime Mini,
  Prime Mini Wireless, Prime Rainbow 6 Siege Black Ice Edition, Prime Wireless, Prime+, Rival, Rival 100,
  Rival 100 (Dell China), Rival 100 Dota 2 Edition (Lenovo), Rival 100 Dota 2 Edition (retail), Rival 100 PC
  Bang, Rival 105, Rival 106, Rival 110, Rival 3, Rival 3 (firmware v0.37.0.0), Rival 3 Gen 2, Rival 3
  Wireless, Rival 3 Wireless Gen 2, Rival 300, Rival 300 Acer Predator Edition, Rival 300 CS:GO Fade Edition,
  Rival 300 CS:GO Fade Edition (stm32), Rival 300 CS:GO Hyper Beast Edition, Rival 300 Evil Geniuses Edition,
  Rival 300 Fallout 4 Edition, Rival 300 HP OMEN Edition, Rival 300S, Rival 310, Rival 310 CS:GO Howl Edition,
  Rival 310 PUBG Edition, Rival 5, Rival 5 Destiny Edition, Rival 50 MSI, Rival 500, Rival 600, Rival 600 Dota
  2 Edition, Rival 650 Wireless, Rival 700, Rival 710, Rival 95, Rival 95 MSI Edition, Rival 95 PC Bang, Rival
  Dota 2 Edition, Sensei 310, Sensei TEN, Sensei TEN CS:GO Neon Rider Edition, Sensei Wireless, Sensei [RAW],
  Sensei [RAW] CoD Black Ops II Edition, Sensei [RAW] Diablo III Edition, Sensei [RAW] Guild Wars 2 Edition,
  Sensei [RAW] Heroes of the Storm Edition, Sensei [RAW] Optical RGB, Sensei [RAW] Optical v2, Sensei [RAW]
  World of Tanks Edition, The Sims 4.
- **Keyboards (37):** Apex (2014), Apex 100, Apex 150, Apex 3, Apex 3 TKL, Apex 300, Apex 350, Apex 5, Apex 5
  (2024), Apex 7, Apex 7 (2024), Apex 7 TKL, Apex 9 Mini, Apex 9 TKL, Apex M400, Apex M500, Apex M500 Evil
  Geniuses, Apex M650, Apex M750, Apex M750 TKL, Apex M750 TKL PUBG, Apex M800, Apex M800 Dota 2, Apex M800
  Dota 2 2015, Apex Pro, Apex Pro Gen 3, Apex Pro Mini, Apex Pro Mini Gen 3, Apex Pro Mini Wireless, Apex Pro
  TKL, Apex Pro TKL 2023, Apex Pro TKL Gen 3, Apex Pro TKL Wireless 2023, Apex Pro TKL Wireless Gen 3, Apex
  [RAW], Guild Wars 2, OMEN Keyboard.
- **mouse pads (11):** QcK Prism, QcK Prism Cloth 3XL, QcK Prism Cloth 4XL, QcK Prism Cloth 5XL, QcK Prism
  Cloth Dota 2, QcK Prism Cloth M, QcK Prism Cloth XL, QcK Prism Cloth XL Destiny, QcK Prism Cloth XL Destiny
  2 Lightfall, QcK Prism Cloth XL Neo Noir, QcK Prism Cloth XL Neon Rider.
- **Microphones and Speakers (4):** Alias, Alias Pro, Arena 7, Arena 9.

### Settings by device family

The window only shows the settings available on the selected model.

| Type | Settings | Location |
|---|---|---|
| Mice | sensitivity, polling rate, buttons, sleep and dim, battery | in the mouse (76 variants); Sensei Wireless and both Sensei [RAW] Optical variants until disconnected; Aerox 3 Wireless Gen 2 in the mouse only over a wired connection |
| Apex 5 and 7 | dimming, five profiles, also Rapid Tap in Apex 7 | in the active keyboard profile |
| Apex Pro, Pro TKL and Pro Gen 3 | actuation point, Rapid Trigger, Rapid Tap, dimming, profiles | in the active profile, only with firmware 4.16 |
| Newer Apex Pro TKL and Mini | actuation point, Rapid Trigger, Rapid Tap, battery | until disconnected. Wired TKL 2023 and Gen 3 take [values for individual keys](../../docs/steel-keys.md) from a profile preview |
| Older Apex | brightness, polling rate | in the keyboard, except for Apex 3 TKL, 9, M650 and M750 |
| Headsets | sidetone, microphone, auto-off, indicator LED, limiter, Bluetooth, noise reduction, equalizer, battery – depending on the model | in the headset or base station, if the model supports saving |
| Mouse pads | brightness | only QcK Prism (hard) saves it internally |
| Alias, Arena | microphone and monitoring or speakers and equalizer | depending on the model, described on the card |

The ChatMix knob works on Nova Pro, Pro Omni, Elite, Nova 3 Wireless, 4, 5, 7 and Arctis 7+.
The Arctis 7 and 9 mix audio in the transmitter and handle the dial themselves. See [unsupported features](../../docs/review-steel.md#unsupported-features).

Mouse data comes from the [rivalcfg](https://github.com/flozz/rivalcfg) project (WTFPL), and the test
compares packets with its packets. Knowledge of the rest comes from the projects
[HeadsetControl](https://github.com/Sapd/HeadsetControl),
[Linux-Arctis-Manager](https://github.com/elegos/Linux-Arctis-Manager),
[OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB) and
[apex-tux](https://github.com/not-jan/apex-tux); we wrote the implementation independently. The magnetic switch tables come from the [steelmc](https://github.com/milescoviello/steelmc) project on the
[MIT license](core/data/switches-LICENSE.txt).

## Lighting

Effects, zone and key painting, preview, and save are the same as in any device
in NGineHub, and the engine sends ready colors to the keyboard, mouse, and mouse pad. The preview shows
the frame the device just received. Priority is given in order: game, shared RGB hub,
device's own appearance and its factory effect. The game profile can have a separate keyboard effect.
Headsets only receive static colors because every change might reach their memory.

The [device effect catalog](../../core/runtime/src/config.rs) has four groups. The choices depend on the device.

- **Calm** includes the factory setting, off, solid, gradient, breathing, color cycle, heartbeat, aurora, lava, sea, plasma.
- **Motion** includes rainbow, wave, stripes, comet, scanner, vortex, radar, fire, stars, rain, storm.
- **On keypress** includes reactive lighting, desk effects, ripples, cross, typing speed and a heat map. The mouse also reacts to
  its own buttons.
- **Music** includes spectrum, bands, volume, bass rhythm, bass hits, sparks.

Additionally, you can choose two custom colors or one of nine sets, pattern direction and size,
speed, and brightness. Effects reacting to keys only ask Windows if the key is currently pressed. The heat map lives in the app's memory and disappears after closing.

All keyboard flashes in music-free effects are limited to three per second. Music effects follow the audio, so this is not guaranteed.

## OLED Screens

On every screen, we arrange our own pages with 20 types of elements: time, date, analog clock,
digital clock, text, title, artist, progress and track time, number, bar,
ring, chart, battery, audio spectrum, animation, image or GIF, icon, frame, and line. You can start with one of 26 templates. Changes are immediately visible on the device.

Arrows move the element by one pixel, and Shift moves it by eight. Delete removes, Ctrl+D duplicates, Ctrl+Z undoes.

You can animate individual elements and whole pages.

- **Animation** is an element like any other: a cat tapping along with you on the keys, eyes, Matrix,
  stars, snow, rain, fire, plasma, waves, tunnel, cube, Game of Life, fireworks, aquarium,
  pong, cardiogram, and jumping clock.
- **Movement** can be added to any element: blinking, swaying, lifting, waving,
  revealing, glitches, or bass jumping.
- **Page Transition:** slide, bottom entry, curtain, blinds, scatter, circle.
- **Dimmer:** when no one is present, the screen dims or shows a selected animation. A dimmed screen
  consumes the least power.

## Voice Cleaning

The AI model only runs when some program is listening to the microphone and detecting sound. The microphone, when muted by its own button, outputs only zeros, so the model rests after one second.

- **DeepFilterNet3** is built-in and runs on the processor. It adds about 10 ms.
- **NVIDIA** requires a separate installation of the NVIDIA Audio Effects SDK with 48 kHz models. Download it from the
  [NVIDIA website](https://www.nvidia.com/en-us/geforce/broadcasting/broadcast-sdk/resources/) for your GeForce RTX series. The file named "ARM64" is for NVIDIA RTX Spark and will not work here. Choose the SDK folder on the Microphone tab. This part was created according to the documentation and **has not yet been run**
  with the actual library. If it fails, the engine automatically reverts to DeepFilterNet3.

The engine enables the microphone only when a cable is selected, monitoring is enabled, or the app window is open. Without a cable, the mute in the app mutes the actual microphone in Windows.

## What the app does not change without asking

The mouse, lighting, screens, and default Windows devices remain untouched until you enable them.
Closing the engine restores per-app volumes, the base station screen and keyboard lighting. Volumes are also saved in `glosnosci.json` in case of failure.

## Known limitations

- If the engine closes suddenly, the cause is written to `crash-steelngine.txt` or `crash-audiongine.txt` in `%LOCALAPPDATA%\NGineHub\reports`. It is also part of the [problem report](../../docs/diagnostics.md).
- The engine draws lighting effects live, so upon closing, the devices return to effects
  from their own memory. The mouse only does this after being reconnected.
- Open **Macros → SteelNGine** in the hub to edit software macros. The running SteelNGine engine handles the configured key or mouse button with the selected Ctrl, Alt and Shift modifiers. Mouse triggers keep their normal action. Use **AudioNGine → Shortcuts** for mixer and microphone controls.
- GameSense icons are not drawn; instead of the full GoLisp language, only references
  to event fields work.

## Building

Run commands from the main directory of the NGineHub repository.

```powershell
cargo build --locked --release -p nginehub -p launchers -p steelngine-engine -p steelngine-effect
cargo test --locked -p steelngine-core -p steelngine-engine -p steelngine-effect -p steelngine
cargo run --locked -p ngine-oled --example podglad -- podglad.png
```

The last command saves a PNG preview of the screen templates. Install Rust and Visual Studio Build Tools first. If the project path is very long, use a short `CARGO_TARGET_DIR` to avoid linker error LNK1104.

| Folder | Contents |
|---|---|
| `integrations/steel/core` | model descriptions and commands, device settings, equalizer and engine protocol |
| `integrations/steel/engine` | background running engine |
| `integrations/steel/panel` | hub and separate window integration interface |
| `integrations/steel/effect` | equalizer and microphone processing inside Windows |
| `core/runtime` | shared effects, time, keys, noise, and screen descriptions in `effects`, `moment`, `keys`, `noise`, and `oled` modules |
| `core/oled` | drawing screen pages for window and engine |
| `core/ui` | shared interface elements |

## Diagnostics

Commands work in the development version (`cargo run -p steelngine-engine -- …`):

| Command | Action |
|---|---|
| `--urzadzenia` | list of audio devices |
| `--programy <output>` | what plays on the output and how loud |
| `--sprzet` | connected SteelSeries devices and their HID collections |
| `--kable` | virtual cables and levels on both ends |
| `--efekt <output> <seconds>` | levels of programs and effect streams |
| `--opoznienie <cable> <headset>` | measures delay through the cable |
| `--ton <output> <seconds> [level]` | plays a quiet tone |
| `--nagraj <microphone> <seconds> <file.wav>` | records a sample |
| `--glos <file.wav> [SDK directory]` | cleans the sample with every engine and measures time |
| `--odczyty` | music, computer load, and time without movement |
| `--quit` or `--zakoncz` | closes the running engine and waits for connection closure for up to 10 seconds |
