# LogiNGine implementation plan

This is the approved plan from 12/25/2026 for a G HUB replacement in Rust and GPUI, with progress notes. LogiNGine is part of the SteelNgine and HyperNgine family. The [README](README.md) tracks hardware test coverage.

## 1. Decisions

| Topic | Choice |
| --- | --- |
| Hardware | initially only G29, then all Logitech G devices (described in `URZADZENIA.md`) |
| G HUB | only the force feedback (FFB) driver remains; the rest of G HUB does not run in the background |
| Add-ons | live preview and FFB tests, telemetry LEDs, automatic game profiles, macros |
| Games | Assetto Corsa, Assetto Corsa EVO, Euro Truck Simulator 2, others via standard profile |
| Appearance | SteelNgine colors, fonts, and controls |

## 2. Research Findings

### Hardware

- The G HUB database knows one Logitech device: G29. Last connected on 10/18/2026.
- Windows USB history shows two identifiers, `046D:C260` and `046D:C24F`, in the same
revision 8900. This is one steering wheel in two modes: PS4 and native. FFB on PC works in native mode.

### Current Settings to Preserve

| Element | Value |
| --- | --- |
| Rotation Range | 900° |
| Steering and Pedal Sensitivity | 50, linear curve (no signal change) |
| Centering Spring | 20 |
| Damping | 10 |
| Buttons and G-Shift | default, no custom assignments or macros |
| Game Profiles | one, automatic switching disabled |
| Assetto Corsa | 900° rotation, 100% force, 5% minimum force, brake gamma of 2.4 (this stays in the game) |

### How Force is Applied in Games

The game calls DirectInput, which loads `jerry_forcefeedback_x64.dll` (or `x86`) from
`C:\Program Files\Logitech\Direct Input Force Feedback`. The library is signed by Logitech
and writes commands directly to the steering wheel. No connection to the G HUB agent is visible.
The steering wheel SDK, which games use to control LEDs and range, also goes through DirectInput.

The test on 12/25/2026 confirmed this for force. Force, at which the steering wheel starts to move:

| Test | G HUB On | G HUB Off | Cable reconnected, G HUB Off |
| --- | --- | --- | --- |
| left | 21, 20, 20% | 21, 19, 19% | 20, 20, 19% |
| right | 21, 20, 23% | 20, 20, 20% | 21, 20, 21% |
| center | 20.8% | 19.8% | 20.2% |

Differences are within test variance. Spring, damping, and vibration initialize without errors,
but no one has tested them manually. This has not been checked in the game either.

### Connection Mode

After connecting the cable, the steering wheel reports as PS4 (`C260`) and remains so without G HUB, without force.
It receives the packet `30 F8 09 05 01`, sent by WinUSB on the interrupt output. It must have
exactly five bytes: padded with zeros did not work. The steering wheel returns to native mode after 1.4 s.

In PS4 mode, Windows connects it via the `logi_win_usb` driver with G HUB. This is the second, besides the
force library, reason to keep G HUB on the disk.

Positive force in DirectInput pushes left. The idle steering wheel does not report, but
responds to a direct query for position (`HidD_GetInputReport`).

### Logitech Filter

The `logi_generic_hid_filter` driver has one marker for every button and every axis. A marked
button disappears from games, and a marked axis freezes. Hiding and restoring a button was tested on G29.

### Axis Curves

A different Logitech driver, `logi_joy_xlcore`, handles this, and it also works without G HUB. Sensitivity 50 is a straight line. The curve extends between the axis ends that the driver has already seen, so every axis must reach both ends once after connection. For the steering wheel, it is enough to turn about 25° in each direction: the engine then sets the smallest range for a fraction of a second, and the driver sees the end. The steering wheel does not move during this, tested on G29.

### Damping

G HUB saves damping for G29 (10 on the test PC), but it never sends it to this steering wheel. LogiNGine
handles it itself, using the last of the wheel’s four force slots, and only outside the list of games.

## 3. Architecture

```
Game ──► DirectInput ──► Logitech FFB library ──► G29    (unchanged)
                                                  ▲
logingine-engine ── range, LEDs, spring ───────────┘
      │  ▲
      │  └── wheel state, game telemetry
      ▼
keys and macros                logingine (GPUI window) ◄──► engine
```

- **Engine** runs in the background with an icon in the tray: steering wheel, profiles, lights, macros.
- **Window** can be closed while the engine continues to run.
- **ETS2 Plugin** is a small library that the game loads through the official telemetry SDK.

From SteelNgine, we take controls, icons, text fields, window communication with the engine, auto-start,
tray, and macro playback. The plan originally called for a separate project, leaving SteelNgine untouched.

Safety rule: when the game is running, the engine only changes the range and lights. It does not touch forces,
to avoid overwriting what the game sends. We do not inject anything into game processes.

## 4. Window

| Group | Tab | Content |
| --- | --- | --- |
| Devices | Steering Wheel | live steering wheel and pedals, range 40–900°, spring, damping, axis sensitivity |
| | Force | tests: left, right, spring, damping, vibration |
| | Lights | in-game RPM, solid or off, light test |
| | Other Devices | mice, keyboards, headsets, speakers: only what reports itself |
| Gaming | Buttons | button actions, second layer with G-Shift, hiding from game |
| | Macros | recording and repetition method |
| | Games | profile for each game, truck simulator plug-in |
| | Program | auto-start LogiNGine and G HUB |

## 5. Stages

**0. Steering wheel test.** Tool in the console `logingine-probe`, without window:

- [x] range and lights: steering wheel accepts commands, even without G HUB (lights for visual confirmation)
- [x] FFB via DirectInput with closed G HUB
- [ ] reading pedals and buttons (steering wheel position checked, rest waits for press)
- [x] reconnecting without G HUB and switching from PS4 mode to native
- [x] how G HUB sets axis curves: via the `logi_joy_xlcore` driver

**1. Basic, ready.** Engine, window, Steering Wheel and Program tabs. Instead of importing from G HUB, the app
starts with the same values: 900° and 20% spring.

**2. Force and Lights, ready.** The test ramps up gently and fades after a 45° rotation. The
steering wheel stopped at 55° and 73° with momentum.

**3. Buttons and macros, ready.** Keys, shortcuts, mouse, multimedia, programs, macros, and G-Shift.

**4. Games, ready.** Tested on a steering wheel with a simulated game.

**5. Telemetry, ready, but not tested in real games.**

| Game | Rotation Source | Notes |
| --- | --- | --- |
| Assetto Corsa | shared memory `acpmf_*` | also provides car model |
| Assetto Corsa EVO | shared memory `acevo_pmf_*` | from version 0.6, layout described by the community |
| ETS2 | dedicated telemetry SDK plugin | game shows SDK message on startup |

The range for the car in Assetto Corsa requires changes in two places at once: on the steering wheel and in `controls.ini` in
`LOCK`. The game does not provide the car range, so you enter the value once, and the app remembers it.
By default disabled, with a copy of the file. EVO gets one range for the entire game. This is not yet done.

**6. Takeover from G HUB.** The installer and G HUB auto-start switch are ready. The switch does
what the Task Manager does, so it does not require administrator rights. The G HUB update service remains.

**7. Other devices.** The shared HID++ layer is ready, tested only on simulated devices.

**8. Remaining G HUB functions, ready.** Axis sensitivity, combined pedals and damping on the steering wheel. Mouse button actions, M1–M3 sets, single-key lighting, and profile editing in mouse memory.

## 6. Acceptance checklist

- [ ] Force in Assetto Corsa is noticeably the same with G HUB and without it.
- [ ] The game still controls the lights if it did so previously.
- [ ] Range, spring, and damping match what G HUB set.
- [ ] The steering wheel works after Windows startup, sleep, and reconnection.
- [ ] The engine automatically switches the steering wheel from PS4 mode after Windows startup and connection.
- [ ] The background program does not add delay to the axis because it does not block them.

## 7. Risks and deficiencies

| What | Consequence | Solution |
| --- | --- | --- |
| Saving mouse profile tested only on simulated memory | the real mouse might behave differently | copy on disk, check, and revert save |
| The filter cannot hide the D-pad | the game sees it next to the assigned action | unbind it in the game settings |
| Filter, curves, and reading other devices have no official description | G HUB update might change something | we use only the simplest commands and check responses |
| Uninstalling G HUB might remove the FFB library and PS4 mode driver | no force in games | keep G HUB installed with its app stopped |

Firmware updates still require running G HUB manually. The app does not replace Logitech cloud profiles, the MR key, keyboard game mode or onboard keyboard profiles.

## 8. What remains to be checked

1. Pedals and buttons live: each should move the bar or light a dot in the window.
2. Cable reconnection with active engine: the steering wheel must exit PS4 mode by itself.
3. Force and lights in a real game. None of the three are on disk now.
4. Windows startup with G HUB auto-start disabled.
5. Pedal curves, as they require pressing them.
6. Every device other than G29.

## Sources

- [new-lg4ff](https://github.com/berarma/new-lg4ff) and [Linux kernel driver](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-lg4ff.c):
  range commands, LEDs, springs, and forces. GPL license, so we use the protocol description and write the code from scratch.
- [lib-g29](https://docs.rs/crate/lib-g29/latest): 12-byte report of axes and buttons.
- [IDirectInputEffectDriver](https://learn.microsoft.com/en-us/windows/win32/api/dinputd/nn-dinputd-idirectinputeffectdriver): how DirectInput loads an FFB driver.
- [AC EVO shared memory](https://github.com/albertowd/live-telemetry-evo/blob/develop/docs/SHARED_MEMORY.md), [AC structures](https://github.com/Istarlabs/istar-acdata), [ETS2 telemetry](https://github.com/RenCloud/scs-sdk-plugin).
- Test PC — registry, USB history, G HUB settings database, driver files.
